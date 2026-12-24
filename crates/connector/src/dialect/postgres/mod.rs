mod decode;
pub mod opt;
#[allow(dead_code)]
mod type_arrow;
#[allow(dead_code)]
mod type_json;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures_util::FutureExt;
use tokio_postgres::{Client, NoTls};

use crate::dialect::Connection;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{FunctionMeta, Metadata, RawArrowData, Table, TreeNode};
use anyhow::{Context, anyhow};

/// TLS mode for Postgres connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SslMode {
  /// No TLS (previous default).
  #[default]
  Disable,
  /// Require TLS (native-tls; system certs).
  Require,
}

impl SslMode {
  pub fn parse(s: &str) -> Self {
    match s.trim().to_ascii_lowercase().as_str() {
      "require" | "required" | "enable" | "enabled" | "true" | "1" => Self::Require,
      _ => Self::Disable,
    }
  }

  pub fn as_str(self) -> &'static str {
    match self {
      Self::Disable => "disable",
      Self::Require => "require",
    }
  }
}

struct PostgresLive {
  _tunnel: Option<SshTunnel>,
  tunnel_port: Option<u16>,
  clients: HashMap<String, Arc<Client>>,
}

/// Postgres dialect connection. Tunnel + clients are cached per database name
/// and shared across clones for SessionManager reuse.
pub struct PostgresConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  pub ssh: Option<DbSshConfig>,
  pub ssl_mode: SslMode,
  pub dialect_name: &'static str,
  live: Arc<Mutex<Option<PostgresLive>>>,
}

impl Default for PostgresConnection {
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

impl PostgresConnection {
  pub fn new(
    host: String,
    port: String,
    username: String,
    password: String,
    database: Option<String>,
    ssh: Option<DbSshConfig>,
  ) -> Self {
    Self::with_ssl(
      host,
      port,
      username,
      password,
      database,
      ssh,
      SslMode::Disable,
    )
  }

  pub fn with_ssl(
    host: String,
    port: String,
    username: String,
    password: String,
    database: Option<String>,
    ssh: Option<DbSshConfig>,
    ssl_mode: SslMode,
  ) -> Self {
    Self {
      host,
      port,
      username,
      password,
      database,
      ssh,
      ssl_mode,
      dialect_name: "postgres",
      live: Arc::new(Mutex::new(None)),
    }
  }

  pub fn with_dialect(
    host: String,
    port: String,
    username: String,
    password: String,
    database: Option<String>,
    ssh: Option<DbSshConfig>,
    ssl_mode: SslMode,
    dialect_name: &'static str,
  ) -> Self {
    Self {
      host,
      port,
      username,
      password,
      database,
      ssh,
      ssl_mode,
      dialect_name,
      live: Arc::new(Mutex::new(None)),
    }
  }
}

impl Clone for PostgresConnection {
  fn clone(&self) -> Self {
    Self {
      host: self.host.clone(),
      port: self.port.clone(),
      username: self.username.clone(),
      password: self.password.clone(),
      database: self.database.clone(),
      ssh: self.ssh.clone(),
      ssl_mode: self.ssl_mode,
      dialect_name: self.dialect_name,
      live: Arc::clone(&self.live),
    }
  }
}

impl std::fmt::Debug for PostgresConnection {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("PostgresConnection")
      .field("host", &self.host)
      .field("port", &self.port)
      .field("username", &self.username)
      .field("database", &self.database)
      .field("ssl_mode", &self.ssl_mode)
      .finish_non_exhaustive()
  }
}

