use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{anyhow, Context};
use async_trait::async_trait;
use futures_util::TryStreamExt;
use mongodb::bson::{doc, Bson, Document};
use mongodb::options::{ClientOptions, FindOptions};
use mongodb::{Client, Collection};
use serde_json::Value;
use tokio::sync::Mutex;

pub mod opt;

use crate::dialect::rows::{flatten_json, maps_to_raw, split_table_ref};
use crate::dialect::Connection;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{Metadata, RawArrowData, Table, TreeNode, build_tree};

const SAMPLE_DOCS: i64 = opt::SAMPLE_DOCS;
const FIND_BATCH: u32 = opt::FIND_BATCH;

struct MongoLive {
  _tunnel: Option<SshTunnel>,
  client: Client,
}

pub struct MongoConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  live: Arc<Mutex<Option<MongoLive>>>,
}

impl Clone for MongoConnection {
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

impl std::fmt::Debug for MongoConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("MongoConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .field("database", &self.database)
      .finish_non_exhaustive()
  }
}

impl MongoConnection {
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

  async fn client(&self) -> anyhow::Result<Client> {
    let mut guard = self.live.lock().await;
    if let Some(live) = guard.as_ref() {
      return Ok(live.client.clone());
    }
    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let port = self.port.parse().unwrap_or(27017);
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
          "27017".to_string()
        } else {
          self.port.clone()
        },
      )
    };
    let uri = mongo_uri(&host, &port, &self.username, &self.password, self.database.as_deref());
    let mut options = ClientOptions::parse(&uri)
      .await
      .with_context(|| "parse mongodb uri")?;
    options.app_name = Some("duckling".to_string());
    let client = Client::with_options(options)?;
    *guard = Some(MongoLive {
      _tunnel: tunnel,
      client: client.clone(),
    });
    Ok(client)
  }

  fn db_name(&self) -> String {
    self
      .database
      .clone()
      .filter(|d| !d.is_empty())
      .unwrap_or_else(|| "test".to_string())
  }

  async fn collection(&self, table: &str) -> anyhow::Result<(String, Collection<Document>)> {
    let (schema, name) = split_table_ref(table);
    let db = schema.unwrap_or_else(|| self.db_name());
    let client = self.client().await?;
    Ok((db.clone(), client.database(&db).collection::<Document>(&name)))
  }
}

pub fn mongo_uri(
  host: &str,
  port: &str,
  username: &str,
  password: &str,
  database: Option<&str>,
) -> String {
  let auth = if username.is_empty() {
    String::new()
  } else {
    format!(
      "{}:{}@",
      urlencoding_lite(username),
      urlencoding_lite(password)
    )
  };
  let db = database.unwrap_or("");
  format!("mongodb://{auth}{host}:{port}/{db}")
}

