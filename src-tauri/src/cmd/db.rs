use tauri::State;

use super::connection_registry::ConnectionRegistry;
use super::inflight::InflightQueries;
use super::session_manager::SessionManager;
use crate::api::ArrowResponse;
use connector::utils::{FunctionMeta, Metadata, TreeNode};

pub use duckling_core::payload::DialectPayload;
pub use duckling_core::query::CapabilitiesResponse;

#[tauri::command]
pub async fn connection_capabilities(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  dialect: DialectPayload,
) -> Result<CapabilitiesResponse, String> {
  duckling_core::query::connection_capabilities(&registry, &sessions, dialect).await
}

#[tauri::command]
pub async fn cancel_query(
  inflight: State<'_, InflightQueries>,
  request_id: String,
) -> Result<bool, String> {
  duckling_core::query::cancel_query(&inflight, request_id)
}

#[tauri::command]
pub async fn set_session_idle_ttl(
  sessions: State<'_, SessionManager>,
  secs: u64,
) -> Result<u64, String> {
  duckling_core::query::set_session_idle_ttl(&sessions, secs)
}

#[tauri::command]
pub async fn get_session_idle_ttl(sessions: State<'_, SessionManager>) -> Result<u64, String> {
  duckling_core::query::get_session_idle_ttl(&sessions)
}

#[tauri::command]
pub async fn query(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  inflight: State<'_, InflightQueries>,
  sql: String,
  limit: usize,
  offset: usize,
  dialect: DialectPayload,
  schema: Option<String>,
  #[allow(non_snake_case)] requestId: Option<String>,
) -> Result<ArrowResponse, String> {
  duckling_core::query::query(
    &registry, &sessions, &inflight, sql, limit, offset, dialect, schema, requestId,
  )
  .await
}

#[tauri::command]
pub async fn paging_query(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  inflight: State<'_, InflightQueries>,
  sql: String,
  limit: usize,
  offset: usize,
  dialect: DialectPayload,
  schema: Option<String>,
  #[allow(non_snake_case)] requestId: Option<String>,
) -> Result<ArrowResponse, String> {
  duckling_core::query::paging_query(
    &registry, &sessions, &inflight, sql, limit, offset, dialect, schema, requestId,
  )
  .await
}

#[tauri::command]
pub async fn query_table(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  inflight: State<'_, InflightQueries>,
  table: &str,
  limit: usize,
  offset: usize,
  #[allow(non_snake_case)] orderBy: Option<String>,
  r#where: Option<String>,
  #[allow(non_snake_case)] selectExtras: Option<String>,
  dialect: DialectPayload,
  #[allow(non_snake_case)] requestId: Option<String>,
) -> Result<ArrowResponse, String> {
  duckling_core::query::query_table(
    &registry,
    &sessions,
    &inflight,
    table,
    limit,
    offset,
    orderBy,
    r#where,
    selectExtras,
    dialect,
    requestId,
  )
  .await
}

#[tauri::command]
pub async fn table_row_count(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  table: &str,
  condition: &str,
  dialect: DialectPayload,
) -> Result<usize, String> {
  duckling_core::query::table_row_count(&registry, &sessions, table, condition, dialect).await
}

#[tauri::command]
pub async fn export(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  inflight: State<'_, InflightQueries>,
  sql: String,
  file: String,
  format: Option<String>,
  options: Option<connector::utils::ExportOptions>,
  dialect: DialectPayload,
  schema: Option<String>,
  #[allow(non_snake_case)] requestId: Option<String>,
) -> Result<(), String> {
  duckling_core::query::export(
    &registry, &sessions, &inflight, sql, file, format, options, dialect, schema, requestId,
  )
  .await
}

#[tauri::command]
pub async fn find(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  value: &str,
  path: &str,
  dialect: DialectPayload,
) -> Result<ArrowResponse, String> {
  duckling_core::query::find(&registry, &sessions, value, path, dialect).await
}

#[tauri::command]
pub async fn get_db(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  dialect: DialectPayload,
) -> Result<TreeNode, String> {
  duckling_core::query::get_db(&registry, &sessions, dialect).await
}

#[tauri::command]
pub async fn list_databases(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  dialect: DialectPayload,
) -> Result<Vec<String>, String> {
  duckling_core::query::list_databases(&registry, &sessions, dialect).await
}

#[tauri::command]
pub async fn test_connection(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  dialect: DialectPayload,
) -> Result<(), String> {
  duckling_core::query::test_connection(&registry, &sessions, dialect).await
}

#[tauri::command]
pub async fn show_schema(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  schema: &str,
  dialect: DialectPayload,
) -> Result<ArrowResponse, String> {
  duckling_core::query::show_schema(&registry, &sessions, schema, dialect).await
}

#[tauri::command]
pub async fn list_files(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  path: &str,
  dialect: DialectPayload,
) -> Result<ArrowResponse, String> {
  duckling_core::query::list_files(&registry, &sessions, path, dialect).await
}

#[tauri::command]
pub async fn show_column(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  schema: Option<&str>,
  table: &str,
  dialect: DialectPayload,
) -> Result<ArrowResponse, String> {
  duckling_core::query::show_column(&registry, &sessions, schema, table, dialect).await
}

#[tauri::command]
pub async fn drop_table(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  schema: Option<&str>,
  table: &str,
  dialect: DialectPayload,
) -> Result<String, String> {
  duckling_core::query::drop_table(&registry, &sessions, schema, table, dialect).await
}

#[tauri::command]
pub async fn all_columns(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  dialect: DialectPayload,
) -> Result<Vec<Metadata>, String> {
  duckling_core::query::all_columns(&registry, &sessions, dialect).await
}

#[tauri::command]
pub async fn list_functions(
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  dialect: DialectPayload,
) -> Result<Vec<FunctionMeta>, String> {
  duckling_core::query::list_functions(&registry, &sessions, dialect).await
}
