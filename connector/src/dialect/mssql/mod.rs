use std::sync::Arc;

use anyhow::{Context, anyhow};
use async_trait::async_trait;
use tiberius::{AuthMethod, Client, ColumnData, Config, QueryItem};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
use futures_util::TryStreamExt;

pub mod opt;

use crate::dialect::rows::{columns_to_raw, sql_literal, split_table_ref};
use crate::dialect::Connection;
use crate::preview::PreviewCell;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{FunctionMeta, Metadata, RawArrowData, Table, TreeNode, build_tree};

type TdsClient = Client<Compat<TcpStream>>;

struct MssqlLive {
  _tunnel: Option<SshTunnel>,
  client: TdsClient,
}

pub struct MssqlConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  live: Arc<Mutex<Option<MssqlLive>>>,
}

impl Clone for MssqlConnection {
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

impl std::fmt::Debug for MssqlConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("MssqlConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .field("username", &self.username)
      .field("database", &self.database)
      .finish_non_exhaustive()
  }
}

impl MssqlConnection {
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

  fn default_port(&self) -> u16 {
    self.port.parse().unwrap_or(1433)
  }

  async fn connect_client(&self) -> anyhow::Result<(Option<SshTunnel>, TdsClient)> {
    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      Some(SshTunnel::open(&ssh_config, &self.host, self.default_port())?)
    } else {
      None
    };
    let (host, port) = if let Some(tunnel) = tunnel.as_ref() {
      ("127.0.0.1".to_string(), tunnel.local_port())
    } else {
      (self.host.clone(), self.default_port())
    };

    let mut config = Config::new();
    config.host(&host);
    config.port(port);
    config.authentication(AuthMethod::sql_server(&self.username, &self.password));
    if let Some(db) = self.database.as_ref().filter(|d| !d.is_empty()) {
      config.database(db);
    }
    config.trust_cert();

    let tcp = TcpStream::connect(config.get_addr())
      .await
      .with_context(|| format!("sql server tcp connect {host}:{port}"))?;
    tcp.set_nodelay(true)?;
    let client = Client::connect(config, tcp.compat_write())
      .await
      .context("sql server tds handshake")?;
    Ok((tunnel, client))
  }

  async fn query_rows(&self, sql: &str) -> anyhow::Result<(Vec<String>, Vec<String>, Vec<Vec<PreviewCell>>)> {
    let mut guard = self.live.lock().await;
    if guard.is_none() {
      let (tunnel, client) = self.connect_client().await?;
      *guard = Some(MssqlLive {
        _tunnel: tunnel,
        client,
      });
    }
    let live = guard
      .as_mut()
      .ok_or_else(|| anyhow!("sql server live session missing"))?;
    let mut stream = live.client.query(sql, &[]).await?;
    let mut names = Vec::new();
    let mut types = Vec::new();
    let mut rows = Vec::new();
    while let Some(item) = stream.try_next().await? {
      match item {
        QueryItem::Metadata(meta) => {
          names = meta
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();
          types = meta
            .columns()
            .iter()
            .map(|c| format!("{:?}", c.column_type()))
            .collect();
        }
        QueryItem::Row(row) => {
          if names.is_empty() {
            names = row
              .columns()
              .iter()
              .map(|c| c.name().to_string())
              .collect();
            types = row
              .columns()
              .iter()
              .map(|c| format!("{:?}", c.column_type()))
              .collect();
          }
          let mut cells = Vec::with_capacity(row.len());
          for cell in row.into_iter() {
            cells.push(tds_to_cell(cell));
          }
          rows.push(cells);
        }
      }
    }
    Ok((names, types, rows))
  }
}

fn tds_to_cell(data: ColumnData<'static>) -> PreviewCell {
  match data {
    ColumnData::U8(v) => v.map(|n| PreviewCell::Int(n as i64)).unwrap_or(PreviewCell::Null),
    ColumnData::I16(v) => v.map(|n| PreviewCell::Int(n as i64)).unwrap_or(PreviewCell::Null),
    ColumnData::I32(v) => v.map(|n| PreviewCell::Int(n as i64)).unwrap_or(PreviewCell::Null),
    ColumnData::I64(v) => v.map(PreviewCell::Int).unwrap_or(PreviewCell::Null),
    ColumnData::F32(v) => v
      .map(|n| PreviewCell::Float(n as f64))
      .unwrap_or(PreviewCell::Null),
    ColumnData::F64(v) => v.map(PreviewCell::Float).unwrap_or(PreviewCell::Null),
    ColumnData::Bit(v) => v.map(PreviewCell::Bool).unwrap_or(PreviewCell::Null),
    ColumnData::String(v) => v
      .map(|s| PreviewCell::Text(s.into_owned()))
      .unwrap_or(PreviewCell::Null),
    ColumnData::Guid(v) => v
      .map(|g| PreviewCell::Text(g.to_string()))
      .unwrap_or(PreviewCell::Null),
    ColumnData::Binary(v) => v
      .map(|b| PreviewCell::Bytes(b.into_owned()))
      .unwrap_or(PreviewCell::Null),
    ColumnData::Numeric(v) => v
      .map(|n| PreviewCell::Text(n.to_string()))
      .unwrap_or(PreviewCell::Null),
    ColumnData::Xml(v) => v
      .map(|x| PreviewCell::Text(x.to_string()))
      .unwrap_or(PreviewCell::Null),
    ColumnData::DateTime(v) => v
      .map(|d| PreviewCell::Text(format!("{d:?}")))
      .unwrap_or(PreviewCell::Null),
    ColumnData::SmallDateTime(v) => v
      .map(|d| PreviewCell::Text(format!("{d:?}")))
      .unwrap_or(PreviewCell::Null),
    ColumnData::Date(v) => v
      .map(|d| PreviewCell::Text(format!("{d:?}")))
      .unwrap_or(PreviewCell::Null),
    ColumnData::Time(v) => v
      .map(|d| PreviewCell::Text(format!("{d:?}")))
      .unwrap_or(PreviewCell::Null),
    ColumnData::DateTime2(v) => v
      .map(|d| PreviewCell::Text(format!("{d:?}")))
      .unwrap_or(PreviewCell::Null),
    ColumnData::DateTimeOffset(v) => v
      .map(|d| PreviewCell::Text(format!("{d:?}")))
      .unwrap_or(PreviewCell::Null),
  }
}