fn urlencoding_lite(value: &str) -> String {
  url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

#[derive(Debug, Clone)]
pub struct MongoQuery {
  pub database: Option<String>,
  pub collection: String,
  pub filter: Document,
  pub projection: Option<Document>,
  pub sort: Option<Document>,
  pub skip: u64,
  pub limit: i64,
  pub count_only: bool,
}

pub fn parse_mongo_query(input: &str, default_db: &str) -> anyhow::Result<MongoQuery> {
  let trimmed = input.trim().trim_end_matches(';');
  if trimmed.starts_with('{') {
    return parse_json_query(trimmed, default_db);
  }
  if let Some(rest) = trimmed.strip_prefix("db.") {
    return parse_shell_query(rest, default_db);
  }
  parse_sql_query(trimmed, default_db)
}

fn parse_json_query(input: &str, default_db: &str) -> anyhow::Result<MongoQuery> {
  let value: Value = serde_json::from_str(input)?;
  let obj = value
    .as_object()
    .ok_or_else(|| anyhow!("mongodb json query must be an object"))?;
  let collection = obj
    .get("collection")
    .or_else(|| obj.get("find"))
    .and_then(|v| v.as_str())
    .ok_or_else(|| anyhow!("mongodb json query needs collection"))?
    .to_string();
  let filter = json_to_doc(obj.get("filter").unwrap_or(&Value::Object(Default::default())))?;
  let projection = obj.get("projection").map(json_to_doc).transpose()?;
  let sort = obj.get("sort").map(json_to_doc).transpose()?;
  Ok(MongoQuery {
    database: obj
      .get("database")
      .and_then(|v| v.as_str())
      .map(|s| s.to_string())
      .or_else(|| Some(default_db.to_string())),
    collection,
    filter,
    projection,
    sort,
    skip: obj.get("skip").and_then(|v| v.as_u64()).unwrap_or(0),
    limit: obj.get("limit").and_then(|v| v.as_i64()).unwrap_or(0),
    count_only: obj
      .get("count")
      .and_then(|v| v.as_bool())
      .unwrap_or(false),
  })
}

fn parse_shell_query(rest: &str, default_db: &str) -> anyhow::Result<MongoQuery> {
  let (collection, after) = rest
    .split_once('.')
    .ok_or_else(|| anyhow!("expected db.<collection>.find(...)"))?;
  let after = after.trim();
  if let Some(args) = after.strip_prefix("find(") {
    let args = args.trim_end_matches(')');
    let filter = if args.trim().is_empty() {
      Document::new()
    } else {
      json_to_doc(&serde_json::from_str(args).unwrap_or(Value::Object(Default::default())))?
    };
    return Ok(MongoQuery {
      database: Some(default_db.to_string()),
      collection: collection.to_string(),
      filter,
      projection: None,
      sort: None,
      skip: 0,
      limit: 0,
      count_only: false,
    });
  }
  if after.starts_with("countDocuments(") || after.starts_with("count(") {
    return Ok(MongoQuery {
      database: Some(default_db.to_string()),
      collection: collection.to_string(),
      filter: Document::new(),
      projection: None,
      sort: None,
      skip: 0,
      limit: 0,
      count_only: true,
    });
  }
  Err(anyhow!("unsupported mongodb shell command"))
}

fn parse_sql_query(sql: &str, default_db: &str) -> anyhow::Result<MongoQuery> {
  let upper = sql.to_ascii_uppercase();
  if !upper.starts_with("SELECT") {
    return Err(anyhow!(
      "MongoDB accepts JSON find commands, db.collection.find(), or SELECT ... FROM collection"
    ));
  }
  let from_idx = upper
    .find(" FROM ")
    .ok_or_else(|| anyhow!("SELECT query needs FROM collection"))?;
  let select_part = sql[6..from_idx].trim();
  let rest = sql[from_idx + 6..].trim();
  let mut tokens = rest.split_whitespace();
  let collection_ref = tokens
    .next()
    .ok_or_else(|| anyhow!("missing collection name"))?;
  let (schema, collection) = split_table_ref(collection_ref.trim_matches(|c| c == '`' || c == '"'));

  let mut filter = Document::new();
  let mut sort = None;
  let mut limit = 0i64;
  let mut skip = 0u64;
  let rest_upper = rest.to_ascii_uppercase();
  if let Some(idx) = rest_upper.find(" WHERE ") {
    let where_sql = &rest[idx + 7..];
    filter = parse_simple_where(where_sql)?;
  }
  if let Some(idx) = rest_upper.find(" ORDER BY ") {
    let order = rest[idx + 10..]
      .split_whitespace()
      .next()
      .unwrap_or("")
      .trim_matches(|c| c == '`' || c == '"');
    if !order.is_empty() {
      let dir = if rest_upper.contains(" DESC") { -1 } else { 1 };
      sort = Some(doc! { order: dir });
    }
  }
  if let Some(idx) = rest_upper.find(" LIMIT ") {
    limit = rest[idx + 7..]
      .split_whitespace()
      .next()
      .and_then(|s| s.parse().ok())
      .unwrap_or(0);
  }
  if let Some(idx) = rest_upper.find(" OFFSET ") {
    skip = rest[idx + 8..]
      .split_whitespace()
      .next()
      .and_then(|s| s.parse().ok())
      .unwrap_or(0);
  }

  let projection = if select_part == "*" {
    None
  } else {
    let mut doc = Document::new();
    for col in select_part.split(',') {
      let name = col
        .trim()
        .trim_matches(|c| c == '`' || c == '"')
        .split_whitespace()
        .next()
        .unwrap_or("");
      if !name.is_empty() {
        doc.insert(name, 1);
      }
    }
    if doc.is_empty() {
      None
    } else {
      Some(doc)
    }
  };

  let count_only = select_part.eq_ignore_ascii_case("count(*)")
    || select_part.to_ascii_lowercase().starts_with("count(");

  Ok(MongoQuery {
    database: schema.or_else(|| Some(default_db.to_string())),
    collection,
    filter,
    projection,
    sort,
    skip,
    limit,
    count_only,
  })
}

fn parse_simple_where(input: &str) -> anyhow::Result<Document> {
  let clause = input
    .split(" ORDER BY ")
    .next()
    .unwrap_or(input)
    .split(" LIMIT ")
    .next()
    .unwrap_or(input)
    .split(" OFFSET ")
    .next()
    .unwrap_or(input)
    .trim();
  if clause.is_empty() || clause == "1=1" {
    return Ok(Document::new());
  }
  let mut doc = Document::new();
  for part in clause.split(" AND ") {
    let part = part.trim();
    if let Some((k, v)) = part.split_once('=') {
      doc.insert(
        k.trim().trim_matches(|c| c == '`' || c == '"'),
        parse_sql_value(v.trim()),
      );
    }
  }
  Ok(doc)
}

fn parse_sql_value(raw: &str) -> Bson {
  let raw = raw.trim().trim_end_matches(';');
  if (raw.starts_with('\'') && raw.ends_with('\'')) || (raw.starts_with('"') && raw.ends_with('"')) {
    return Bson::String(raw[1..raw.len() - 1].replace("''", "'"));
  }
  if let Ok(i) = raw.parse::<i64>() {
    return Bson::Int64(i);
  }
  if let Ok(f) = raw.parse::<f64>() {
    return Bson::Double(f);
  }
  if raw.eq_ignore_ascii_case("true") {
    return Bson::Boolean(true);
  }
  if raw.eq_ignore_ascii_case("false") {
    return Bson::Boolean(false);
  }
  if raw.eq_ignore_ascii_case("null") {
    return Bson::Null;
  }
  Bson::String(raw.to_string())
}

fn json_to_doc(value: &Value) -> anyhow::Result<Document> {
  let bson = mongodb::bson::to_bson(value)?;
  match bson {
    Bson::Document(doc) => Ok(doc),
    other => Ok(doc! { "value": other }),
  }
}

fn bson_to_json(value: &Bson) -> Value {
  match value {
    Bson::Double(v) => serde_json::json!(v),
    Bson::String(v) => Value::String(v.clone()),
    Bson::Boolean(v) => Value::Bool(*v),
    Bson::Null => Value::Null,
    Bson::Int32(v) => serde_json::json!(v),
    Bson::Int64(v) => serde_json::json!(v),
    Bson::ObjectId(v) => Value::String(v.to_hex()),
    Bson::DateTime(v) => Value::String(v.try_to_rfc3339_string().unwrap_or_else(|_| v.to_string())),
    Bson::Document(doc) => {
      let mut map = serde_json::Map::new();
      for (k, v) in doc {
        map.insert(k.clone(), bson_to_json(v));
      }
      Value::Object(map)
    }
    Bson::Array(items) => Value::Array(items.iter().map(bson_to_json).collect()),
    other => Value::String(other.to_string()),
  }
}

fn document_to_map(doc: &Document) -> BTreeMap<String, Value> {
  let mut json = serde_json::Map::new();
  for (k, v) in doc {
    json.insert(k.clone(), bson_to_json(v));
  }
  let mut flat = BTreeMap::new();
  flatten_json("", &Value::Object(json), &mut flat);
  opt::project_browse_row(flat)
}

#[async_trait]
impl Connection for MongoConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let client = self.client().await?;
    let db_names = if let Some(db) = self.database.as_ref().filter(|d| !d.is_empty()) {
      vec![db.clone()]
    } else {
      client.list_database_names().await?
    };
    let mut tables = Vec::new();
    for db in db_names {
      if opt::is_hidden_database(&db) {
        continue;
      }
      let names = client.database(&db).list_collection_names().await?;
      for name in names {
        tables.push(Table {
          db_name: db.clone(),
          table_name: name,
          table_type: "collection".into(),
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
    let client = self.client().await?;
    let names = client.list_database_names().await?;
    Ok(
      names
        .into_iter()
        .filter(|n| !opt::is_hidden_database(n))
        .collect(),
    )
  }

  async fn query(&self, sql: &str, limit: usize, offset: usize) -> anyhow::Result<RawArrowData> {
    let mut parsed = parse_mongo_query(sql, &self.db_name())?;
    if parsed.limit == 0 && limit != 0 {
      parsed.limit = limit as i64;
    }
    if parsed.skip == 0 && offset != 0 {
      parsed.skip = offset as u64;
    }
    let db = parsed
      .database
      .clone()
      .unwrap_or_else(|| self.db_name());
    let client = self.client().await?;
    let coll = client
      .database(&db)
      .collection::<Document>(&parsed.collection);

    if parsed.count_only {
      let total = coll.count_documents(parsed.filter.clone()).await? as usize;
      return maps_to_raw(
        &[BTreeMap::from([("count".into(), Value::from(total as u64))])],
        Some(sql.to_string()),
        Some(1),
      );
    }

    let mut options = FindOptions::builder()
      .batch_size(FIND_BATCH)
      .projection(parsed.projection.clone())
      .sort(parsed.sort.clone().or_else(|| Some(opt::default_sort_id())))
      .skip(parsed.skip)
      .max_time(std::time::Duration::from_millis(opt::MAX_TIME_MS))
      .build();
    if parsed.limit > 0 {
      options.limit = Some(parsed.limit);
    }
    let mut cursor = coll.find(parsed.filter.clone()).with_options(options).await?;
    let mut rows = Vec::new();
    while let Some(doc) = cursor.try_next().await? {
      rows.push(document_to_map(&doc));
    }
    let total = coll
      .count_documents(parsed.filter)
      .await
      .ok()
      .map(|n| n as usize);
    maps_to_raw(&rows, Some(sql.to_string()), total)
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let parsed = parse_mongo_query(sql, &self.db_name())?;
    let db = parsed.database.unwrap_or_else(|| self.db_name());
    let client = self.client().await?;
    let coll = client
      .database(&db)
      .collection::<Document>(&parsed.collection);
    Ok(coll.count_documents(parsed.filter).await? as usize)
  }

  fn dialect(&self) -> &'static str {
    "mongodb"
  }

  async fn paging_query(
    &self,
    sql: &str,
    limit: Option<usize>,
    offset: Option<usize>,
  ) -> anyhow::Result<RawArrowData> {
    self
      .query(sql, limit.unwrap_or(0), offset.unwrap_or(0))
      .await
  }

  async fn query_table(
    &self,
    table: &str,
    limit: usize,
    offset: usize,
    where_: &str,
    order_by: &str,
    _select_extras: &str,
  ) -> anyhow::Result<RawArrowData> {
    let mut sql = format!("SELECT * FROM {table}");
    if !where_.trim().is_empty() {
      sql.push_str(" WHERE ");
      sql.push_str(where_);
    }
    if !order_by.trim().is_empty() {
      sql.push_str(" ORDER BY ");
      sql.push_str(order_by);
    }
    self.query(&sql, limit, offset).await
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    let client = self.client().await?;
    let names = client.database(schema).list_collection_names().await?;
    let rows: Vec<BTreeMap<String, Value>> = names
      .into_iter()
      .map(|name| {
        BTreeMap::from([
          ("table_schema".into(), Value::String(schema.to_string())),
          ("table_name".into(), Value::String(name)),
          ("table_type".into(), Value::String("COLLECTION".into())),
        ])
      })
      .collect();
    maps_to_raw(&rows, None, None)
  }

  async fn show_column(&self, schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    let (db, coll) = self.collection(table).await?;
    let db = schema.unwrap_or(&db);
    let client = self.client().await?;
    let coll = client.database(db).collection::<Document>(&coll.name().to_string());
    let mut cursor = coll
      .find(doc! {})
      .limit(SAMPLE_DOCS)
      .projection(doc! {})
      .await?;
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    while let Some(doc) = cursor.try_next().await? {
      for (k, v) in document_to_map(&doc) {
        keys.entry(k).or_insert_with(|| json_type_name(&v));
      }
    }
    let rows: Vec<BTreeMap<String, Value>> = keys
      .into_iter()
      .map(|(name, ty)| {
        BTreeMap::from([
          ("column_name".into(), Value::String(name)),
          ("data_type".into(), Value::String(ty)),
        ])
      })
      .collect();
    maps_to_raw(&rows, None, None)
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let tree = self.get_db().await?;
    let mut out = Vec::new();
    if let Some(dbs) = tree.children {
      for db in dbs {
        if let Some(children) = db.children {
          collect_mongo_tables(&db.name, &children, &mut out, self).await?;
        }
      }
    }
    Ok(out)
  }

  async fn table_row_count(&self, table: &str, where_: &str) -> anyhow::Result<usize> {
    let (_db, coll) = self.collection(table).await?;
    let filter = if where_.trim().is_empty() {
      Document::new()
    } else {
      parse_simple_where(where_)?
    };
    if opt::estimated_count_allowed(&filter) {
      Ok(coll.estimated_document_count().await? as usize)
    } else {
      Ok(coll.count_documents(filter).await? as usize)
    }
  }

  fn start_quote(&self) -> &'static str {
    ""
  }

  fn end_quote(&self) -> &'static str {
    ""
  }
}

