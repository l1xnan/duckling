use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{anyhow, Context};
use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::dialect::rows::{flatten_json, maps_to_raw, split_table_ref};
use crate::dialect::Connection;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{Metadata, RawArrowData, Table, TreeNode, build_tree};

const SEARCH_PAGE: usize = 100;
const DEEP_PAGE_THRESHOLD: usize = 10_000;

struct EsLive {
  _tunnel: Option<SshTunnel>,
  base: String,
  client: Client,
}

pub struct ElasticsearchConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  live: Arc<Mutex<Option<EsLive>>>,
}

impl Clone for ElasticsearchConnection {
  fn clone(&self) -> Self {
    Self {
      host: self.host.clone(),
      port: self.port.clone(),
      username: self.username.clone(),
      password: self.password.clone(),
      database: self.database.clone(),
      ssh: self.ssh.clone(),
      live: Arc::clone(&self.live),
    }
  }
}

impl std::fmt::Debug for ElasticsearchConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("ElasticsearchConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .finish_non_exhaustive()
  }
}

impl ElasticsearchConnection {
  pub fn new(
    host: String,
    port: String,
    username: String,
    password: String,
    database: Option<String>,
    ssh: Option<DbSshConfig>,
  ) -> Self {
    Self {
      host,
      port,
      username,
      password,
      database,
      ssh,
      live: Arc::new(Mutex::new(None)),
    }
  }

  async fn live(&self) -> anyhow::Result<(String, Client)> {
    let mut guard = self.live.lock().await;
    if let Some(live) = guard.as_ref() {
      return Ok((live.base.clone(), live.client.clone()));
    }
    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let port = self.port.parse().unwrap_or(9200);
      Some(SshTunnel::open(&ssh_config, &self.host, port)?)
    } else {
      None
    };
    let (host, port) = if let Some(tunnel) = tunnel.as_ref() {
      ("127.0.0.1".to_string(), tunnel.local_port().to_string())
    } else {
      (
        self.host.clone(),
        if self.port.is_empty() {
          "9200".to_string()
        } else {
          self.port.clone()
        },
      )
    };
    let scheme = if host.starts_with("https://") {
      ""
    } else {
      "http://"
    };
    let host = host.trim_start_matches("http://").trim_start_matches("https://");
    let base = format!("{scheme}{host}:{port}");
    let client = Client::builder()
      .danger_accept_invalid_certs(true)
      .build()
      .context("elasticsearch http client")?;
    *guard = Some(EsLive {
      _tunnel: tunnel,
      base: base.clone(),
      client: client.clone(),
    });
    Ok((base, client))
  }

  async fn request(
    &self,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
  ) -> anyhow::Result<Value> {
    let (base, client) = self.live().await?;
    let url = format!("{base}{path}");
    let mut req = client.request(method, url);
    if !self.username.is_empty() {
      req = req.basic_auth(&self.username, Some(&self.password));
    }
    if let Some(body) = body {
      req = req.json(&body);
    }
    let res = req.send().await?;
    let status = res.status();
    let text = res.text().await?;
    if !status.is_success() {
      return Err(anyhow!("elasticsearch {status}: {text}"));
    }
    if text.trim().is_empty() {
      return Ok(Value::Null);
    }
    serde_json::from_str(&text).or_else(|_| Ok(Value::String(text)))
  }

  async fn search_index(
    &self,
    index: &str,
    body: Value,
    limit: usize,
    offset: usize,
  ) -> anyhow::Result<RawArrowData> {
    if offset + limit.max(1) > DEEP_PAGE_THRESHOLD {
      return self.search_after(index, body, limit, offset).await;
    }
    let mut payload = body;
    if let Some(obj) = payload.as_object_mut() {
      obj.entry("from").or_insert(json!(offset));
      obj
        .entry("size")
        .or_insert(json!(if limit == 0 { SEARCH_PAGE } else { limit }));
      obj.entry("track_total_hits").or_insert(json!(true));
    }
    let path = format!("/{index}/_search");
    let value = self
      .request(reqwest::Method::POST, &path, Some(payload))
      .await?;
    hits_to_raw(&value, Some(format!("SEARCH {index}")))
  }

  async fn search_after(
    &self,
    index: &str,
    body: Value,
    limit: usize,
    offset: usize,
  ) -> anyhow::Result<RawArrowData> {
    let page = if limit == 0 { SEARCH_PAGE } else { limit };
    let mut search_after: Option<Value> = None;
    let mut skipped = 0usize;
    let mut collected = Vec::new();
    let mut total;
    loop {
      let mut payload = body.clone();
      if let Some(obj) = payload.as_object_mut() {
        obj.insert("size".into(), json!(page.max(SEARCH_PAGE)));
        obj.insert("track_total_hits".into(), json!(true));
        obj.insert("sort".into(), json!(["_doc"]));
        if let Some(cursor) = &search_after {
          obj.insert("search_after".into(), cursor.clone());
        }
      }
      let path = format!("/{index}/_search");
      let value = self
        .request(reqwest::Method::POST, &path, Some(payload))
        .await?;
      total = hit_total(&value);
      let hits = value
        .pointer("/hits/hits")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
      if hits.is_empty() {
        break;
      }
      for hit in &hits {
        if skipped < offset {
          skipped += 1;
          continue;
        }
        collected.push(hit_to_map(hit));
        if collected.len() >= page {
          break;
        }
      }
      search_after = hits.last().and_then(|h| h.get("sort").cloned());
      if collected.len() >= page || hits.len() < page.max(SEARCH_PAGE) {
        break;
      }
    }
    maps_to_raw(
      &collected,
      Some(format!("SEARCH {index}")),
      Some(total),
    )
  }
}

