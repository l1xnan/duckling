use tauri::{AppHandle, Manager, State};

use super::session_manager::SessionManager;
pub use duckling_core::connection_registry::{ConnectionRegistry, RegisterConnectionRequest};

fn data_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
  app.path().app_data_dir().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn register_connection(
  app: AppHandle,
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  request: RegisterConnectionRequest,
) -> Result<(), String> {
  duckling_core::connection_registry::register_connection(
    &data_dir(&app)?,
    &registry,
    &sessions,
    request,
  )
  .await
}

#[tauri::command]
pub async fn unregister_connection(
  app: AppHandle,
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  connection_id: String,
  delete_secrets: Option<bool>,
) -> Result<(), String> {
  duckling_core::connection_registry::unregister_connection(
    &data_dir(&app)?,
    &registry,
    &sessions,
    connection_id,
    delete_secrets,
  )
  .await
}

#[tauri::command]
pub async fn sync_connections(
  app: AppHandle,
  registry: State<'_, ConnectionRegistry>,
  sessions: State<'_, SessionManager>,
  connections: Vec<RegisterConnectionRequest>,
) -> Result<(), String> {
  duckling_core::connection_registry::sync_connections(
    &data_dir(&app)?,
    &registry,
    &sessions,
    connections,
  )
  .await
}