fn json_type_name(value: &Value) -> String {
  match value {
    Value::Null => "null".into(),
    Value::Bool(_) => "bool".into(),
    Value::Number(_) => "number".into(),
    Value::String(_) => "string".into(),
    Value::Array(_) => "array".into(),
    Value::Object(_) => "object".into(),
  }
}

async fn collect_mongo_tables(
  db: &str,
  nodes: &[TreeNode],
  out: &mut Vec<Metadata>,
  conn: &MongoConnection,
) -> anyhow::Result<()> {
  for node in nodes {
    if node.node_type == "table" || node.node_type == "view" {
      let cols = conn.show_column(Some(db), &node.name).await?;
      let mut columns = Vec::new();
      let name_idx = cols
        .titles
        .as_ref()
        .and_then(|t| t.iter().position(|c| c.name == "column_name"))
        .unwrap_or(0);
      let type_idx = cols
        .titles
        .as_ref()
        .and_then(|t| t.iter().position(|c| c.name == "data_type"))
        .unwrap_or(1);
      for row in 0..cols.batch.num_rows() {
        let name = arrow_cell(&cols, row, name_idx);
        let ty = arrow_cell(&cols, row, type_idx);
        columns.push((name, ty));
      }
      out.push(Metadata {
        database: db.to_string(),
        schema: None,
        table: node.name.clone(),
        columns,
      });
    } else if let Some(children) = &node.children {
      Box::pin(collect_mongo_tables(db, children, out, conn)).await?;
    }
  }
  Ok(())
}

