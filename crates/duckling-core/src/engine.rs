use std::path::PathBuf;
use std::sync::Arc;

use crate::connection_registry::ConnectionRegistry;
use crate::inflight::InflightQueries;
use crate::payload::DialectPayload;
use crate::query;
use crate::response::ArrowResponse;
use crate::secret_store::{self, ConnectionSecrets};
use crate::session_manager::SessionManager;
use connector::utils::{FunctionMeta, Metadata, TreeNode};

#[derive(Clone)]
pub struct Engine {
  pub data_dir: PathBuf,
  pub registry: Arc<ConnectionRegistry>,
  pub sessions: Arc<SessionManager>,
  pub inflight: Arc<InflightQueries>,
}

impl Engine {
  pub fn new(data_dir: PathBuf) -> Self {
    let _ = std::fs::create_dir_all(&data_dir);
    Self {
      data_dir,
      registry: Arc::new(ConnectionRegistry::default()),
      sessions: Arc::new(SessionManager::default()),
      inflight: Arc::new(InflightQueries::default()),
    }
  }

  pub async fn query(
    &self,
    sql: String,
    limit: usize,
    offset: usize,
    dialect: DialectPayload,
    schema: Option<String>,
    request_id: Option<String>,
  ) -> Result<ArrowResponse, String> {
    query::query(
      &self.registry,
      &self.sessions,
      &self.inflight,
      sql,
      limit,
      offset,
      dialect,
      schema,
      request_id,
    )
    .await
  }

  pub async fn paging_query(
    &self,
    sql: String,
    limit: usize,
    offset: usize,
    dialect: DialectPayload,
    schema: Option<String>,
    request_id: Option<String>,
  ) -> Result<ArrowResponse, String> {
    query::paging_query(
      &self.registry,
      &self.sessions,
      &self.inflight,
      sql,
      limit,
      offset,
      dialect,
      schema,
      request_id,
    )
    .await
  }

  pub async fn query_table(
    &self,
    table: &str,
    limit: usize,
    offset: usize,
    order_by: Option<String>,
    where_sql: Option<String>,
    select_extras: Option<String>,
    dialect: DialectPayload,
    request_id: Option<String>,
  ) -> Result<ArrowResponse, String> {
    query::query_table(
      &self.registry,
      &self.sessions,
      &self.inflight,
      table,
      limit,
      offset,
      order_by,
      where_sql,
      select_extras,
      dialect,
      request_id,
    )
    .await
  }

  pub async fn get_db(&self, dialect: DialectPayload) -> Result<TreeNode, String> {
    query::get_db(&self.registry, &self.sessions, dialect).await
  }

  pub async fn list_databases(&self, dialect: DialectPayload) -> Result<Vec<String>, String> {
    query::list_databases(&self.registry, &self.sessions, dialect).await
  }

  pub async fn show_schema(
    &self,
    schema: &str,
    dialect: DialectPayload,
  ) -> Result<ArrowResponse, String> {
    query::show_schema(&self.registry, &self.sessions, schema, dialect).await
  }

  pub async fn show_column(
    &self,
    schema: Option<&str>,
    table: &str,
    dialect: DialectPayload,
  ) -> Result<ArrowResponse, String> {
    query::show_column(&self.registry, &self.sessions, schema, table, dialect).await
  }

  pub async fn find(
    &self,
    value: &str,
    path: &str,
    dialect: DialectPayload,
  ) -> Result<ArrowResponse, String> {
    query::find(&self.registry, &self.sessions, value, path, dialect).await
  }

  pub async fn list_files(
    &self,
    path: &str,
    dialect: DialectPayload,
  ) -> Result<ArrowResponse, String> {
    query::list_files(&self.registry, &self.sessions, path, dialect).await
  }

  pub fn set_session_idle_ttl(&self, secs: u64) -> u64 {
    self.sessions.set_idle_ttl_secs(secs);
    self.sessions.idle_ttl_secs()
  }

  pub async fn test_connection(&self, dialect: DialectPayload) -> Result<(), String> {
    query::test_connection(&self.registry, &self.sessions, dialect).await
  }

  pub async fn table_row_count(
    &self,
    table: &str,
    condition: &str,
    dialect: DialectPayload,
  ) -> Result<usize, String> {
    query::table_row_count(&self.registry, &self.sessions, table, condition, dialect).await
  }

  pub async fn all_columns(&self, dialect: DialectPayload) -> Result<Vec<Metadata>, String> {
    query::all_columns(&self.registry, &self.sessions, dialect).await
  }

  pub async fn list_functions(&self, dialect: DialectPayload) -> Result<Vec<FunctionMeta>, String> {
    query::list_functions(&self.registry, &self.sessions, dialect).await
  }

  pub async fn export(
    &self,
    sql: String,
    file: String,
    format: Option<String>,
    options: Option<connector::utils::ExportOptions>,
    dialect: DialectPayload,
    schema: Option<String>,
    request_id: Option<String>,
  ) -> Result<(), String> {
    query::export(
      &self.registry,
      &self.sessions,
      &self.inflight,
      sql,
      file,
      format,
      options,
      dialect,
      schema,
      request_id,
    )
    .await
  }

  pub fn cancel(&self, request_id: String) -> Result<bool, String> {
    query::cancel_query(&self.inflight, request_id)
  }

  pub async fn drop_table(
    &self,
    schema: Option<&str>,
    table: &str,
    dialect: DialectPayload,
  ) -> Result<String, String> {
    query::drop_table(&self.registry, &self.sessions, schema, table, dialect).await
  }

  pub async fn capabilities(
    &self,
    dialect: DialectPayload,
  ) -> Result<query::CapabilitiesResponse, String> {
    query::connection_capabilities(&self.registry, &self.sessions, dialect).await
  }

  pub async fn register(
    &self,
    request: crate::connection_registry::RegisterConnectionRequest,
  ) -> Result<(), String> {
    crate::connection_registry::register_connection(
      &self.data_dir,
      &self.registry,
      &self.sessions,
      request,
    )
    .await
  }

  pub async fn unregister(&self, id: String, delete_secrets: bool) -> Result<(), String> {
    crate::connection_registry::unregister_connection(
      &self.data_dir,
      &self.registry,
      &self.sessions,
      id,
      Some(delete_secrets),
    )
    .await
  }

  pub fn load_secrets(&self, id: &str) -> Result<Option<ConnectionSecrets>, String> {
    secret_store::secret_get(&self.data_dir, id)
  }
}