pub fn parse_es_query(input: &str, default_index: Option<&str>) -> anyhow::Result<(String, Value)> {
  let trimmed = input.trim().trim_end_matches(';');
  if trimmed.starts_with('{') {
    let value: Value = serde_json::from_str(trimmed)?;
    let index = value
      .get("index")
      .and_then(|v| v.as_str())
      .or(default_index)
      .ok_or_else(|| anyhow!("elasticsearch json query needs index"))?
      .to_string();
    let body = value
      .get("body")
      .cloned()
      .unwrap_or_else(|| {
        let mut obj = value.clone();
        if let Some(map) = obj.as_object_mut() {
          map.remove("index");
        }
        obj
      });
    return Ok((index, body));
  }
  if trimmed.to_ascii_uppercase().starts_with("SELECT") {
    return sql_to_search(trimmed, default_index);
  }
  if let Some(index) = default_index {
    return Ok((
      index.to_string(),
      json!({ "query": { "query_string": { "query": trimmed } } }),
    ));
  }
  Err(anyhow!(
    "Elasticsearch accepts JSON DSL, SELECT ... FROM index, or a query string when an index is selected"
  ))
}

fn sql_to_search(sql: &str, default_index: Option<&str>) -> anyhow::Result<(String, Value)> {
  let upper = sql.to_ascii_uppercase();
  let from_idx = upper
    .find(" FROM ")
    .ok_or_else(|| anyhow!("SELECT needs FROM index"))?;
  let select_part = sql[6..from_idx].trim();
  let rest = sql[from_idx + 6..].trim();
  let index = rest
    .split_whitespace()
    .next()
    .unwrap_or("")
    .trim_matches(|c| c == '`' || c == '"');
  let index = if index.is_empty() {
    default_index.unwrap_or("*").to_string()
  } else {
    split_table_ref(index).1
  };
  let mut body = json!({ "query": { "match_all": {} } });
  if select_part != "*" && !select_part.to_ascii_lowercase().starts_with("count(") {
    let fields: Vec<&str> = select_part
      .split(',')
      .map(|s| s.trim().trim_matches(|c| c == '`' || c == '"'))
      .filter(|s| !s.is_empty())
      .collect();
    body["_source"] = json!(fields);
  }
  if let Some(idx) = upper.find(" WHERE ") {
    let clause = sql[idx + 7..]
      .split(" ORDER BY ")
      .next()
      .unwrap_or("")
      .split(" LIMIT ")
      .next()
      .unwrap_or("")
      .trim();
    if !clause.is_empty() {
      body["query"] = json!({ "query_string": { "query": clause } });
    }
  }
  if let Some(idx) = upper.find(" LIMIT ") {
    if let Some(n) = sql[idx + 7..].split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
      body["size"] = json!(n);
    }
  }
  if let Some(idx) = upper.find(" OFFSET ") {
    if let Some(n) = sql[idx + 8..].split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
      body["from"] = json!(n);
    }
  }
  Ok((index, body))
}

fn hit_total(value: &Value) -> usize {
  value
    .pointer("/hits/total/value")
    .and_then(|v| v.as_u64())
    .or_else(|| value.pointer("/hits/total").and_then(|v| v.as_u64()))
    .unwrap_or(0) as usize
}

fn hit_to_map(hit: &Value) -> BTreeMap<String, Value> {
  let mut flat = BTreeMap::new();
  if let Some(id) = hit.get("_id") {
    flat.insert("_id".into(), id.clone());
  }
  if let Some(score) = hit.get("_score") {
    flat.insert("_score".into(), score.clone());
  }
  if let Some(source) = hit.get("_source") {
    flatten_json("", source, &mut flat);
  }
  flat
}

