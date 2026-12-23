mod decode;
pub mod opt;
#[allow(dead_code)]
mod type_arrow;

use crate::dialect::Connection;
use crate::dialect::mysql::decode::columns_to_grid;
use crate::preview::grid_to_raw_arrow_data;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{FunctionMeta, Metadata, RawArrowData, Table, build_tree};
use crate::utils::{Title, TreeNode};
use anyhow::{Context, anyhow};
use async_trait::async_trait;
use mysql::prelude::*;
use mysql::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub type MySqlSshConfig = DbSshConfig;

pub fn default_mysql_port(dialect: &str) -> u16 {
  match dialect {
    "tidb" => 4000,
    _ => 3306,
  }
}

pub fn mysql_family(dialect: &str) -> bool {
  matches!(dialect, "mysql" | "mariadb" | "tidb")
}

struct MySqlLive {
  _tunnel: Option<SshTunnel>,
  pool: Pool,
}

/// MySQL dialect connection. Pool + SSH tunnel are cached on first use and
/// shared across clones so SessionManager can reuse one live session.
pub struct MySqlConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  pub dialect_name: &'static str,
  live: Arc<Mutex<Option<MySqlLive>>>,
}

impl Default for MySqlConnection {
  fn default() -> Self {
    Self::new(
      String::new(),
      String::new(),
      String::new(),
      String::new(),
      None,
      None,
    )
  }
}

impl MySqlConnection {
  pub fn new(
    host: String,
    port: String,
    username: String,
    password: String,
    database: Option<String>,
    ssh: Option<DbSshConfig>,
  ) -> Self {
    Self::with_dialect(
      host,
      port,
      username,
      password,
      database,
      ssh,
      "mysql",
    )
  }

  pub fn with_dialect(
    host: String,
    port: String,
    username: String,
    password: String,
    database: Option<String>,
    ssh: Option<DbSshConfig>,
    dialect_name: &'static str,
  ) -> Self {
    Self {
      host,
      port,
      username,
      password,
      database,
      ssh,
      dialect_name,
      live: Arc::new(Mutex::new(None)),
    }
  }
}

impl std::fmt::Debug for MySqlConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("MySqlConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .field("username", &self.username)
      .field("database", &self.database)
      .finish_non_exhaustive()
  }
}

impl Clone for MySqlConnection {
  fn clone(&self) -> Self {
    Self {
      host: self.host.clone(),
      port: self.port.clone(),
      username: self.username.clone(),
      password: self.password.clone(),
      database: self.database.clone(),
      ssh: self.ssh.clone(),
      dialect_name: self.dialect_name,
      live: Arc::clone(&self.live),
    }
  }
}

impl std::fmt::Debug for MySqlLive {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("MySqlLive").finish_non_exhaustive()
  }
}

#[async_trait]
impl Connection for MySqlConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let this = self.clone_config();
    let tables = crate::dialect::run_blocking(move || this.get_tables()).await?;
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
    let this = self.clone_config();
    crate::dialect::run_blocking(move || this.databases()).await
  }

  async fn query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    let this = self.clone_config();
    let sql = sql.to_string();
    crate::dialect::run_blocking(move || this._query(&sql)).await
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let this = self.clone_config();
    let sql = sql.to_string();
    crate::dialect::run_blocking(move || {
      let mut conn = this.get_conn()?;
      if let Some(total) = conn.query_first::<i64, _>(sql)? {
        Ok(total as usize)
      } else {
        Err(anyhow::anyhow!("null"))
      }
    })
    .await
  }

  async fn query_all(&self, sql: &str) -> anyhow::Result<RawArrowData> {
    self.query(sql, 0, 0).await
  }

  fn dialect(&self) -> &'static str {
    self.dialect_name
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    let sql = format!(
      "select * from information_schema.tables where TABLE_SCHEMA='{schema}' order by TABLE_TYPE, TABLE_NAME"
    );
    self.query(&sql, 0, 0).await
  }

  async fn show_column(&self, schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    let (db, tbl) = if schema.is_none() && table.contains('.') {
      let parts: Vec<&str> = table.splitn(2, '.').collect();
      (parts[0], parts[1])
    } else {
      ("", table)
    };
    let sql = format!(
      "select * from information_schema.columns where table_schema='{db}' and table_name='{tbl}'"
    );
    log::info!("show columns: {}", &sql);
    self.query(&sql, 0, 0).await
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let this = self.clone_config();
    crate::dialect::run_blocking(move || this._all_columns()).await
  }

  async fn functions(&self) -> anyhow::Result<Vec<FunctionMeta>> {
    let this = self.clone_config();
    crate::dialect::run_blocking(move || this._functions()).await
  }

  async fn table_row_count(&self, table: &str, r#where: &str) -> anyhow::Result<usize> {
    let this = self.clone_config();
    let table = table.to_string();
    let where_ = r#where.to_string();
    crate::dialect::run_blocking(move || this._table_row_count(&table, &where_)).await
  }

  async fn export(
    &self,
    sql: &str,
    file: &str,
    format: &str,
    options: &crate::utils::ExportOptions,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<()> {
    // Batched LIMIT/OFFSET export to bound peak memory for large result sets.
    self
      .export_batched(sql, file, format, options, cancel)
      .await
  }

  fn start_quote(&self) -> &'static str {
    "`"
  }

  fn end_quote(&self) -> &'static str {
    "`"
  }

  fn validator(&self, id: &str) -> bool {
    // MySQL 规则: 字母, 数字, _, $; 不以数字开头
    if id.is_empty() {
      return false;
    }
    let mut chars = id.chars();
    let first = chars.next().unwrap(); // is_empty check ensures this is safe
    if first.is_ascii_digit() {
      return false;
    }
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
      return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
  }
}

