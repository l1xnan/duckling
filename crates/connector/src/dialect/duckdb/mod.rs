use crate::dialect::Connection;
use crate::dialect::duckdb::duckdb_sync::DuckDbSyncConnection;
use crate::utils::{FunctionMeta, Metadata, RawArrowData, TreeNode};
use async_trait::async_trait;
use regex::Regex;
use std::sync::OnceLock;

pub mod duckdb_sync;

#[derive(Debug, Default, Clone)]
pub struct DuckDbConnection {
  pub path: String,
  pub cwd: Option<String>,
}

fn fn_call_re() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"^[a-zA-Z_][a-zA-Z0-9_]*\([^)]*\)$").unwrap())
}

/// Check if `table` is a DuckDB table function call like `read_parquet('path')`.
pub fn is_file_function(table: &str) -> bool {
  let t = table.trim().to_lowercase();
  (t.starts_with("read_parquet(")
    || t.starts_with("read_csv(")
    || t.starts_with("read_json(")
    || t.starts_with("read_xlsx("))
    && t.ends_with(')')
}

fn read_count_value(row: &duckdb::Row<'_>) -> duckdb::Result<usize> {
  if let Ok(value) = row.get::<_, i64>(0) {
    return Ok(value as usize);
  }
  if let Ok(value) = row.get::<_, i128>(0) {
    return Ok(value as usize);
  }
  row.get(0)
}

#[async_trait]
impl Connection for DuckDbConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let this = self.clone();
    crate::dialect::run_blocking(move || this.connect()?.get_db()).await
  }

  async fn list_databases(&self) -> anyhow::Result<Vec<String>> {
    let path = self.path.clone();
    let name = std::path::Path::new(&path)
      .file_stem()
      .map(|n| n.to_string_lossy().to_string())
      .unwrap_or_else(|| path.clone());
    Ok(vec![name])
  }

  async fn query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    let this = self.clone();
    let sql = sql.to_string();
    let session = crate::session_ns::current_editor_session();
    crate::dialect::run_blocking(move || {
      let conn = this.connect_for_session(session.as_ref())?;
      let (titles, batch) = conn.query(&sql)?;
      let total = batch.num_rows();
      Ok(RawArrowData {
        total,
        batch,
        titles: Some(titles),
        sql: Some(sql),
      })
    })
    .await
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let this = self.clone();
    let sql = sql.to_string();
    let session = crate::session_ns::current_editor_session();
    crate::dialect::run_blocking(move || {
      let total = this
        .connect_for_session(session.as_ref())?
        .inner
        .query_row(&sql, [], read_count_value)?;
      Ok(total)
    })
    .await
  }

  fn dialect(&self) -> &'static str {
    "duckdb"
  }

  async fn show_schema(&self, schema: &str) -> anyhow::Result<RawArrowData> {
    let this = self.clone();
    let schema = schema.to_string();
    crate::dialect::run_blocking(move || {
      let batch = this.connect()?.show_schema(&schema)?;
      Ok(RawArrowData::from_batch(batch))
    })
    .await
  }

  async fn show_column(&self, schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    // read_xxx() 函数表达式 → 用内存连接 DESCRIBE
    if is_file_function(table) {
      let sql = format!("DESCRIBE SELECT * FROM {table}");
      log::info!("show columns (file): {}", &sql);
      let cwd = self.cwd.clone();
      return crate::dialect::run_blocking(move || {
        let conn = duckdb::Connection::open_in_memory()?;
        if let Some(ref cwd) = cwd {
          conn.execute(&format!("SET file_search_path='{cwd}'"), [])?;
        }
        duckdb_sync::query(&conn, &sql)
      })
      .await;
    }
    // Regular table → query information_schema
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
    let this = self.clone();
    crate::dialect::run_blocking(move || this.connect()?.all_columns()).await
  }

  async fn functions(&self) -> anyhow::Result<Vec<FunctionMeta>> {
    let this = self.clone();
    crate::dialect::run_blocking(move || this.connect()?.functions()).await
  }

  async fn drop_table(&self, schema: Option<&str>, table: &str) -> anyhow::Result<String> {
    let (db, tbl) = if schema.is_none() && table.contains('.') {
      let parts: Vec<&str> = table.splitn(2, '.').collect();
      (parts[0], parts[1])
    } else {
      ("", table)
    };

    let table_name = if db.is_empty() {
      tbl.to_string()
    } else {
      format!("{db}.{tbl}")
    };
    let this = self.clone();
    crate::dialect::run_blocking(move || {
      this.connect()?.drop_table(&table_name)?;
      Ok(String::new())
    })
    .await
  }

  async fn table_row_count(&self, table: &str, r#where: &str) -> anyhow::Result<usize> {
    let this = self.clone();
    let sql = self._table_count_sql(table, r#where);
    crate::dialect::run_blocking(move || {
      let total = this
        .connect()?
        .inner
        .query_row(&sql, [], read_count_value)?;
      Ok(total)
    })
    .await
  }

  fn normalize(&self, name: &str) -> String {
    if name.contains(' ') {
      format!("\"{name}\"")
    } else {
      name.to_string()
    }
  }

  async fn export(
    &self,
    sql: &str,
    file: &str,
    format: &str,
    options: &crate::utils::ExportOptions,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<()> {
    if let Some(t) = cancel {
      t.check()?;
    }
    let this = self.clone();
    let sql = sql.to_string();
    let file = file.to_string();
    let format = format.to_string();
    let options = options.clone();
    // COPY is a single engine call; cooperative cancel is best-effort (pre-check only).
    let session = crate::session_ns::current_editor_session();
    crate::dialect::run_blocking(move || {
      this
        .connect_for_session(session.as_ref())?
        .export(&sql, &file, &format, &options)
    })
    .await
  }
  fn start_quote(&self) -> &'static str {
    "\""
  }
  fn end_quote(&self) -> &'static str {
    "\""
  }
  fn validator(&self, id: &str) -> bool {
    if id.is_empty() {
      return false;
    }

    if id.starts_with("'") && id.ends_with("'") {
      return true;
    }

    if fn_call_re().is_match(id) {
      return true;
    }

    let mut chars = id.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
      return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
  }
}