pub fn quote_ident(name: &str) -> String {
  format!("[{}]", name.replace(']', "]]"))
}

pub fn page_sql(sql: &str, limit: Option<usize>, offset: Option<usize>) -> String {
  opt::page_sql(sql, limit, offset)
}

pub fn count_wrap(sql: &str) -> String {
  opt::count_wrap(sql)
}

#[async_trait]
impl Connection for MssqlConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let sql = opt::tables_sql();
    let (_, _, rows) = self.query_rows(sql).await?;
    let tables = rows
      .into_iter()
      .map(|row| Table {
        db_name: cell_text(row.first()),
        schema: Some(cell_text(row.get(1))),
        table_name: cell_text(row.get(2)),
        table_type: cell_text(row.get(3)),
        r#type: cell_text(row.get(4)),
        size: None,
      })
      .collect();
    Ok(TreeNode {
      name: self.host.clone(),
      path: self.host.clone(),
      node_type: "root".to_string(),
      schema: None,
      children: Some(build_tree(tables)),
      size: None,
      comment: None,
    })
  }

  async fn list_databases(&self) -> anyhow::Result<Vec<String>> {
    let (_, _, rows) = self
      .query_rows(opt::databases_sql())
      .await?;
    Ok(rows.into_iter().map(|r| cell_text(r.first())).collect())
  }

  async fn query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    let (names, types, rows) = self.query_rows(sql).await?;
    columns_to_raw(&names, &types, &rows, Some(sql.to_string()), None)
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let (_, _, rows) = self.query_rows(sql).await?;
    Ok(rows
      .first()
      .and_then(|r| r.first())
      .map(cell_usize)
      .unwrap_or(0))
  }

  fn dialect(&self) -> &'static str {
    "mssql"
  }

  async fn paging_query(
    &self,
    sql: &str,
    limit: Option<usize>,
    offset: Option<usize>,
  ) -> anyhow::Result<RawArrowData> {
    let page_sql = page_sql(sql, limit, offset);
    let mut res = self.query(&page_sql, 0, 0).await?;
    if let Ok(count) = self.query_count(&count_wrap(sql)).await {
      res.total = count;
    }
    res.sql = Some(sql.to_string());
    Ok(res)
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    let sql = format!(
      "SELECT * FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_SCHEMA = {} ORDER BY TABLE_TYPE, TABLE_NAME",
      sql_literal(schema)
    );
    self.query(&sql, 0, 0).await
  }

  async fn show_column(&self, schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    let (parsed_schema, name) = split_table_ref(table);
    let schema = schema
      .map(|s| s.to_string())
      .or(parsed_schema)
      .unwrap_or_else(|| opt::default_schema().to_string());
    let sql = format!(
      "SELECT * FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} ORDER BY ORDINAL_POSITION",
      sql_literal(&schema),
      sql_literal(&name)
    );
    self.query(&sql, 0, 0).await
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let sql = "
      SELECT TABLE_SCHEMA, TABLE_NAME, COLUMN_NAME, DATA_TYPE
      FROM INFORMATION_SCHEMA.COLUMNS
      ORDER BY TABLE_SCHEMA, TABLE_NAME, ORDINAL_POSITION
    ";
    let (_, _, rows) = self.query_rows(sql).await?;
    let mut groups: std::collections::HashMap<(String, String), Vec<(String, String)>> =
      std::collections::HashMap::new();
    for row in rows {
      groups
        .entry((cell_text(row.first()), cell_text(row.get(1))))
        .or_default()
        .push((cell_text(row.get(2)), cell_text(row.get(3))));
    }
    Ok(
      groups
        .into_iter()
        .map(|((schema, table), columns)| Metadata {
          database: schema.clone(),
          schema: Some(schema),
          table,
          columns,
        })
        .collect(),
    )
  }

  async fn functions(&self) -> anyhow::Result<Vec<FunctionMeta>> {
    let sql = "SELECT ROUTINE_NAME, ROUTINE_TYPE FROM INFORMATION_SCHEMA.ROUTINES ORDER BY ROUTINE_NAME";
    let (_, _, rows) = self.query_rows(sql).await?;
    Ok(
      rows
        .into_iter()
        .map(|row| FunctionMeta {
          name: cell_text(row.first()),
          kind: Some(cell_text(row.get(1))),
        })
        .collect(),
    )
  }

  async fn table_row_count(&self, table: &str, where_: &str) -> anyhow::Result<usize> {
    self.query_count(&self._table_count_sql(table, where_)).await
  }

  async fn export_batched(
    &self,
    sql: &str,
    file: &str,
    format: &str,
    options: &crate::utils::ExportOptions,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<()> {
    use crate::utils::{EXPORT_BATCH_ROWS, StreamExporter};

    let mut exporter = StreamExporter::create(file, format, options)?;
    let mut offset = 0usize;
    let page = EXPORT_BATCH_ROWS;
    loop {
      if let Some(t) = cancel {
        t.check()?;
      }
      let page_sql = page_sql(sql, Some(page), Some(offset));
      let batch = self.query(&page_sql, 0, 0).await?.batch;
      let n = batch.num_rows();
      if n == 0 {
        break;
      }
      exporter.write_batch(&batch)?;
      if n < page {
        break;
      }
      offset = offset.saturating_add(page);
    }
    exporter.finish()?;
    Ok(())
  }

  fn start_quote(&self) -> &'static str {
    "["
  }

  fn end_quote(&self) -> &'static str {
    "]"
  }

  fn quote_table_ref(&self, table: &str) -> String {
    table
      .split('.')
      .filter(|p| !p.is_empty())
      .map(quote_ident)
      .collect::<Vec<_>>()
      .join(".")
  }

  fn _table_query_sql(
    &self,
    table: &str,
    where_: &str,
    order_by: &str,
    select_extras: &str,
  ) -> String {
    let table = self.quote_table_ref(table);
    let extras = select_extras.trim();
    let mut sql = if extras.is_empty() {
      format!("SELECT * FROM {table}")
    } else {
      format!("SELECT *{extras} FROM {table}")
    };
    if !where_.trim().is_empty() {
      sql = format!("{sql} WHERE {where_}");
    }
    if !order_by.trim().is_empty() {
      sql = format!("{sql} ORDER BY {order_by}");
    }
    sql
  }

  async fn query_table(
    &self,
    table: &str,
    limit: usize,
    offset: usize,
    where_: &str,
    order_by: &str,
    select_extras: &str,
  ) -> anyhow::Result<RawArrowData> {
    let sql = self._table_query_sql(table, where_, order_by, select_extras);
    let order = if order_by.trim().is_empty() {
      "(SELECT NULL)".to_string()
    } else {
      order_by.to_string()
    };
    let mut page = self._table_query_sql(table, where_, &order, select_extras);
    if limit != 0 || offset != 0 {
      page = format!("{page} OFFSET {offset} ROWS");
      if limit != 0 {
        page = format!("{page} FETCH NEXT {limit} ROWS ONLY");
      }
    }
    let mut res = self.query(&page, 0, 0).await?;
    res.total = self.table_row_count(table, where_).await.unwrap_or_default();
    res.sql = Some(sql);
    Ok(res)
  }
}

