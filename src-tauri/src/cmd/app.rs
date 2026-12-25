use std::sync::Mutex;

use tauri::{Manager, State};

use connector::utils::TreeNode;

pub use duckling_core::files::{ScratchSqlEntry, SqlfmtCheckResult};

pub struct OpenedFiles(pub Mutex<Option<Vec<String>>>);

fn data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
  app.path().app_data_dir().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn opened_files(state: State<'_, OpenedFiles>) -> Result<Vec<String>, String> {
  Ok(if let Some(files) = &*state.0.lock().unwrap() {
    files.to_vec()
  } else {
    vec![]
  })
}

#[tauri::command]
pub async fn format_sql(sql: &str) -> Result<String, String> {
  Ok(duckling_core::files::format_sql(sql))
}

#[tauri::command]
pub async fn check_sqlfmt(path: Option<String>) -> SqlfmtCheckResult {
  duckling_core::files::check_sqlfmt(path)
}

#[tauri::command]
pub async fn format_sql_sqlfmt(
  sql: String,
  path: Option<String>,
  line_length: Option<u32>,
  dialect: Option<String>,
) -> Result<String, String> {
  duckling_core::files::format_sql_sqlfmt(sql, path, line_length, dialect)
}

#[tauri::command]
pub async fn list_ssh_config_hosts() -> Vec<connector::ssh_config::SshConfigHost> {
  connector::ssh_config::list_ssh_config_hosts()
}

#[tauri::command]
pub async fn list_sql_dir(path: &str) -> Result<TreeNode, String> {
  duckling_core::files::list_sql_dir(path)
}

#[tauri::command]
pub async fn search_sql_contents(paths: Vec<String>, query: String) -> Result<Vec<String>, String> {
  Ok(duckling_core::files::search_sql_contents(paths, query))
}

#[tauri::command]
pub async fn read_text_file(path: &str) -> Result<String, String> {
  duckling_core::files::read_text_file(path)
}

#[tauri::command]
pub async fn write_text_file(path: &str, contents: String) -> Result<(), String> {
  duckling_core::files::write_text_file(path, contents)
}

#[tauri::command]
pub async fn get_scratch_dir(app: tauri::AppHandle) -> Result<String, String> {
  duckling_core::files::get_scratch_dir(&data_dir(&app)?)
}

#[tauri::command]
pub async fn write_scratch_sql(
  app: tauri::AppHandle,
  id: String,
  contents: String,
) -> Result<String, String> {
  duckling_core::files::write_scratch_sql(&data_dir(&app)?, &id, contents)
}

#[tauri::command]
pub async fn read_scratch_sql(app: tauri::AppHandle, id: String) -> Result<String, String> {
  duckling_core::files::read_scratch_sql(&data_dir(&app)?, &id)
}

#[tauri::command]
pub async fn delete_scratch_sql(app: tauri::AppHandle, id: String) -> Result<(), String> {
  duckling_core::files::delete_scratch_sql(&data_dir(&app)?, &id)
}

#[tauri::command]
pub async fn list_scratch_sql(app: tauri::AppHandle) -> Result<Vec<ScratchSqlEntry>, String> {
  duckling_core::files::list_scratch_sql(&data_dir(&app)?)
}

#[tauri::command]
pub async fn open_path(path: &str) -> Result<(), String> {
  duckling_core::files::open_path(path)
}

#[tauri::command]
pub async fn open_settings_dir(app: tauri::AppHandle) -> Result<String, String> {
  let dir = data_dir(&app)?;
  if !dir.exists() {
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
  }
  let path = dir.to_string_lossy().to_string();
  open::that(&dir).map_err(|e| format!("failed to open settings folder: {e}"))?;
  log::info!("Opened settings dir: {path}");
  Ok(path)
}

#[tauri::command]
pub async fn list_system_fonts() -> Result<Vec<String>, String> {
  duckling_core::files::list_system_fonts()
}