impl MySqlConnection {
  fn clone_config(&self) -> Self {
    self.clone()
  }

  fn get_opts(&self, tunnel: Option<&SshTunnel>) -> anyhow::Result<Opts> {
    let mut builder = OptsBuilder::new()
      .user(Some(self.username.clone()))
      .pass(Some(self.password.clone()))
      .db_name(self.database.clone())
      .prefer_socket(false);

    if let Some(tunnel) = tunnel {
      builder = builder
        .ip_or_hostname(Some("127.0.0.1"))
        .tcp_port(tunnel.local_port());
    } else {
      builder = builder
        .ip_or_hostname(Some(self.host.clone()))
        .tcp_port(self.port.parse().unwrap_or(default_mysql_port(self.dialect_name)));
    }

    Ok(builder.into())
  }

  fn ensure_live(&self) -> anyhow::Result<()> {
    let mut guard = self
      .live
      .lock()
      .map_err(|_| anyhow!("mysql live lock poisoned"))?;
    if guard.is_some() {
      return Ok(());
    }

    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let target_port = self.port.parse().context("invalid MySQL port")?;
      Some(SshTunnel::open(&ssh_config, &self.host, target_port)?)
    } else {
      None
    };

    let opts = self.get_opts(tunnel.as_ref())?;
    let pool = Pool::new(opts)?;
    if let Ok(mut conn) = pool.get_conn() {
      for sql in opt::session_init_sql(self.dialect_name) {
        let _ = conn.query_drop(*sql);
      }
    }
    *guard = Some(MySqlLive {
      _tunnel: tunnel,
      pool,
    });
    Ok(())
  }

  pub(crate) fn get_conn(&self) -> anyhow::Result<PooledConn> {
    self.ensure_live()?;
    let guard = self
      .live
      .lock()
      .map_err(|_| anyhow!("mysql live lock poisoned"))?;
    let live = guard
      .as_ref()
      .ok_or_else(|| anyhow!("mysql live pool missing"))?;
    Ok(live.pool.get_conn()?)
  }

  pub fn get_tables(&self) -> anyhow::Result<Vec<Table>> {
    let mut conn = self.get_conn()?;

    let sql = if self.dialect_name == "mysql" {
      r"
    select
      TABLE_SCHEMA as table_schema,
      TABLE_NAME as table_name,
      TABLE_TYPE as table_type,
      if(TABLE_TYPE='BASE TABLE' OR TABLE_TYPE='SEQUENCE', 'table', 'view') as type,
      CAST(round(((data_length + IFNULL(index_length, 0)) / 1024 / 1024)) AS UNSIGNED)  AS size
    from information_schema.tables
    where TABLE_SCHEMA not in ('information_schema', 'performance_schema', 'mysql', 'sys', 'metrics_schema', 'INFORMATION_SCHEMA', 'PERFORMANCE_SCHEMA', 'METRICS_SCHEMA')
    "
      .to_string()
    } else {
      opt::tables_sql(self.dialect_name)
    };
    let tables = conn.query_map(
      sql,
      |(table_schema, table_name, table_type, r#type, size)| Table {
        db_name: table_schema,
        table_name,
        table_type,
        r#type,
        size: Some(size),
        schema: None,
      },
    )?;
    Ok(tables)
  }

  pub fn databases(&self) -> anyhow::Result<Vec<String>> {
    let mut conn = self.get_conn()?;
    let sql = "SHOW DATABASES";
    let names: Vec<String> = conn.query(sql)?;
    let hidden = [
      "information_schema",
      "performance_schema",
      "mysql",
      "sys",
      "metrics_schema",
    ];
    Ok(
      names
        .into_iter()
        .filter(|name| {
          if self.dialect_name == "mysql" {
            true
          } else {
            !opt::is_hidden_schema(self.dialect_name, name)
              && !hidden.iter().any(|h| name.eq_ignore_ascii_case(h))
          }
        })
        .collect(),
    )
  }

  fn _all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let mut conn = self.get_conn()?;
    let sql = if self.dialect_name == "mysql" {
      "
    SELECT
        table_schema,
        table_name,
        column_name,
        column_type
    FROM information_schema.columns
    ORDER BY table_schema, table_name, ordinal_position;
    "
      .to_string()
    } else {
      opt::columns_sql(self.dialect_name)
    };

    let rows: Vec<(String, String, String, String)> = conn.query(sql)?;

    // 使用 HashMap 按数据库和表名分组列信息
    let mut groups: HashMap<(String, String), Vec<(String, String)>> = HashMap::new();
    for (db, table, col, dtype) in rows {
      groups
        .entry((db, table))
        .or_insert_with(Vec::new)
        .push((col, dtype));
    }
    // 转换为最终结构
    let metadata_list: Vec<Metadata> = groups
      .into_iter()
      .map(|((database, table), columns)| Metadata {
        database,
        schema: None,
        table,
        columns,
      })
      .collect();

    Ok(metadata_list)
  }

  /// MySQL catalogs only expose stored routines (built-in functions are not
  /// enumerable) — the frontend unions curated built-ins on top of these.
  fn _functions(&self) -> anyhow::Result<Vec<FunctionMeta>> {
    let mut conn = self.get_conn()?;
    let sql = "
    SELECT ROUTINE_NAME, ROUTINE_TYPE
    FROM information_schema.ROUTINES
    WHERE ROUTINE_SCHEMA = DATABASE()
    ORDER BY ROUTINE_NAME
    ";
    let rows: Vec<(String, String)> = conn.query(sql)?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (name, kind) in rows {
      if seen.insert(name.to_lowercase()) {
        out.push(FunctionMeta {
          name,
          kind: Some(kind),
        });
      }
    }
    Ok(out)
  }

  fn _query(&self, sql: &str) -> anyhow::Result<RawArrowData> {
    let mut conn = self.get_conn()?;

    let mut result = conn.query_iter(sql)?;
    let metas: Vec<decode::ColumnMeta> = result
      .columns()
      .as_ref()
      .iter()
      .map(decode::ColumnMeta::from_column)
      .collect();
    let k = metas.len();

    let mut tables: Vec<Vec<Value>> = (0..k).map(|_| vec![]).collect();
    while let Some(result_set) = result.iter() {
      for row in result_set.flatten() {
        for (i, _col) in row.columns_ref().iter().enumerate() {
          let val = row.get::<Value, _>(i).unwrap_or(Value::NULL);
          tables[i].push(val);
        }
      }
    }

    let grid = columns_to_grid(&metas, tables, sql);
    grid_to_raw_arrow_data(grid)
  }

  #[allow(dead_code)]
  fn get_titles(&self, columns: &[Column]) -> Vec<Title> {
    columns
      .iter()
      .map(|col| {
        let type_ = format!("{:?}", col.column_type());
        let type_ = type_.strip_prefix("MYSQL_TYPE_").unwrap_or(type_.as_str());
        Title {
          name: col.name_str().to_string(),
          r#type: type_.to_string(),
        }
      })
      .collect()
  }

  fn _table_row_count(&self, table: &str, cond: &str) -> anyhow::Result<usize> {
    let mut conn = self.get_conn()?;
    let mut sql = format!("select count(*) from {table}");
    if !cond.is_empty() {
      sql = format!("{sql} where {cond}");
    }
    conn
      .query_first::<usize, _>(&sql)?
      .ok_or_else(|| anyhow!("No value found"))
  }
}

