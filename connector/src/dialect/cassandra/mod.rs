use std::sync::Arc;

use anyhow::{anyhow, Context};
use async_trait::async_trait;
use scylla::client::session::Session;
use scylla::client::session_builder::SessionBuilder;
use scylla::response::query_result::QueryResult;
use scylla::value::{CqlValue, Row};
use tokio::sync::Mutex;

pub mod opt;

use crate::dialect::rows::{columns_to_raw, split_table_ref};
use crate::dialect::Connection;
use crate::preview::PreviewCell;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{Metadata, RawArrowData, Table, TreeNode, build_tree};

const PAGE_SIZE: i32 = opt::PAGE_SIZE;

struct CassandraLive {
  _tunnel: Option<SshTunnel>,
  session: Session,
}

pub struct CassandraConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  live: Arc<Mutex<Option<CassandraLive>>>,
}

impl Clone for CassandraConnection {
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

impl std::fmt::Debug for CassandraConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("CassandraConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .field("database", &self.database)
      .finish_non_exhaustive()
  }
}

impl CassandraConnection {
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

  async fn ensure_live(&self) -> anyhow::Result<()> {
    let mut guard = self.live.lock().await;
    if guard.is_some() {
      return Ok(());
    }
    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let port = self.port.parse().unwrap_or(9042);
      Some(SshTunnel::open(&ssh_config, &self.host, port)?)
    } else {
      None
    };
    let (host, port) = if let Some(tunnel) = tunnel.as_ref() {
      ("127.0.0.1".to_string(), tunnel.local_port())
    } else {
      (
        self.host.clone(),
        self.port.parse().unwrap_or(9042),
      )
    };
    let mut builder = SessionBuilder::new().known_node(format!("{host}:{port}"));
    if !self.username.is_empty() {
      builder = builder.user(&self.username, &self.password);
    }
    if let Some(ks) = self.database.as_ref().filter(|d| !d.is_empty()) {
      builder = builder.use_keyspace(ks, false);
    }
    let session = builder
      .build()
      .await
      .with_context(|| format!("cassandra connect {host}:{port}"))?;
    *guard = Some(CassandraLive {
      _tunnel: tunnel,
      session,
    });
    Ok(())
  }

  async fn query_rows(
    &self,
    sql: &str,
  ) -> anyhow::Result<(Vec<String>, Vec<String>, Vec<Vec<PreviewCell>>)> {
    self.ensure_live().await?;
    let mut guard = self.live.lock().await;
    let live = guard
      .as_mut()
      .ok_or_else(|| anyhow!("cassandra session missing"))?;
    let result: QueryResult = match live.session.prepare(sql).await {
      Ok(mut stmt) => {
        stmt.set_page_size(PAGE_SIZE);
        stmt.set_consistency(scylla::statement::Consistency::LocalOne);
        live.session.execute_unpaged(&stmt, ()).await?
      }
      Err(_) => live.session.query_unpaged(sql, ()).await?,
    };
    rows_from_result(result)
  }
}

fn rows_from_result(
  result: QueryResult,
) -> anyhow::Result<(Vec<String>, Vec<String>, Vec<Vec<PreviewCell>>)> {
  let rows_result = result.into_rows_result()?;
  let names: Vec<String> = rows_result
    .column_specs()
    .iter()
    .map(|c| c.name().to_string())
    .collect();
  let types: Vec<String> = rows_result
    .column_specs()
    .iter()
    .map(|c| format!("{:?}", c.typ()))
    .collect();
  let mut rows = Vec::new();
  for row in rows_result.rows::<Row>()? {
    let row = row?;
    let mut cells = Vec::with_capacity(row.columns.len());
    for col in row.columns {
      cells.push(cql_to_cell(col));
    }
    rows.push(cells);
  }
  Ok((names, types, rows))
}

fn cql_to_cell(value: Option<CqlValue>) -> PreviewCell {
  match value {
    None => PreviewCell::Null,
    Some(CqlValue::Boolean(v)) => PreviewCell::Bool(v),
    Some(CqlValue::TinyInt(v)) => PreviewCell::Int(v as i64),
    Some(CqlValue::SmallInt(v)) => PreviewCell::Int(v as i64),
    Some(CqlValue::Int(v)) => PreviewCell::Int(v as i64),
    Some(CqlValue::BigInt(v)) => PreviewCell::Int(v),
    Some(CqlValue::Counter(v)) => PreviewCell::Int(v.0),
    Some(CqlValue::Float(v)) => PreviewCell::Float(v as f64),
    Some(CqlValue::Double(v)) => PreviewCell::Float(v),
    Some(CqlValue::Text(v)) | Some(CqlValue::Ascii(v)) => PreviewCell::Text(v),
    Some(CqlValue::Blob(v)) => PreviewCell::Bytes(v),
    Some(CqlValue::Uuid(v)) => PreviewCell::Text(v.to_string()),
    Some(CqlValue::Timeuuid(v)) => PreviewCell::Text(v.to_string()),
    Some(other) => PreviewCell::Text(format!("{other:?}")),
  }
}

pub fn quote_ident(name: &str) -> String {
  format!("\"{}\"", name.replace('"', "\"\""))
}