#[async_trait]
impl Connection for PostgresConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let tables = self.get_all_tables().await?;
    Ok(TreeNode {
      name: self.host.clone(),
      path: self.host.clone(),
      node_type: "root".to_string(),
      schema: None,
      children: Some(build_postgres_tree(tables)),
      size: None,
      comment: None,
    })
  }

  async fn list_databases(&self) -> anyhow::Result<Vec<String>> {
    self.databases().await
  }

  async fn query(&self, sql: &str, limit: usize, offset: usize) -> anyhow::Result<RawArrowData> {
    self._query(sql, limit, offset).await
  }

  fn dialect(&self) -> &'static str {
    self.dialect_name
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    self.query_count_cancellable(sql, None).await
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    // Database node path is the database name. Schema node path is `database.schema`.
    let (db, schema_filter) = schema_list_target(schema, &self.database());
    let sql = match schema_filter {
      Some(name) => format!(
        "
        select * from information_schema.tables
        where {USER_SCHEMA_PREDICATE}
          and table_schema='{}'
        order by table_type, table_name
        ",
        sql_literal(&name)
      ),
      None => show_schema_sql(),
    };
    self.query_on(&db, &sql).await
  }

  async fn show_column(&self, schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    let rel = parse_table_ref(schema, table);
    let sql = show_column_sql(rel.schema.as_deref(), &rel.table);
    log::info!("show columns: {}", &sql);
    let db = rel.database.unwrap_or_else(|| self.database());
    self.query_on(&db, &sql).await
  }

  fn quote_table_ref(&self, table: &str) -> String {
    // A connection is already bound to one database. Postgres rejects
    // catalog.schema.table, so drop the catalog and query schema.table.
    relation_name_for_query(table)
      .split('.')
      .filter(|part| !part.is_empty())
      .map(|part| self.quote(part))
      .collect::<Vec<_>>()
      .join(".")
  }

  async fn table_row_count(&self, table: &str, r#where: &str) -> anyhow::Result<usize> {
    self._table_row_count(table, r#where).await
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let client = self.get_client(&self.database()).await?;
    let sql = all_columns_sql();
    let mut groups: HashMap<(String, String), Vec<(String, String)>> = HashMap::new();
    for row in client.query(&sql, &[]).await? {
      let schema: String = row
        .try_get(0)
        .map_err(|e| anyhow!("postgres column schema: {e}"))?;
      let table: String = row
        .try_get(1)
        .map_err(|e| anyhow!("postgres column table: {e}"))?;
      let column: String = row
        .try_get(2)
        .map_err(|e| anyhow!("postgres column name: {e}"))?;
      let data_type: String = row
        .try_get(3)
        .map_err(|e| anyhow!("postgres column type: {e}"))?;
      groups
        .entry((schema, table))
        .or_default()
        .push((column, data_type));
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
    let client = self.get_client(&self.database()).await?;
    let sql = "
      select p.proname, pg_get_function_result(p.oid)
      from pg_proc p
      join pg_namespace n on n.oid = p.pronamespace
      where n.nspname in ('pg_catalog', 'public')
        and p.prokind in ('f', 'a', 'w')
      order by p.proname
    ";
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for row in client.query(sql, &[]).await? {
      let name: String = row
        .try_get(0)
        .map_err(|e| anyhow!("postgres function name: {e}"))?;
      let return_type: Option<String> = row
        .try_get(1)
        .map_err(|e| anyhow!("postgres function result: {e}"))?;
      if seen.insert(name.to_lowercase()) {
        out.push(FunctionMeta {
          name,
          kind: return_type,
        });
      }
    }
    Ok(out)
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
    "\""
  }

  fn end_quote(&self) -> &'static str {
    "\""
  }
}

impl PostgresConnection {
  fn build_conn_string(&self, db: &str, tunnel_port: Option<u16>) -> String {
    let (host, port) = if let Some(local_port) = tunnel_port {
      ("127.0.0.1".to_string(), local_port.to_string())
    } else {
      (self.host.clone(), self.port.clone())
    };

    let mut config = format!(
      "host={} port={} user={} password={}",
      quote_conn_value(&host),
      quote_conn_value(&port),
      quote_conn_value(&self.username),
      quote_conn_value(&self.password)
    );
    if !db.is_empty() {
      config.push_str(&format!(" dbname={}", quote_conn_value(db)));
    }
    config
  }

  async fn ensure_tunnel(&self) -> anyhow::Result<Option<u16>> {
    {
      let guard = self
        .live
        .lock()
        .map_err(|_| anyhow!("postgres live lock poisoned"))?;
      if let Some(live) = guard.as_ref() {
        return Ok(live.tunnel_port);
      }
    }

    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let target_port = self.port.parse().context("invalid Postgres port")?;
      Some(SshTunnel::open(&ssh_config, &self.host, target_port)?)
    } else {
      None
    };
    let tunnel_port = tunnel.as_ref().map(|t| t.local_port());