fn arrow_cell(data: &RawArrowData, row: usize, col: usize) -> String {
  use arrow::array::{Array, StringArray};
  data
    .batch
    .column(col)
    .as_any()
    .downcast_ref::<StringArray>()
    .and_then(|a| {
      if a.is_null(row) {
        None
      } else {
        Some(a.value(row).to_string())
      }
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_select_with_projection_and_limit() {
    let q = parse_mongo_query(
      "SELECT name, age FROM users WHERE age = 3 ORDER BY name LIMIT 10 OFFSET 5",
      "app",
    )
    .unwrap();
    assert_eq!(q.collection, "users");
    assert_eq!(q.limit, 10);
    assert_eq!(q.skip, 5);
    assert!(q.projection.unwrap().contains_key("name"));
    assert_eq!(q.filter.get_i64("age").ok(), Some(3));
  }

  #[test]
  fn parses_json_find() {
    let q = parse_mongo_query(
      r#"{"collection":"orders","filter":{"status":"paid"},"limit":20}"#,
      "shop",
    )
    .unwrap();
    assert_eq!(q.collection, "orders");
    assert_eq!(q.limit, 20);
    assert_eq!(q.filter.get_str("status").unwrap(), "paid");
  }

  #[test]
  fn parses_shell_find() {
    let q = parse_mongo_query(r#"db.users.find({"active":true})"#, "app").unwrap();
    assert_eq!(q.collection, "users");
    assert_eq!(q.filter.get_bool("active").unwrap(), true);
  }
}