#[tokio::test]
async fn core_contract_when_configured() {
  use tokio::sync::OnceCell;

  use crate::dialect::contract::{
    ContractFixture, contract_table_name, parse_db_url, run_core_contract,
  };

  static SHARED: OnceCell<MySqlConnection> = OnceCell::const_new();

  let Ok(url) = std::env::var("DUCKLING_MYSQL_URL") else {
    return;
  };
  if url.trim().is_empty() {
    return;
  }
  let conn = SHARED
    .get_or_try_init(|| {
      let url = url.clone();
      async move {
        let parsed = parse_db_url(&url)?;
        Ok::<_, anyhow::Error>(MySqlConnection::new(
          parsed.host,
          parsed.port,
          parsed.username,
          parsed.password,
          parsed.database.clone(),
          None,
        ))
      }
    })
    .await
    .expect("DUCKLING_MYSQL_URL")
    .clone();

  let table = contract_table_name();
  let database = conn.database.clone().unwrap_or_else(|| "mysql".to_string());
  let show_column = format!("{database}.{table}");
  {
    let mut session = conn.get_conn().unwrap();
    session
      .query_drop(format!(
        "CREATE TABLE {table} (id INT PRIMARY KEY, name VARCHAR(32), score DOUBLE)"
      ))
      .unwrap();
    session
      .query_drop(format!(
        "INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"
      ))
      .unwrap();
  }
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &show_column,
    },
  )
  .await;
  if let Ok(mut session) = conn.get_conn() {
    let _ = session.query_drop(format!("DROP TABLE IF EXISTS {table}"));
  }
}