    let mut guard = self
      .live
      .lock()
      .map_err(|_| anyhow!("postgres live lock poisoned"))?;
    if guard.is_none() {
      *guard = Some(PostgresLive {
        _tunnel: tunnel,
        tunnel_port,
        clients: HashMap::new(),
      });
    }
    Ok(guard.as_ref().and_then(|l| l.tunnel_port))
  }

  pub(crate) async fn get_client(&self, db: &str) -> anyhow::Result<Arc<Client>> {
    let tunnel_port = self.ensure_tunnel().await?;
    let db_key = if db.is_empty() {
      self.admin_database()
    } else {
      db.to_string()
    };

    {
      let guard = self
        .live
        .lock()
        .map_err(|_| anyhow!("postgres live lock poisoned"))?;
      if let Some(live) = guard.as_ref()
        && let Some(client) = live.clients.get(&db_key)
      {
        return Ok(Arc::clone(client));
      }
    }

    let config = self.build_conn_string(&db_key, tunnel_port);
    let client = Arc::new(connect_with_ssl(&config, self.ssl_mode).await?);

    let mut guard = self
      .live
      .lock()
      .map_err(|_| anyhow!("postgres live lock poisoned"))?;
    let live = guard
      .as_mut()
      .ok_or_else(|| anyhow!("postgres live missing after ensure_tunnel"))?;
    Ok(Arc::clone(
      live
        .clients
        .entry(db_key)
        .or_insert_with(|| Arc::clone(&client)),
    ))
  }

  pub async fn databases(&self) -> anyhow::Result<Vec<String>> {
    let client = self.get_client(&self.admin_database()).await?;
    let sql = if self.dialect_name == "cockroachdb" {
      "SELECT datname FROM pg_database WHERE datname <> 'system'"
    } else {
      "SELECT datname FROM pg_database WHERE datistemplate = false"
    };

    let mut names = vec![];
    for row in client.query(sql, &[]).await? {
      let name: String = row
        .try_get(0)
        .map_err(|e| anyhow!("postgres database name: {e}"))?;
      names.push(name);
    }
    Ok(names)
  }

  pub async fn get_tables(&self, db: &str) -> anyhow::Result<Vec<Table>> {
    let client = self.get_client(db).await?;

    let sql = list_tables_sql_for(self.dialect_name);
    let mut tables = vec![];
    for row in client.query(&sql, &[]).await? {
      tables.push(Table {
        db_name: row
          .try_get(0)
          .map_err(|e| anyhow!("postgres table catalog: {e}"))?,
        schema: Some(
          row
            .try_get(1)
            .map_err(|e| anyhow!("postgres table schema: {e}"))?,
        ),
        table_name: row
          .try_get(2)
          .map_err(|e| anyhow!("postgres table name: {e}"))?,
        table_type: row
          .try_get(3)
          .map_err(|e| anyhow!("postgres table type: {e}"))?,
        r#type: row
          .try_get(4)
          .map_err(|e| anyhow!("postgres relation kind: {e}"))?,
        size: None,
      });
    }
    Ok(tables)
  }

  pub async fn get_all_tables(&self) -> anyhow::Result<Vec<Table>> {
    let names = self.databases().await?;
    let mut tables = vec![];

    for db in names {
      tables.extend(self.get_tables(&db).await?);
    }
    Ok(tables)
  }

  async fn _query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    self.query_cancellable(sql, None).await
  }

  /// Run COUNT with optional cooperative cancellation.
  pub async fn query_count_cancellable(
    &self,
    sql: &str,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<usize> {
    let client = self.get_client(&self.database()).await?;
    self.apply_session_schema(&client).await?;
    let row = crate::cancel::with_cancel(cancel, async {
      client
        .query_one(sql, &[])
        .await
        .map_err(|e| anyhow::anyhow!(e))
    })
    .await?;
    read_count(&row)
  }

  /// Run a query with optional cooperative cancellation (select races cancel token).
  pub async fn query_cancellable(
    &self,
    sql: &str,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<RawArrowData> {
    if let Some(t) = cancel {
      t.check()?;
    }
    let client = self.get_client(&self.database()).await?;
    self.apply_session_schema(&client).await?;
    if let Some(t) = cancel {
      t.check()?;
    }

    let stmt = crate::cancel::with_cancel(cancel, async {
      client.prepare(sql).await.map_err(|e| anyhow::anyhow!(e))
    })
    .await?;

    let rows = crate::cancel::with_cancel(cancel, async {
      client
        .query(&stmt, &[])
        .await
        .map_err(|e| anyhow::anyhow!(e))
    })
    .await?;

    if let Some(t) = cancel {
      t.check()?;
    }
    let grid = decode::rows_to_grid(stmt.columns(), &rows, sql);
    crate::preview::grid_to_raw_arrow_data(grid)
  }

  async fn apply_session_schema(&self, client: &Client) -> anyhow::Result<()> {
    let Some(session) = crate::session_ns::current_editor_session() else {
      return Ok(());
    };
    let Some(schema) = session.schema.as_deref() else {
      return Ok(());
    };
    let Some(sql) = crate::session_ns::session_schema_sql(self.dialect_name, schema) else {
      return Ok(());
    };
    client
      .batch_execute(&sql)
      .await
      .map_err(|e| anyhow!("set search_path: {e}"))?;
    Ok(())
  }

  fn database(&self) -> String {
    self
      .database
      .clone()
      .filter(|d| !d.is_empty())
      .unwrap_or_else(|| self.admin_database())
  }

  fn admin_database(&self) -> String {
    if self.dialect_name == "cockroachdb" {
      "defaultdb".to_string()
    } else {
      "postgres".to_string()
    }
  }

  async fn query_on(&self, db: &str, sql: &str) -> anyhow::Result<RawArrowData> {
    let mut conn = self.clone();
    conn.database = Some(db.to_string());
    conn.query(sql, 0, 0).await
  }

  async fn _table_row_count(&self, table: &str, cond: &str) -> anyhow::Result<usize> {
    let client = self.get_client(&self.database()).await?;
    let sql = self._table_count_sql(table, cond);
    let row = client.query_one(&sql, &[]).await?;
    read_count(&row)
  }
}

/// `count(*)` is `bigint` (`i64`).
fn read_count(row: &tokio_postgres::Row) -> anyhow::Result<usize> {
  let value = if let Ok(value) = row.try_get::<_, i64>(0) {
    value
  } else {
    i64::from(
      row
        .try_get::<_, i32>(0)
        .map_err(|e| anyhow!("postgres count column is not an integer: {e}"))?,
    )
  };
  usize::try_from(value).map_err(|e| anyhow!("postgres count is negative: {e}"))
}

fn quote_conn_value(value: &str) -> String {
  format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

async fn connect_with_ssl(s: &str, ssl_mode: SslMode) -> anyhow::Result<Client> {
  match ssl_mode {
    SslMode::Disable => {
      let (client, connection) = tokio_postgres::connect(s, NoTls).await?;
      let connection = connection.map(|e| e.unwrap());
      tokio::spawn(connection);
      Ok(client)
    }
    SslMode::Require => {
      let connector = native_tls::TlsConnector::builder()
        .build()
        .context("failed to build TLS connector")?;
      let tls = postgres_native_tls::MakeTlsConnector::new(connector);
      let (client, connection) = tokio_postgres::connect(s, tls).await?;
      let connection = connection.map(|e| e.unwrap());
      tokio::spawn(connection);
      Ok(client)
    }
  }
}

#[tokio::test]
async fn core_contract_when_configured() {
  use tokio::sync::OnceCell;

  use crate::dialect::contract::{
    ContractFixture, contract_table_name, parse_db_url, run_core_contract,
  };

  static SHARED: OnceCell<PostgresConnection> = OnceCell::const_new();

  let Ok(url) = std::env::var("DUCKLING_PG_URL") else {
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
        Ok::<_, anyhow::Error>(PostgresConnection::new(
          parsed.host,
          parsed.port,
          parsed.username,
          parsed.password,
          parsed.database,
          None,
        ))
      }
    })
    .await
    .expect("DUCKLING_PG_URL")
    .clone();

  let table = contract_table_name();
  let client = conn.get_client(&conn.database()).await.unwrap();
  client
    .execute(
      &format!("CREATE TABLE {table} (id integer primary key, name text, score double precision)"),
      &[],
    )
    .await
    .unwrap();
  client
    .execute(
      &format!("INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"),
      &[],
    )
    .await
    .unwrap();
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &table,
    },
  )
  .await;
  let _ = client
    .execute(&format!("DROP TABLE IF EXISTS {table}"), &[])
    .await;
}