fn cell_text(cell: Option<&PreviewCell>) -> String {
  match cell {
    Some(PreviewCell::Text(s)) => s.clone(),
    Some(PreviewCell::Int(n)) => n.to_string(),
    Some(PreviewCell::Float(n)) => n.to_string(),
    Some(PreviewCell::Bool(v)) => v.to_string(),
    _ => String::new(),
  }
}

fn cell_usize(cell: &PreviewCell) -> usize {
  match cell {
    PreviewCell::Int(n) => (*n).max(0) as usize,
    PreviewCell::Float(n) => n.max(0.0) as usize,
    PreviewCell::Text(s) => s.parse().unwrap_or(0),
    _ => 0,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn quotes_brackets() {
    assert_eq!(quote_ident("orders"), "[orders]");
    assert_eq!(quote_ident("a]b"), "[a]]b]");
  }

  #[test]
  fn pages_with_offset_fetch() {
    let sql = page_sql("SELECT id FROM items", Some(10), Some(20));
    assert!(sql.contains("OFFSET 20 ROWS"));
    assert!(sql.contains("FETCH NEXT 10 ROWS ONLY"));
    assert!(sql.contains("ORDER BY (SELECT NULL)"));
  }

  #[test]
  fn count_wraps_with_alias() {
    assert_eq!(
      count_wrap("SELECT id FROM items;"),
      "SELECT COUNT(*) FROM (SELECT id FROM items) AS duckling_count"
    );
  }
}
