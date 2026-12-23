use std::fs::File;
use std::io::Write;
use std::sync::{Arc, Mutex};

use crate::dialect::Connection;
use crate::ssh_tunnel::{DbSshConfig, SshTunnel};
use crate::utils::{FunctionMeta, Metadata, RawArrowData, Table, TreeNode, build_tree};
use async_trait::async_trait;
use clickhouse::{Client, Row};
use serde::{Deserialize, Serialize};

use crate::utils::Title;

mod type_arrow;

use type_arrow::clickhouse_json_to_batch;

pub struct ClickhouseLive {
  _tunnel: Option<SshTunnel>,
  client: Client,
}

impl std::fmt::Debug for ClickhouseLive {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("ClickhouseLive").finish_non_exhaustive()
  }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ClickhouseConnection {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
  #[serde(skip)]
  pub ssh: Option<DbSshConfig>,
  #[serde(skip)]
  pub live: Option<Arc<Mutex<Option<ClickhouseLive>>>>,
}

impl Clone for ClickhouseConnection {
  fn clone(&self) -> Self {
    Self {
      host: self.host.clone(),
      port: self.port.clone(),
      username: self.username.clone(),
      password: self.password.clone(),
      database: self.database.clone(),
      ssh: self.ssh.clone(),
      live: self.live.clone(),
    }
  }
}