const USER_SCHEMA_PREDICATE: &str = "\
table_schema <> 'information_schema' \
AND table_schema <> 'pg_catalog' \
AND table_schema NOT LIKE 'pg_toast%' \
AND table_schema NOT LIKE 'pg_temp%' \
AND table_schema <> 'crdb_internal'";

fn list_tables_sql_for(dialect: &str) -> String {
  let predicate = if dialect == "cockroachdb" {
    opt::user_schema_predicate()
  } else {
    USER_SCHEMA_PREDICATE
  };
  format!(
    "
      select
        table_catalog::text as db_name,
        table_schema::text as table_schema,
        table_name::text as table_name,
        table_type::text as table_type,
        CASE WHEN table_type='BASE TABLE' THEN 'table' ELSE 'view' END as type
      from information_schema.tables
      where {predicate}
      order by table_schema, table_type, table_name
    "
  )
}

fn all_columns_sql() -> String {
  format!(
    "
    select
      table_schema::text,
      table_name::text,
      column_name::text,
      data_type::text
    from information_schema.columns
    where {USER_SCHEMA_PREDICATE}
    order by table_schema, table_name, ordinal_position
    "
  )
}

fn show_schema_sql() -> String {
  format!(
    "
    select * from information_schema.tables
    where {USER_SCHEMA_PREDICATE}
    order by table_schema, table_type, table_name
    "
  )
}

