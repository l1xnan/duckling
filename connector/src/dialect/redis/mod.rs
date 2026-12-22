use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{anyhow, Context};
use async_trait::async_trait;
use redis::aio::MultiplexedConnection;
use redis::{Client, Value as RedisValue};
use serde_json::Value;
use tokio::sync::Mutex;

pub mod opt;

use crate::dialect::rows::maps_to_raw;
use crate::dialect::Connection;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{Metadata, RawArrowData, Table, TreeNode, build_tree};

const SCAN_COUNT: u64 = opt::SCAN_COUNT;
const KEY_PAGE: usize = opt::KEY_PAGE;

struct RedisLive {
  _tunnel: Option<SshTunnel>,
  client: Client,
}

pub struct RedisConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  live: Arc<Mutex<Option<RedisLive>>>,
}

impl Clone for RedisConnection {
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

impl std::fmt::Debug for RedisConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("RedisConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .field("database", &self.database)
      .finish_non_exhaustive()
  }
}

impl RedisConnection {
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

  fn db_index(&self) -> i64 {
    self
      .database
      .as_deref()
      .and_then(|d| d.trim_start_matches("db").parse().ok())
      .unwrap_or(0)
  }

  async fn client(&self) -> anyhow::Result<Client> {
    let mut guard = self.live.lock().await;
    if let Some(live) = guard.as_ref() {
      return Ok(live.client.clone());
    }
    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let port = self.port.parse().unwrap_or(6379);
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
          "6379".to_string()
        } else {
          self.port.clone()
        },
      )
    };
    let url = redis_url(
      &host,
      &port,
      &self.username,
      &self.password,
      self.db_index(),
    );
    let client = Client::open(url).context("open redis client")?;
    *guard = Some(RedisLive {
      _tunnel: tunnel,
      client: client.clone(),
    });
    Ok(client)
  }

  async fn conn(&self) -> anyhow::Result<MultiplexedConnection> {
    let client = self.client().await?;
    Ok(client.get_multiplexed_async_connection().await?)
  }

  async fn scan_keys(&self, pattern: &str, limit: usize) -> anyhow::Result<Vec<String>> {
    let mut conn = self.conn().await?;
    let mut cursor = 0u64;
    let mut keys = Vec::new();
    loop {
      let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
        .arg(cursor)
        .arg("MATCH")
        .arg(pattern)
        .arg("COUNT")
        .arg(SCAN_COUNT)
        .query_async(&mut conn)
        .await?;
      keys.extend(batch);
      cursor = next;
      if cursor == 0 || (limit != 0 && keys.len() >= limit) {
        break;
      }
    }
    if limit != 0 && keys.len() > limit {
      keys.truncate(limit);
    }
    Ok(keys)
  }

  async fn key_row(&self, key: &str) -> anyhow::Result<BTreeMap<String, Value>> {
    let mut conn = self.conn().await?;
    let (kind, ttl): (String, i64) = redis::pipe()
      .cmd("TYPE")
      .arg(key)
      .cmd("TTL")
      .arg(key)
      .query_async(&mut conn)
      .await?;
    let preview = preview_value(&mut conn, key, &kind).await?;
    Ok(BTreeMap::from([
      ("key".into(), Value::String(key.to_string())),
      ("type".into(), Value::String(kind)),
      ("ttl".into(), Value::from(ttl)),
      ("value".into(), Value::String(preview)),
    ]))
  }
}

pub fn redis_url(host: &str, port: &str, username: &str, password: &str, db: i64) -> String {
  let auth = if username.is_empty() && password.is_empty() {
    String::new()
  } else if username.is_empty() {
    format!(":{}@", urlencoding(password))
  } else {
    format!("{}:{}@", urlencoding(username), urlencoding(password))
  };
  format!("redis://{auth}{host}:{port}/{db}")
}