fn hits_to_raw(value: &Value, sql: Option<String>) -> anyhow::Result<RawArrowData> {
  let hits = value
    .pointer("/hits/hits")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  let rows: Vec<_> = hits.iter().map(hit_to_map).collect();
  maps_to_raw(&rows, sql, Some(hit_total(value)))
}

fn is_hidden_index(name: &str) -> bool {
  name.starts_with('.')
}

#[async_trait]
impl Connection for ElasticsearchConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let value = self
      .request(
        reqwest::Method::GET,
        "/_cat/indices?format=json&h=index,docs.count,store.size",
        None,
      )
      .await?;
    let mut tables = Vec::new();
    if let Some(items) = value.as_array() {
      for item in items {
        let name = item
          .get("index")
          .and_then(|v| v.as_str())
          .unwrap_or("")
          .to_string();
        if name.is_empty() || is_hidden_index(&name) {
          continue;
        }
        tables.push(Table {
          db_name: self
            .database
            .clone()
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "indices".into()),
          table_name: name,
          table_type: "index".into(),
          r#type: "table".into(),
          size: None,
          schema: None,
        });
      }
    }
    Ok(TreeNode {
      name: self.host.clone(),
      path: self.host.clone(),
      node_type: "root".into(),
      schema: None,
      children: Some(build_tree(tables)),
      size: None,
      comment: None,
    })
  }

  async fn list_databases(&self) -> anyhow::Result<Vec<String>> {
    Ok(vec![
      self
        .database
        .clone()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "indices".into()),
    ])
  }

  async fn query(&self, sql: &str, limit: usize, offset: usize) -> anyhow::Result<RawArrowData> {
    if sql.trim().to_ascii_uppercase().starts_with("SELECT")
      && sql.to_ascii_uppercase().contains("COUNT(")
    {
      let (index, _) = parse_es_query(sql, self.database.as_deref())?;
      let value = self
        .request(
          reqwest::Method::GET,
          &format!("/{index}/_count"),
          None,
        )
        .await?;
      let count = value.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
      return maps_to_raw(
        &[BTreeMap::from([("count".into(), Value::from(count))])],
        Some(sql.to_string()),
        Some(1),
      );
    }

    if sql.trim().to_ascii_uppercase().starts_with("POST ")
      || sql.trim().starts_with("GET ")
    {
      return self.raw_http(sql).await;
    }

    let (index, body) = parse_es_query(sql, self.database.as_deref())?;
    self.search_index(&index, body, limit, offset).await
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let res = self.query(sql, 0, 0).await?;
    Ok(res.total)
  }

  fn dialect(&self) -> &'static str {
    "elasticsearch"
  }

  async fn paging_query(
    &self,
    sql: &str,
    limit: Option<usize>,
    offset: Option<usize>,
  ) -> anyhow::Result<RawArrowData> {
    self
      .query(sql, limit.unwrap_or(SEARCH_PAGE), offset.unwrap_or(0))
      .await
  }

  async fn query_table(
    &self,
    table: &str,
    limit: usize,
    offset: usize,
    where_: &str,
    _order_by: &str,
    select_extras: &str,
  ) -> anyhow::Result<RawArrowData> {
    let index = table.rsplit('.').next().unwrap_or(table);
    let mut sql = format!("SELECT * FROM {index}");
    if !select_extras.trim().is_empty() {
      sql = format!("SELECT *{select_extras} FROM {index}");
    }
    if !where_.trim().is_empty() {
      sql.push_str(" WHERE ");
      sql.push_str(where_);
    }
    self.query(&sql, limit, offset).await
  }

  async fn show_schema(&self, _schema: &str) -> anyhow::Result<RawArrowData> {
    let value = self
      .request(
        reqwest::Method::GET,
        "/_cat/indices?format=json&h=index,docs.count,store.size,health,status",
        None,
      )
      .await?;
    let rows = value.as_array().cloned().unwrap_or_default();
    let maps: Vec<BTreeMap<String, Value>> = rows
      .into_iter()
      .filter(|item| {
        item
          .get("index")
          .and_then(|v| v.as_str())
          .map(|n| !is_hidden_index(n))
          .unwrap_or(false)
      })
      .map(|item| {
        let mut map = BTreeMap::new();
        flatten_json("", &item, &mut map);
        map
      })
      .collect();
    maps_to_raw(&maps, None, None)
  }

  async fn show_column(&self, _schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    let index = table.rsplit('.').next().unwrap_or(table);
    let value = self
      .request(
        reqwest::Method::GET,
        &format!("/{index}/_mapping"),
        None,
      )
      .await?;
    let mut rows = Vec::new();
    if let Some(props) = value
      .pointer(&format!("/{index}/mappings/properties"))
      .and_then(|v| v.as_object())
    {
      collect_mapping("", props, &mut rows);
    }
    maps_to_raw(&rows, None, None)
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let tree = self.get_db().await?;
    let mut out = Vec::new();
    if let Some(dbs) = tree.children {
      for db in dbs {
        if let Some(children) = db.children {
          collect_es_tables(&db.name, &children, &mut out, self).await?;
        }
      }
    }
    Ok(out)
  }

  async fn table_row_count(&self, table: &str, _where: &str) -> anyhow::Result<usize> {
    let index = table.rsplit('.').next().unwrap_or(table);
    let value = self
      .request(reqwest::Method::GET, &format!("/{index}/_count"), None)
      .await?;
    Ok(value.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize)
  }
}