/// `information_schema.columns` has no comment field. Join `pg_catalog` so
/// `COMMENT ON COLUMN` values show up as `column_comment`.
fn show_column_sql(schema: Option<&str>, table: &str) -> String {
  let mut sql = format!(
    "
    select
      cols.*,
      pg_catalog.col_description(cls.oid, attr.attnum) as column_comment
    from information_schema.columns as cols
    left join pg_catalog.pg_namespace as nsp
      on nsp.nspname = cols.table_schema
    left join pg_catalog.pg_class as cls
      on cls.relnamespace = nsp.oid
     and cls.relname = cols.table_name
    left join pg_catalog.pg_attribute as attr
      on attr.attrelid = cls.oid
     and attr.attname = cols.column_name
     and attr.attnum > 0
     and not attr.attisdropped
    where cols.table_name='{}'
    ",
    sql_literal(table)
  );
  if let Some(schema_name) = schema {
    sql.push_str(&format!(
      " and cols.table_schema='{}'",
      sql_literal(schema_name)
    ));
  }
  sql.push_str(" order by cols.ordinal_position");
  sql
}

fn sql_literal(value: &str) -> String {
  value.replace('\'', "''")
}

struct PgTableRef {
  database: Option<String>,
  schema: Option<String>,
  table: String,
}

fn parse_table_ref(explicit_schema: Option<&str>, qualified: &str) -> PgTableRef {
  let parts: Vec<&str> = qualified
    .split('.')
    .filter(|part| !part.is_empty())
    .collect();
  match parts.as_slice() {
    [db, schema, table, ..] => PgTableRef {
      database: Some((*db).to_string()),
      schema: Some((*schema).to_string()),
      table: (*table).to_string(),
    },
    [schema, table] => PgTableRef {
      database: None,
      schema: Some(explicit_schema.unwrap_or(schema).to_string()),
      table: (*table).to_string(),
    },
    [table] => PgTableRef {
      database: None,
      schema: explicit_schema.map(str::to_string),
      table: (*table).to_string(),
    },
    _ => PgTableRef {
      database: None,
      schema: explicit_schema.map(str::to_string),
      table: qualified.to_string(),
    },
  }
}

/// Drop the catalog from `database.schema.table`. A Postgres session cannot
/// qualify a relation with another database name.
fn relation_name_for_query(qualified: &str) -> String {
  let parts: Vec<&str> = qualified
    .split('.')
    .filter(|part| !part.is_empty())
    .collect();
  if parts.len() >= 3 {
    parts[1..].join(".")
  } else {
    parts.join(".")
  }
}