fn urlencoding(value: &str) -> String {
  url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

async fn preview_value(
  conn: &mut MultiplexedConnection,
  key: &str,
  kind: &str,
) -> anyhow::Result<String> {
  match kind {
    "string" => {
      let v: Option<String> = redis::cmd("GET").arg(key).query_async(conn).await?;
      Ok(v.unwrap_or_default())
    }
    "hash" => {
      let v: Vec<String> = redis::cmd("HGETALL").arg(key).query_async(conn).await?;
      Ok(pair_preview(&v))
    }
    "list" => {
      let v: Vec<String> = redis::cmd("LRANGE")
        .arg(key)
        .arg(0)
        .arg(20)
        .query_async(conn)
        .await?;
      Ok(v.join(", "))
    }
    "set" => {
      let (_cursor, v): (u64, Vec<String>) = redis::cmd("SSCAN")
        .arg(key)
        .arg(0)
        .arg("COUNT")
        .arg(opt::PREVIEW_LIMIT)
        .query_async(conn)
        .await?;
      Ok(v.into_iter().take(20).collect::<Vec<_>>().join(", "))
    }
    "zset" => {
      let v: Vec<String> = redis::cmd("ZRANGE")
        .arg(key)
        .arg(0)
        .arg(20)
        .arg("WITHSCORES")
        .query_async(conn)
        .await?;
      Ok(pair_preview(&v))
    }
    "stream" => {
      let len: i64 = redis::cmd("XLEN").arg(key).query_async(conn).await?;
      Ok(format!("stream:{len}"))
    }
    other => Ok(other.to_string()),
  }
}

fn pair_preview(values: &[String]) -> String {
  values
    .chunks(2)
    .take(20)
    .map(|pair| {
      if pair.len() == 2 {
        format!("{}={}", pair[0], pair[1])
      } else {
        pair[0].clone()
      }
    })
    .collect::<Vec<_>>()
    .join(", ")
}

pub fn parse_redis_command(input: &str) -> anyhow::Result<Vec<String>> {
  let trimmed = input.trim().trim_end_matches(';');
  if trimmed.starts_with('{') {
    let value: Value = serde_json::from_str(trimmed)?;
    let cmd = value
      .get("cmd")
      .and_then(|v| v.as_str())
      .ok_or_else(|| anyhow!("redis json command needs cmd"))?;
    let mut out = vec![cmd.to_string()];
    if let Some(args) = value.get("args").and_then(|v| v.as_array()) {
      for arg in args {
        out.push(match arg {
          Value::String(s) => s.clone(),
          other => other.to_string(),
        });
      }
    }
    return Ok(out);
  }
  if trimmed.to_ascii_uppercase().starts_with("SELECT") {
    return parse_select_as_scan(trimmed);
  }
  Ok(split_args(trimmed))
}

fn parse_select_as_scan(sql: &str) -> anyhow::Result<Vec<String>> {
  let upper = sql.to_ascii_uppercase();
  let pattern = if let Some(idx) = upper.find(" FROM ") {
    let rest = sql[idx + 6..].trim();
    rest
      .split_whitespace()
      .next()
      .unwrap_or("*")
      .trim_matches(|c| c == '`' || c == '"')
      .to_string()
  } else {
    "*".into()
  };
  let pattern = if pattern == "*" || pattern.eq_ignore_ascii_case("keys") {
    "*".into()
  } else if pattern.contains('*') {
    pattern
  } else {
    format!("{pattern}*")
  };
  Ok(vec![
    "SCAN".into(),
    "0".into(),
    "MATCH".into(),
    pattern,
    "COUNT".into(),
    SCAN_COUNT.to_string(),
  ])
}

fn split_args(input: &str) -> Vec<String> {
  let mut out = Vec::new();
  let mut cur = String::new();
  let mut quote: Option<char> = None;
  for ch in input.chars() {
    match quote {
      Some(q) if ch == q => quote = None,
      Some(_) => cur.push(ch),
      None if ch == '\'' || ch == '"' => quote = Some(ch),
      None if ch.is_whitespace() => {
        if !cur.is_empty() {
          out.push(std::mem::take(&mut cur));
        }
      }
      None => cur.push(ch),
    }
  }
  if !cur.is_empty() {
    out.push(cur);
  }
  out
}

fn redis_value_to_rows(value: RedisValue) -> Vec<BTreeMap<String, Value>> {
  match value {
    RedisValue::Nil => vec![BTreeMap::from([("value".into(), Value::Null)])],
    RedisValue::Int(n) => vec![BTreeMap::from([("value".into(), Value::from(n))])],
    RedisValue::BulkString(bytes) => vec![BTreeMap::from([(
      "value".into(),
      Value::String(String::from_utf8_lossy(&bytes).into_owned()),
    )])],
    RedisValue::SimpleString(s) => vec![BTreeMap::from([("value".into(), Value::String(s))])],
    RedisValue::Okay => vec![BTreeMap::from([("value".into(), Value::String("OK".into()))])],
    RedisValue::Array(items) | RedisValue::Set(items) => {
      if items.iter().all(|v| matches!(v, RedisValue::Array(_))) {
        items
          .into_iter()
          .enumerate()
          .map(|(i, item)| {
            BTreeMap::from([
              ("index".into(), Value::from(i as u64)),
              ("value".into(), Value::String(format!("{item:?}"))),
            ])
          })
          .collect()
      } else {
        items
          .into_iter()
          .enumerate()
          .map(|(i, item)| {
            BTreeMap::from([
              ("index".into(), Value::from(i as u64)),
              ("value".into(), redis_scalar(item)),
            ])
          })
          .collect()
      }
    }
    RedisValue::Map(pairs) => pairs
      .into_iter()
      .map(|(k, v)| {
        BTreeMap::from([
          ("field".into(), redis_scalar(k)),
          ("value".into(), redis_scalar(v)),
        ])
      })
      .collect(),
    other => vec![BTreeMap::from([(
      "value".into(),
      Value::String(format!("{other:?}")),
    )])],
  }
}

fn redis_scalar(value: RedisValue) -> Value {
  match value {
    RedisValue::Nil => Value::Null,
    RedisValue::Int(n) => Value::from(n),
    RedisValue::BulkString(bytes) => Value::String(String::from_utf8_lossy(&bytes).into_owned()),
    RedisValue::SimpleString(s) => Value::String(s),
    RedisValue::Okay => Value::String("OK".into()),
    other => Value::String(format!("{other:?}")),
  }
}

fn prefix_of(key: &str) -> String {
  opt::prefix_of(key)
}

#[async_trait]
impl Connection for RedisConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let keys = self.scan_keys("*", KEY_PAGE).await?;
    let mut prefixes: BTreeMap<String, usize> = BTreeMap::new();
    for key in &keys {
      *prefixes.entry(prefix_of(key)).or_default() += 1;
    }
    if prefixes.is_empty() {
      prefixes.insert("keys".into(), 0);
    }
    let db = format!("db{}", self.db_index());
    let tables = prefixes
      .into_iter()
      .map(|(name, _)| Table {
        db_name: db.clone(),
        table_name: name,
        table_type: "prefix".into(),
        r#type: "table".into(),
        size: None,
        schema: None,
      })
      .collect();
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
    let mut conn = self.conn().await?;
    let info: String = redis::cmd("INFO")
      .arg("keyspace")
      .query_async(&mut conn)
      .await
      .unwrap_or_default();
    let mut dbs: Vec<String> = info
      .lines()
      .filter_map(|line| line.split(':').next())
      .filter(|name| name.starts_with("db"))
      .map(|s| s.to_string())
      .collect();
    if dbs.is_empty() {
      dbs.push(format!("db{}", self.db_index()));
    }
    Ok(dbs)
  }

  async fn query(&self, sql: &str, limit: usize, offset: usize) -> anyhow::Result<RawArrowData> {
    let args = parse_redis_command(sql)?;
    if args.is_empty() {
      return Err(anyhow!("empty redis command"));
    }
    let cmd_name = args[0].to_ascii_uppercase();
    if opt::reject_keys(&cmd_name) {
      return Err(anyhow!(
        "KEYS is disabled; use SCAN or SELECT * FROM prefix"
      ));
    }
    if cmd_name == "SCAN" || sql.trim().to_ascii_uppercase().starts_with("SELECT") {
      let pattern = args
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("MATCH"))
        .map(|w| w[1].clone())
        .unwrap_or_else(|| "*".into());
      let mut keys = self.scan_keys(&pattern, 0).await?;
      keys.sort();
      let total = keys.len();
      let start = offset.min(total);
      let end = if limit == 0 {
        total
      } else {
        (start + limit).min(total)
      };
      let mut rows = Vec::new();
      for key in &keys[start..end] {
        rows.push(self.key_row(key).await?);
      }
      return maps_to_raw(&rows, Some(sql.to_string()), Some(total));
    }

    let mut conn = self.conn().await?;
    let mut cmd = redis::cmd(&args[0]);
    for arg in args.iter().skip(1) {
      cmd.arg(arg);
    }
    let value: RedisValue = cmd.query_async(&mut conn).await?;
    let rows = redis_value_to_rows(value);
    maps_to_raw(&rows, Some(sql.to_string()), Some(rows.len()))
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let res = self.query(sql, 0, 0).await?;
    Ok(res.total)
  }

  fn dialect(&self) -> &'static str {
    "redis"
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
    _where_: &str,
    _order_by: &str,
    _select_extras: &str,
  ) -> anyhow::Result<RawArrowData> {
    let prefix = table.rsplit('.').next().unwrap_or(table);
    let pattern = if prefix == "keys" {
      "*".to_string()
    } else {
      format!("{prefix}:*")
    };
    let sql = format!("SCAN 0 MATCH {pattern} COUNT {SCAN_COUNT}");
    self.query(&sql, limit, offset).await
  }

  async fn show_schema(&self, _schema: &str) -> anyhow::Result<RawArrowData> {
    self.query("SELECT * FROM keys", 0, 0).await
  }

  async fn show_column(&self, _schema: Option<&str>, _table: &str) -> anyhow::Result<RawArrowData> {
    let rows = vec![
      col_row("key", "string"),
      col_row("type", "string"),
      col_row("ttl", "int"),
      col_row("value", "string"),
    ];
    maps_to_raw(&rows, None, None)
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let tree = self.get_db().await?;
    let mut out = Vec::new();
    if let Some(dbs) = tree.children {
      for db in dbs {
        if let Some(tables) = db.children {
          collect_redis_tables(&db.name, &tables, &mut out);
        }
      }
    }
    Ok(out)
  }

  async fn table_row_count(&self, table: &str, _where: &str) -> anyhow::Result<usize> {
    let prefix = table.rsplit('.').next().unwrap_or(table);
    let pattern = if prefix == "keys" {
      "*".to_string()
    } else {
      format!("{prefix}:*")
    };
    Ok(self.scan_keys(&pattern, 0).await?.len())
  }
}