fn is_system_keyspace(name: &str) -> bool {
  opt::is_system_keyspace(name)
}

#[async_trait]
impl Connection for CassandraConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let sql = "SELECT keyspace_name, table_name FROM system_schema.tables";
    let (_, _, rows) = self.query_rows(sql).await?;
    let mut tables = Vec::new();
    for row in rows {
      let ks = cell_text(row.first());
      if is_system_keyspace(&ks) {
        continue;
      }
      if let Some(filter) = self.database.as_ref().filter(|d| !d.is_empty())
        && &ks != filter
      {
        continue;
      }
      tables.push(Table {
        db_name: ks,
        table_name: cell_text(row.get(1)),
        table_type: "table".into(),
        r#type: "table".into(),
        size: None,
        schema: None,
      });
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
    let (_, _, rows) = self
      .query_rows("SELECT keyspace_name FROM system_schema.keyspaces")
      .await?;
    Ok(
      rows
        .into_iter()
        .map(|r| cell_text(r.first()))
        .filter(|n| !is_system_keyspace(n))
        .collect(),
    )
  }

  async fn query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    let (names, types, rows) = self.query_rows(sql).await?;
    columns_to_raw(&names, &types, &rows, Some(sql.to_string()), None)
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let (_, _, rows) = self.query_rows(sql).await?;
    Ok(
      rows
        .first()
        .and_then(|r| r.first())
        .map(|c| match c {
          PreviewCell::Int(n) => (*n).max(0) as usize,
          PreviewCell::Text(s) => s.parse().unwrap_or(0),
          _ => 0,
        })
        .unwrap_or(0),
    )
  }

  fn dialect(&self) -> &'static str {
    "cassandra"
  }

  async fn paging_query(
    &self,
    sql: &str,
    limit: Option<usize>,
    offset: Option<usize>,
  ) -> anyhow::Result<RawArrowData> {
    let mut page = sql.trim().trim_end_matches(';').to_string();
    if let Some(limit) = limit
      && !page.to_ascii_uppercase().contains(" LIMIT ")
    {
      page = format!("{page} LIMIT {limit}");
    }
    let mut res = self.query(&page, 0, 0).await?;
    if offset.unwrap_or(0) > 0 {
      // Cassandra has no OFFSET; skip already-fetched prefix after a larger LIMIT.
      let need = limit.unwrap_or(res.batch.num_rows()) + offset.unwrap_or(0);
      let wide = format!(
        "{} LIMIT {need}",
        sql.trim().trim_end_matches(';')
      );
      res = self.query(&wide, 0, 0).await?;
      let skip = offset.unwrap_or(0);
      if skip < res.batch.num_rows() {
        res.batch = res.batch.slice(skip, res.batch.num_rows() - skip);
      }
    }
    res.sql = Some(sql.to_string());
    Ok(res)
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    let sql = format!(
      "SELECT keyspace_name, table_name FROM system_schema.tables WHERE keyspace_name = {}",
      cql_literal(schema)
    );
    self.query(&sql, 0, 0).await
  }

  async fn show_column(&self, schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    let (ks, name) = split_table_ref(table);
    let ks = schema
      .map(|s| s.to_string())
      .or(ks)
      .or_else(|| self.database.clone())
      .unwrap_or_default();
    let sql = format!(
      "SELECT column_name, type FROM system_schema.columns WHERE keyspace_name = {} AND table_name = {}",
      cql_literal(&ks),
      cql_literal(&name)
    );
    self.query(&sql, 0, 0).await
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let (_, _, rows) = self
      .query_rows("SELECT keyspace_name, table_name, column_name, type FROM system_schema.columns")
      .await?;
    let mut groups: std::collections::HashMap<(String, String), Vec<(String, String)>> =
      std::collections::HashMap::new();
    for row in rows {
      let ks = cell_text(row.first());
      if is_system_keyspace(&ks) {
        continue;
      }
      groups
        .entry((ks, cell_text(row.get(1))))
        .or_default()
        .push((cell_text(row.get(2)), cell_text(row.get(3))));
    }
    Ok(
      groups
        .into_iter()
        .map(|((database, table), columns)| Metadata {
          database,
          schema: None,
          table,
          columns,
        })
        .collect(),
    )
  }

  async fn table_row_count(&self, table: &str, _where: &str) -> anyhow::Result<usize> {
    let sql = format!("SELECT COUNT(*) FROM {}", self.quote_table_ref(table));
    self.query_count(&sql).await
  }

  fn start_quote(&self) -> &'static str {
    "\""
  }

  fn end_quote(&self) -> &'static str {
    "\""
  }
}

fn cql_literal(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

fn cell_text(cell: Option<&PreviewCell>) -> String {
  match cell {
    Some(PreviewCell::Text(s)) => s.clone(),
    Some(PreviewCell::Int(n)) => n.to_string(),
    _ => String::new(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn quotes_cql_identifiers() {
    assert_eq!(quote_ident("orders"), "\"orders\"");
    assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
  }

  #[test]
  fn hides_system_keyspaces() {
    assert!(is_system_keyspace("system_schema"));
    assert!(!is_system_keyspace("analytics"));
  }
}