/// `database` lists every user schema. `database.schema` lists that schema.
fn schema_list_target(arg: &str, fallback_db: &str) -> (String, Option<String>) {
  let arg = arg.trim();
  if arg.is_empty() {
    return (fallback_db.to_string(), None);
  }
  match arg.split_once('.') {
    Some((db, schema)) if !db.is_empty() && !schema.is_empty() => {
      (db.to_string(), Some(schema.to_string()))
    }
    _ => (arg.to_string(), None),
  }
}

fn build_postgres_tree(tables: Vec<Table>) -> Vec<TreeNode> {
  let mut databases: BTreeMap<String, BTreeMap<String, Vec<Table>>> = BTreeMap::new();
  for table in tables {
    let schema = table.schema.clone().unwrap_or_else(|| "public".to_string());
    databases
      .entry(table.db_name.clone())
      .or_default()
      .entry(schema)
      .or_default()
      .push(table);
  }

  databases
    .into_iter()
    .map(|(db, schemas)| {
      let schema_nodes = schemas
        .into_iter()
        .map(|(schema, tables)| {
          let mut table_nodes = Vec::new();
          let mut view_nodes = Vec::new();
          for table in tables {
            let node_type = table.r#type.clone();
            let node = TreeNode {
              name: table.table_name.clone(),
              path: format!("{db}.{schema}.{}", table.table_name),
              node_type: node_type.clone(),
              schema: Some(schema.clone()),
              children: None,
              size: table.size,
              comment: None,
            };
            if node_type == "view" {
              view_nodes.push(node);
            } else {
              table_nodes.push(node);
            }
          }
          let key = format!("{db}.{schema}");
          TreeNode {
            name: schema.clone(),
            path: key.clone(),
            node_type: "schema".into(),
            schema: Some(schema),
            children: Some(vec![
              TreeNode::new_tables(&key, Some(table_nodes)),
              TreeNode::new_views(&key, Some(view_nodes)),
            ]),
            size: None,
            comment: None,
          }
        })
        .collect();
      TreeNode {
        name: db.clone(),
        path: db.clone(),
        node_type: "database".into(),
        schema: None,
        children: Some(schema_nodes),
        size: None,
        comment: None,
      }
    })
    .collect()
}

#[test]
fn all_columns_skips_system_schemas() {
  let sql = all_columns_sql();
  assert!(sql.contains("table_schema::text"));
  assert!(sql.contains("column_name::text"));
  assert!(sql.contains("data_type::text"));
  assert!(sql.contains("table_schema <> 'information_schema'"));
  assert!(sql.contains("table_schema <> 'pg_catalog'"));
  assert!(sql.contains("order by table_schema, table_name, ordinal_position"));
}

#[test]
fn show_column_includes_comment() {
  let sql = show_column_sql(Some("sales"), "orders");
  assert!(sql.contains("information_schema.columns as cols"));
  assert!(sql.contains("col_description(cls.oid, attr.attnum) as column_comment"));
  assert!(sql.contains("cols.table_name='orders'"));
  assert!(sql.contains("cols.table_schema='sales'"));
  assert!(sql.contains("not attr.attisdropped"));
  assert!(sql.contains("order by cols.ordinal_position"));

  let unqualified = show_column_sql(None, "orders");
  assert!(unqualified.contains("cols.table_name='orders'"));
  assert!(!unqualified.contains("cols.table_schema="));

  let quoted = show_column_sql(Some("sa'les"), "or'ders");
  assert!(quoted.contains("cols.table_name='or''ders'"));
  assert!(quoted.contains("cols.table_schema='sa''les'"));
}

#[test]
fn lists_user_schemas_instead_of_public_only() {
  let sql = list_tables_sql_for("postgres");
  assert!(!sql.contains("table_schema='public'"));
  assert!(sql.contains("table_catalog::text"));
  assert!(sql.contains("table_schema <> 'information_schema'"));
  assert!(sql.contains("table_schema <> 'pg_catalog'"));
  assert!(show_schema_sql().contains("table_schema NOT LIKE 'pg_temp%'"));
}