fn col_row(name: &str, ty: &str) -> BTreeMap<String, Value> {
  BTreeMap::from([
    ("column_name".into(), Value::String(name.into())),
    ("data_type".into(), Value::String(ty.into())),
  ])
}

fn collect_redis_tables(db: &str, nodes: &[TreeNode], out: &mut Vec<Metadata>) {
  for node in nodes {
    if node.node_type == "table" {
      out.push(Metadata {
        database: db.to_string(),
        schema: None,
        table: node.name.clone(),
        columns: vec![
          ("key".into(), "string".into()),
          ("type".into(), "string".into()),
          ("ttl".into(), "int".into()),
          ("value".into(), "string".into()),
        ],
      });
    } else if let Some(children) = &node.children {
      collect_redis_tables(db, children, out);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_plain_command() {
    assert_eq!(
      parse_redis_command("GET user:1").unwrap(),
      vec!["GET", "user:1"]
    );
  }

  #[test]
  fn parses_json_command() {
    let args = parse_redis_command(r#"{"cmd":"HGETALL","args":["user:1"]}"#).unwrap();
    assert_eq!(args, vec!["HGETALL", "user:1"]);
  }

  #[test]
  fn select_becomes_scan() {
    let args = parse_redis_command("SELECT * FROM user").unwrap();
    assert_eq!(args[0], "SCAN");
    assert!(args.contains(&"user*".to_string()));
  }

  #[test]
  fn prefix_groups_keys() {
    assert_eq!(prefix_of("user:1"), "user");
    assert_eq!(prefix_of("plain"), "keys");
  }
}