impl DuckDbConnection {
  pub(crate) fn connect(&self) -> anyhow::Result<DuckDbSyncConnection> {
    Ok(DuckDbSyncConnection::new(
      Some(self.path.clone()),
      self.cwd.clone(),
    )?)
  }

  fn connect_for_session(
    &self,
    session: Option<&crate::session_ns::EditorSessionNs>,
  ) -> anyhow::Result<DuckDbSyncConnection> {
    let conn = self.connect()?;
    if let Some(session) = session {
      for sql in crate::session_ns::duckdb_session_sql(session) {
        conn.inner.execute(&sql, [])?;
      }
    }
    Ok(conn)
  }
}

#[tokio::test]
async fn core_contract_on_temp_file() {
  use crate::dialect::contract::{ContractFixture, run_core_contract};
  // Each Connection call opens a new session. DuckDB only shares a file-backed
  // database across those sessions, so a private `:memory:` database would
  // drop the table between calls.
  let path = std::env::temp_dir().join(format!("duckling_duckdb_{}.db", nanoid::nanoid!(8)));
  let path_str = path.to_string_lossy().to_string();
  {
    let setup = DuckDbSyncConnection::new(Some(path_str.clone()), None).unwrap();
    setup
      .inner
      .execute_batch(
        "CREATE TABLE items (id INTEGER, name VARCHAR, score DOUBLE);
         INSERT INTO items VALUES (1, 'a', 1.5), (2, 'b', 2.5);",
      )
      .unwrap();
  }
  let conn = DuckDbConnection {
    path: path_str,
    cwd: None,
  };
  run_core_contract(
    &conn,
    &ContractFixture {
      table: "items",
      show_column: "main.items",
    },
  )
  .await;
  let _ = std::fs::remove_file(path);
}

#[tokio::test]
#[ignore = "requires a local duckdb file"]
async fn test_duckdb() {
  use arrow::util::pretty::print_batches;
  let conn = DuckDbSyncConnection::new(
    Some("D:/data_obs/product_nice_l1/deepseek.db".to_string()),
    None,
  )
  .unwrap();
  let res = conn.query("SELECT extension_name, installed, description FROM duckdb_extensions()");
  let (_, batch) = res.unwrap();
  let _ = print_batches(&[batch]);
}

#[cfg(test)]
mod file_function_tests {
  use super::is_file_function;

  #[test]
  fn test_is_file_function() {
    assert!(is_file_function("read_parquet('data.parquet')"));
    assert!(is_file_function("read_csv('data.csv')"));
    assert!(is_file_function("read_json('data.json')"));
    assert!(is_file_function("read_xlsx('data.xlsx')"));
    assert!(is_file_function("read_parquet('D:/path/to/file.parquet')"));
    assert!(is_file_function("  read_csv('file.csv')  "));

    assert!(!is_file_function("my_table"));
    assert!(!is_file_function("read_parquet"));
    assert!(!is_file_function("schema.read_parquet('f.parquet')"));
    assert!(!is_file_function("SELECT read_parquet('f.parquet')"));
  }
}