#[async_trait]
impl Connection for ClickhouseConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let tables = self.get_tables().await?;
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
    self.databases().await
  }

  async fn query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    self.fetch_all(sql).await
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let client = self.get_client()?;
    let total = client.query(sql).fetch_one::<u64>().await?;
    Ok(total as usize)
  }

  fn dialect(&self) -> &'static str {
    "clickhouse"
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    let sql = format!(
      "select * except(uuid) from system.tables where database='{schema}' order by engine, name"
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
    let sql = format!("select * from system.columns where database='{db}' and table='{tbl}'");
    log::info!("show columns: {}", &sql);
    self.query(&sql, 0, 0).await
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    Ok(self._all_columns().await?)
  }

  async fn functions(&self) -> anyhow::Result<Vec<FunctionMeta>> {
    // ClickHouse function names are case-sensitive — keep names verbatim.
    let client = self.get_client()?;
    let sql = "
      select name, if(is_aggregate, 'AGGREGATE', 'SCALAR')
      from system.functions
      order by name
    ";
    let rows = client.query(sql).fetch_all::<(String, String)>().await?;
    Ok(
      rows
        .into_iter()
        .map(|(name, kind)| FunctionMeta {
          name,
          kind: Some(kind),
        })
        .collect(),
    )
  }

  async fn table_row_count(&self, table: &str, r#where: &str) -> anyhow::Result<usize> {
    self._table_row_count(table, r#where).await
  }

  async fn export(
    &self,
    sql: &str,
    file: &str,
    format: &str,
    _options: &crate::utils::ExportOptions,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<()> {
    if let Some(t) = cancel {
      t.check()?;
    }
    // Stream bytes from ClickHouse without buffering the full result set.
    let ch_format = match format.to_ascii_lowercase().as_str() {
      "tsv" => "TSVWithNames",
      "json" => "JSONEachRow",
      "parquet" => "Parquet",
      _ => "CSVWithNames",
    };
    let client = self.get_client()?;
    let mut cursor = client.query(sql).fetch_bytes(ch_format)?;
    let mut file = File::create(file)?;
    while let Some(bytes) = cursor.next().await? {
      if let Some(t) = cancel {
        t.check()?;
      }
      file.write_all(&bytes)?;
    }
    Ok(())
  }
}

#[derive(Row, Serialize, Deserialize)]
struct TableRow {
  db_name: String,
  table_name: String,
  table_type: String,
  r#type: String,
  total_bytes: Option<u64>,
}

#[derive(Row, Serialize, Deserialize)]
struct MetaRow {
  database: String,
  table: String,
  columns: Vec<(String, String)>,
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct Statistics {
  bytes_read: u64,
  elapsed: f64,
}
#[derive(Debug, Clone, Deserialize)]
struct MetaItem {
  name: String,
  r#type: String, // 注意: "type" 是 Rust 关键字，可使用 #[serde(rename = "type")]
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct JSONColumnsWithMetadataResponse {
  meta: Vec<MetaItem>,
  rows: u32,
  statistics: Statistics,
  data: serde_json::Value,
  // 其他字段可以选择性定义
}

impl ClickhouseConnection {
  pub fn new(host: &str, port: &str, username: &str, password: &str) -> Self {
    Self {
      host: host.to_string(),
      port: port.to_string(),
      username: username.to_string(),
      password: password.to_string(),
      database: None,
      ssh: None,
      live: None,
    }
  }

  fn ensure_live(&self) -> anyhow::Result<()> {
    let live = self
      .live
      .as_ref()
      .ok_or_else(|| anyhow::anyhow!("clickhouse live not initialized"))?;
    let mut guard = live
      .lock()
      .map_err(|_| anyhow::anyhow!("clickhouse live lock poisoned"))?;
    if guard.is_some() {
      return Ok(());
    }

    let tunnel = if let Some(ssh_config) = self.ssh.as_ref().and_then(|s| s.to_tunnel_config()) {
      let target_port: u16 = self.port.parse().unwrap_or(8123);
      Some(SshTunnel::open(&ssh_config, &self.host, target_port)?)
    } else {
      None
    };

    let client = self.build_client(tunnel.as_ref())?;
    *guard = Some(ClickhouseLive {
      _tunnel: tunnel,
      client,
    });
    Ok(())
  }

  fn get_client(&self) -> anyhow::Result<Client> {
    self.ensure_live()?;
    let live = self
      .live
      .as_ref()
      .ok_or_else(|| anyhow::anyhow!("clickhouse live not initialized"))?;
    let guard = live
      .lock()
      .map_err(|_| anyhow::anyhow!("clickhouse live lock poisoned"))?;
    let live_ref = guard
      .as_ref()
      .ok_or_else(|| anyhow::anyhow!("clickhouse live missing"))?;
    Ok(live_ref.client.clone())
  }

  fn build_client(&self, tunnel: Option<&SshTunnel>) -> anyhow::Result<Client> {
    let url = if let Some(tunnel) = tunnel {
      format!("http://127.0.0.1:{}", tunnel.local_port())
    } else if self.host.starts_with("http://") || self.host.starts_with("https://") {
      self.host.clone()
    } else {
      format!("http://{}:{}", self.host, self.port)
    };
    let client = Client::default()
      .with_url(url)
      .with_user(&self.username)
      .with_password(&self.password)
      .with_database(self.database.clone().unwrap_or_default());
    Ok(client)
  }

  async fn get_tables(&self) -> anyhow::Result<Vec<Table>> {
    // TODO: comment field
    let sql = "
      select database as db_name, name as table_name, engine as table_type,
        if(engine='View', 'view', 'table') as type, total_bytes
      from system.tables order by database, table_type
      ";
    let client = self.get_client()?;
    let rows = client.query(sql).fetch_all::<TableRow>().await?;
    let mut tables = Vec::new();
    for row in rows {
      tables.push(Table {
        db_name: row.db_name,
        table_name: row.table_name,
        table_type: row.table_type,
        r#type: row.r#type,
        schema: None,
        size: row.total_bytes,
      });
    }
    Ok(tables)
  }

  async fn databases(&self) -> anyhow::Result<Vec<String>> {
    let client = self.get_client()?;
    let sql = "SELECT name FROM system.databases ORDER BY name";
    let names = client.query(sql).fetch_all::<String>().await?;
    Ok(names)
  }

  async fn _all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let client = self.get_client()?;
    let sql = "
    select database, table, groupArray((name, type)) as columns from system.columns
    group by database, table
    ";
    let rows = client.query(sql).fetch_all::<MetaRow>().await?;
    let mut metadata = Vec::new();
    for MetaRow {
      database,
      table,
      columns,
    } in rows.into_iter()
    {
      metadata.push(Metadata {
        schema: None,
        database,
        table,
        columns: columns.clone(),
      });
    }
    Ok(metadata)
  }
  async fn _table_row_count(&self, table: &str, r#where: &str) -> anyhow::Result<usize> {
    let conn = self.get_client()?;
    let sql = self._table_count_sql(table, r#where);
    let total = conn.query(&sql).fetch_one::<u64>().await?;
    Ok(total as usize)
  }

  async fn _fetch_all(&self, sql: &str) -> anyhow::Result<JSONColumnsWithMetadataResponse> {
    let client = self.get_client()?;
    // https://clickhouse.com/docs/interfaces/formats/JSONStrings
    let mut cursor = client.query(sql).fetch_bytes("JSONStrings")?;
    let bytes = cursor.collect().await?;
    let res: JSONColumnsWithMetadataResponse = serde_json::from_slice(&bytes)?;
    Ok(res)
  }
  async fn fetch_all(&self, sql: &str) -> anyhow::Result<RawArrowData> {
    let res = self._fetch_all(sql).await?;
    let titles = res
      .meta
      .clone()
      .into_iter()
      .map(|m| Title {
        name: m.name,
        r#type: m.r#type,
      })
      .collect::<Vec<_>>();

    let default: Vec<serde_json::Value> = Vec::default();
    let data = res.data.as_array().unwrap_or(&default);
    let columns = titles
      .iter()
      .map(|t| (t.name.clone(), t.r#type.clone()))
      .collect::<Vec<_>>();
    let batch = clickhouse_json_to_batch(&columns, data)?;
    Ok(RawArrowData {
      total: batch.num_rows(),
      batch,
      titles: Some(titles),
      sql: Some(sql.to_string()),
    })
  }
}

#[tokio::test]
async fn core_contract_when_configured() {
  use std::sync::{Arc, Mutex};

  use tokio::sync::OnceCell;

  use crate::dialect::contract::{
    ContractFixture, contract_table_name, parse_db_url, run_core_contract,
  };

  static SHARED: OnceCell<ClickhouseConnection> = OnceCell::const_new();

  let Ok(url) = std::env::var("DUCKLING_CH_URL") else {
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
        Ok::<_, anyhow::Error>(ClickhouseConnection {
          host: parsed.host,
          port: parsed.port,
          username: parsed.username,
          password: parsed.password,
          database: parsed.database,
          ssh: None,
          live: Some(Arc::new(Mutex::new(None))),
        })
      }
    })
    .await
    .expect("DUCKLING_CH_URL")
    .clone();

  let table = contract_table_name();
  let database = conn
    .database
    .clone()
    .unwrap_or_else(|| "default".to_string());
  let show_column = format!("{database}.{table}");
  let client = conn.get_client().unwrap();
  client
    .query(&format!(
      "CREATE TABLE {table} (id Int32, name String, score Float64) ENGINE = MergeTree ORDER BY id"
    ))
    .execute()
    .await
    .unwrap();
  client
    .query(&format!(
      "INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"
    ))
    .execute()
    .await
    .unwrap();
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &show_column,
    },
  )
  .await;
  let _ = client
    .query(&format!("DROP TABLE IF EXISTS {table}"))
    .execute()
    .await;
}