impl ElasticsearchConnection {
  async fn raw_http(&self, sql: &str) -> anyhow::Result<RawArrowData> {
    let mut parts = sql.trim().splitn(2, ' ');
    let method = parts.next().unwrap_or("GET");
    let rest = parts.next().unwrap_or("/").trim();
    let (path, body) = if let Some((p, b)) = rest.split_once('\n') {
      (p.trim(), serde_json::from_str(b).ok())
    } else {
      (rest, None)
    };
    let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let value = self.request(method, path, body).await?;
    if value.pointer("/hits/hits").is_some() {
      hits_to_raw(&value, Some(sql.to_string()))
    } else {
      let mut map = BTreeMap::new();
      flatten_json("", &value, &mut map);
      maps_to_raw(&[map], Some(sql.to_string()), Some(1))
    }
  }
}

fn collect_mapping(
  prefix: &str,
  props: &serde_json::Map<String, Value>,
  rows: &mut Vec<BTreeMap<String, Value>>,
) {
  for (name, spec) in props {
    let path = if prefix.is_empty() {
      name.clone()
    } else {
      format!("{prefix}.{name}")
    };
    let ty = spec
      .get("type")
      .and_then(|v| v.as_str())
      .unwrap_or("object")
      .to_string();
    rows.push(BTreeMap::from([
      ("column_name".into(), Value::String(path.clone())),
      ("data_type".into(), Value::String(ty)),
    ]));
    if let Some(child) = spec.get("properties").and_then(|v| v.as_object()) {
      collect_mapping(&path, child, rows);
    }
  }
}

async fn collect_es_tables(
  db: &str,
  nodes: &[TreeNode],
  out: &mut Vec<Metadata>,
  conn: &ElasticsearchConnection,
) -> anyhow::Result<()> {
  for node in nodes {
    if node.node_type == "table" {
      let cols = conn.show_column(Some(db), &node.name).await?;
      let mut columns = Vec::new();
      for row in 0..cols.batch.num_rows() {
        columns.push((
          arrow_text(&cols, row, 0),
          arrow_text(&cols, row, 1),
        ));
      }
      out.push(Metadata {
        database: db.to_string(),
        schema: None,
        table: node.name.clone(),
        columns,
      });
    } else if let Some(children) = &node.children {
      Box::pin(collect_es_tables(db, children, out, conn)).await?;
    }
  }
  Ok(())
}

fn arrow_text(data: &RawArrowData, row: usize, col: usize) -> String {
  use arrow::array::{Array, StringArray};
  data
    .batch
    .column(col)
    .as_any()
    .downcast_ref::<StringArray>()
    .map(|a| {
      if a.is_null(row) {
        String::new()
      } else {
        a.value(row).to_string()
      }
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_select_into_search_body() {
    let (index, body) =
      parse_es_query("SELECT title FROM articles WHERE status:published LIMIT 5", None).unwrap();
    assert_eq!(index, "articles");
    assert_eq!(body["size"], json!(5));
    assert_eq!(body["_source"], json!(["title"]));
  }

  #[test]
  fn parses_json_dsl() {
    let (index, body) = parse_es_query(
      r#"{"index":"logs","query":{"match_all":{}},"size":2}"#,
      None,
    )
    .unwrap();
    assert_eq!(index, "logs");
    assert_eq!(body["size"], json!(2));
  }

  #[test]
  fn hides_dot_indices() {
    assert!(is_hidden_index(".security"));
    assert!(!is_hidden_index("logs"));
  }
}
