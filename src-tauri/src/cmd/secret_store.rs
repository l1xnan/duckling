use std::collections::HashMap;

use tauri::{AppHandle, Manager};

pub use duckling_core::secret_store::{
  ConnectionProfileDto, ConnectionSecrets, ConnectionsExportDto,
};

fn data_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
  app.path().app_data_dir().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn secret_set(
  app: AppHandle,
  connection_id: String,
  secrets: ConnectionSecrets,
) -> Result<(), String> {
  duckling_core::secret_store::secret_set(&data_dir(&app)?, &connection_id, secrets)
}

#[tauri::command]
pub async fn secret_get(
  app: AppHandle,
  connection_id: String,
) -> Result<Option<ConnectionSecrets>, String> {
  duckling_core::secret_store::secret_get(&data_dir(&app)?, &connection_id)
}

#[tauri::command]
pub async fn secret_delete(app: AppHandle, connection_id: String) -> Result<(), String> {
  duckling_core::secret_store::secret_delete(&data_dir(&app)?, &connection_id)
}

#[tauri::command]
pub async fn connections_export_encrypt(
  connections: Vec<ConnectionProfileDto>,
  secrets_by_id: HashMap<String, ConnectionSecrets>,
  password: String,
) -> Result<ConnectionsExportDto, String> {
  duckling_core::secret_store::connections_export_encrypt(connections, secrets_by_id, password)
}

#[tauri::command]
pub async fn connections_import_decrypt(
  file: ConnectionsExportDto,
  password: String,
) -> Result<HashMap<String, ConnectionSecrets>, String> {
  duckling_core::secret_store::connections_import_decrypt(file, password)
}