#[test]
fn query_relation_drops_catalog() {
  assert_eq!(relation_name_for_query("app.sales.orders"), "sales.orders");
  assert_eq!(relation_name_for_query("public.orders"), "public.orders");
  assert_eq!(relation_name_for_query("orders"), "orders");
}

#[test]
fn parse_qualified_table_keeps_schema() {
  let rel = parse_table_ref(None, "appdb.sales.orders");
  assert_eq!(rel.database.as_deref(), Some("appdb"));
  assert_eq!(rel.schema.as_deref(), Some("sales"));
  assert_eq!(rel.table, "orders");

  let rel = parse_table_ref(Some("public"), "orders");
  assert_eq!(rel.schema.as_deref(), Some("public"));
  assert_eq!(rel.table, "orders");
}

#[test]
fn postgres_tree_nests_database_schema_table() {
  let tree = build_postgres_tree(vec![
    Table {
      db_name: "app".into(),
      schema: Some("sales".into()),
      table_name: "orders".into(),
      table_type: "BASE TABLE".into(),
      r#type: "table".into(),
      size: None,
    },
    Table {
      db_name: "app".into(),
      schema: Some("sales".into()),
      table_name: "order_totals".into(),
      table_type: "VIEW".into(),
      r#type: "view".into(),
      size: None,
    },
    Table {
      db_name: "app".into(),
      schema: Some("public".into()),
      table_name: "users".into(),
      table_type: "BASE TABLE".into(),
      r#type: "table".into(),
      size: None,
    },
  ]);
  assert_eq!(tree.len(), 1);
  assert_eq!(tree[0].name, "app");
  assert_eq!(tree[0].node_type, "database");
  let schemas = tree[0].children.as_ref().unwrap();
  assert_eq!(schemas.len(), 2);
  assert_eq!(schemas[0].name, "public");
  assert_eq!(schemas[0].path, "app.public");
  assert_eq!(schemas[0].node_type, "schema");
  assert_eq!(schemas[1].name, "sales");
  let sales_tables = &schemas[1].children.as_ref().unwrap()[0];
  assert_eq!(sales_tables.path, "app.sales-tables");
  assert_eq!(
    sales_tables.children.as_ref().unwrap()[0].path,
    "app.sales.orders"
  );
}

#[test]
fn schema_list_target_splits_database_and_schema() {
  assert_eq!(schema_list_target("app", "postgres"), ("app".into(), None));
  assert_eq!(
    schema_list_target("app.sales", "postgres"),
    ("app".into(), Some("sales".into()))
  );
  assert_eq!(
    schema_list_target("", "postgres"),
    ("postgres".into(), None)
  );
}

#[test]
fn conn_string_quotes_empty_password_so_dbname_is_kept() {
  let conn = PostgresConnection::with_dialect(
    "127.0.0.1".into(),
    "26257".into(),
    "root".into(),
    String::new(),
    Some("defaultdb".into()),
    None,
    SslMode::Disable,
    "cockroachdb",
  );
  let s = conn.build_conn_string("sess_a", None);
  assert!(s.contains("password=''"), "{s}");
  assert!(s.contains("dbname='sess_a'"), "{s}");
}

#[test]
fn ssl_mode_parse() {
  assert_eq!(SslMode::parse("disable"), SslMode::Disable);
  assert_eq!(SslMode::parse("require"), SslMode::Require);
  assert_eq!(SslMode::parse("required"), SslMode::Require);
  assert_eq!(SslMode::parse(""), SslMode::Disable);
  assert_eq!(SslMode::Disable.as_str(), "disable");
  assert_eq!(SslMode::Require.as_str(), "require");
}

#[tokio::test]
async fn query_cancellable_respects_precheck() {
  use crate::cancel::CancelToken;
  let conn = PostgresConnection::new(
    "127.0.0.1".into(),
    "1".into(),
    "u".into(),
    "p".into(),
    None,
    None,
  );
  let token = CancelToken::new();
  token.cancel();
  let err = match conn.query_cancellable("select 1", Some(&token)).await {
    Ok(_) => panic!("expected cancelled error"),
    Err(e) => e,
  };
  assert!(
    err.to_string().contains("cancel"),
    "expected cancelled, got {err}"
  );
}
