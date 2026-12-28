use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use duckling_core::payload::DialectPayload;
use duckling_core::secret_store::ConnectionProfileDto;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedConnection {
  pub id: String,
  #[serde(rename = "displayName")]
  pub display_name: String,
  pub dialect: String,
  #[serde(default)]
  pub config: Option<Value>,
}

impl SavedConnection {
  pub fn payload(&self) -> DialectPayload {
    let mut payload = DialectPayload {
      connection_id: Some(self.id.clone()),
      dialect: self.dialect.clone(),
      ..Default::default()
    };
    if let Some(cfg) = &self.config {
      payload.path = str_field(cfg, "path");
      payload.username = str_field(cfg, "username");
      payload.host = str_field(cfg, "host");
      payload.port = str_field(cfg, "port");
      payload.database = str_field(cfg, "database");
      payload.cwd = str_field(cfg, "cwd");
      payload.uri = str_field(cfg, "uri");
      payload.glob = str_field(cfg, "glob");
      payload.ssl_mode = str_field(cfg, "sslMode").or_else(|| str_field(cfg, "ssl_mode"));
      payload.disable_ssl = cfg
        .get("disableSsl")
        .or_else(|| cfg.get("disable_ssl"))
        .and_then(|v| v.as_bool());
      payload.ssh_enabled = cfg
        .get("ssh_tunnel")
        .and_then(|v| v.get("enabled"))
        .and_then(|v| v.as_bool())
        .or_else(|| cfg.get("sshEnabled").and_then(|v| v.as_bool()));
      payload.ssh_host = str_field(cfg, "sshHost").or_else(|| {
        cfg.get("ssh_tunnel")
          .and_then(|v| v.get("host"))
          .and_then(|v| v.as_str())
          .map(|s| s.to_string())
      });
      payload.ssh_port = str_field(cfg, "sshPort").or_else(|| {
        cfg.get("ssh_tunnel").and_then(|v| {
          v.get("port").and_then(|port| {
            port
              .as_str()
              .map(|s| s.to_string())
              .or_else(|| port.as_i64().map(|n| n.to_string()))
          })
        })
      });
      payload.ssh_username = str_field(cfg, "sshUsername").or_else(|| {
        cfg.get("ssh_tunnel")
          .and_then(|v| v.get("username"))
          .and_then(|v| v.as_str())
          .map(|s| s.to_string())
      });
      payload.ssh_private_key_path = str_field(cfg, "sshPrivateKeyPath").or_else(|| {
        cfg.get("ssh_tunnel")
          .and_then(|v| v.get("private_key_path"))
          .and_then(|v| v.as_str())
          .map(|s| s.to_string())
      });
      payload.ssh_host_key_policy = str_field(cfg, "sshHostKeyPolicy").or_else(|| {
        cfg.get("ssh_tunnel")
          .and_then(|v| v.get("host_key_policy"))
          .and_then(|v| v.as_str())
          .map(|s| s.to_string())
      });
    }
    payload
  }

  pub fn visible_databases(&self) -> Option<Vec<String>> {
    self.config.as_ref().and_then(|cfg| {
      cfg.get("visibleDatabases").and_then(|v| v.as_array()).map(|items| {
        items
          .iter()
          .filter_map(|item| item.as_str().map(|s| s.to_string()))
          .collect()
      })
    })
  }

  pub fn schema_refresh_minutes(&self) -> u64 {
    self
      .config
      .as_ref()
      .and_then(|cfg| cfg.get("schemaRefreshMinutes"))
      .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|n| n.max(0) as u64)))
      .unwrap_or(0)
      .min(24 * 60)
  }

  pub fn to_profile_dto(&self) -> ConnectionProfileDto {
    ConnectionProfileDto {
      id: self.id.clone(),
      display_name: self.display_name.clone(),
      dialect: self.dialect.clone(),
      config: self.config.clone(),
      created_at: None,
      updated_at: None,
    }
  }
}

pub fn overlay_connection_form(mut base: DialectPayload, form: DialectPayload) -> DialectPayload {
  base.dialect = form.dialect;
  base.path = form.path;
  base.host = form.host;
  base.port = form.port;
  base.database = form.database;
  base.username = form.username;
  base.password = form.password;
  base.token = form.token;
  base.uri = form.uri;
  base.ssh_enabled = form.ssh_enabled.or(base.ssh_enabled);
  base.ssh_host = form.ssh_host.or(base.ssh_host);
  base.ssh_port = form.ssh_port.or(base.ssh_port);
  base.ssh_username = form.ssh_username.or(base.ssh_username);
  base.ssh_password = form.ssh_password.or(base.ssh_password);
  base.ssh_private_key_path = form.ssh_private_key_path.or(base.ssh_private_key_path);
  base.ssh_passphrase = form.ssh_passphrase.or(base.ssh_passphrase);
  base.ssh_host_key_policy = form.ssh_host_key_policy.or(base.ssh_host_key_policy);
  match base.dialect.as_str() {
    "duckdb" => base.cwd = form.cwd,
    "postgres" | "cockroachdb" => base.ssl_mode = form.ssl_mode.or(base.ssl_mode),
    "quack" => {
      base.glob = form.glob.or(base.glob);
      base.disable_ssl = form.disable_ssl.or(base.disable_ssl);
    }
    _ => {}
  }
  base.connection_id = form.connection_id.or(base.connection_id);
  base
}

pub fn connection_config_value(payload: &DialectPayload) -> Value {
  json!({
    "path": payload.path,
    "host": payload.host,
    "port": payload.port,
    "database": payload.database,
    "username": payload.username,
    "uri": payload.uri,
    "cwd": payload.cwd,
    "glob": payload.glob,
    "sslMode": payload.ssl_mode,
    "disableSsl": payload.disable_ssl,
    "sshEnabled": payload.ssh_enabled,
    "sshHost": payload.ssh_host,
    "sshPort": payload.ssh_port,
    "sshUsername": payload.ssh_username,
    "sshPrivateKeyPath": payload.ssh_private_key_path,
    "sshHostKeyPolicy": payload.ssh_host_key_policy,
  })
}

fn str_field(cfg: &Value, key: &str) -> Option<String> {
  cfg.get(key).and_then(|v| {
    if let Some(s) = v.as_str() {
      Some(s.to_string())
    } else if let Some(n) = v.as_i64() {
      Some(n.to_string())
    } else {
      None
    }
  })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryRun {
  pub id: String,
  pub sql: String,
  pub connection_id: Option<String>,
  pub at: u64,
  pub elapsed_ms: Option<u128>,
  pub ok: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FavoriteItem {
  pub id: String,
  pub title: String,
  pub kind: String,
  pub connection_id: Option<String>,
  pub table: Option<String>,
  pub sql: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SqlBookmark {
  pub id: String,
  pub title: String,
  pub sql: String,
  pub connection_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
  pub dark: bool,
  pub locale: String,
  pub page_size: usize,
  pub split_statements: bool,
  pub session_idle_secs: u64,
  pub font_size: f32,
  pub main_font_family: String,
  pub table_font_family: String,
  pub table_font_size: f32,
  pub code_font_family: String,
  pub code_font_size: f32,
  pub formatter: String,
  pub sqlfmt_path: String,
  pub hotkey_overrides: HashMap<String, String>,
  pub csv: crate::file_read::CsvReadParams,
  pub precision: u8,
  pub default_beautify: bool,
}

impl Default for AppSettings {
  fn default() -> Self {
    Self {
      dark: false,
      locale: "en".into(),
      page_size: 100,
      split_statements: false,
      session_idle_secs: 300,
      font_size: 14.0,
      main_font_family: ".SystemUIFont".into(),
      table_font_family: "Consolas".into(),
      table_font_size: 12.0,
      code_font_family: "Consolas".into(),
      code_font_size: 13.0,
      formatter: "sqlformat".into(),
      sqlfmt_path: String::new(),
      hotkey_overrides: HashMap::new(),
      csv: crate::file_read::CsvReadParams::default(),
      precision: crate::grid_layout::DEFAULT_PRECISION,
      default_beautify: true,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceData {
  #[serde(default)]
  pub sql_folders: Vec<String>,
  #[serde(default)]
  pub favorites: Vec<FavoriteItem>,
  #[serde(default)]
  pub bookmarks: Vec<SqlBookmark>,
  #[serde(default)]
  pub runs: Vec<QueryRun>,
  #[serde(default)]
  pub search_history: Vec<String>,
  #[serde(default)]
  pub last_scratch_id: Option<String>,
  #[serde(default)]
  pub where_history: Vec<String>,
  #[serde(default)]
  pub order_by_history: Vec<String>,
}

pub const MAX_TABLE_CLAUSE_HISTORY: usize = 8;

pub fn push_clause_term(list: &mut Vec<String>, term: &str) {
  let text = term.trim();
  if text.is_empty() {
    return;
  }
  list.retain(|item| item != text);
  list.insert(0, text.to_string());
  list.truncate(MAX_TABLE_CLAUSE_HISTORY);
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SshProfile {
  pub id: String,
  pub name: String,
  pub host: String,
  pub port: String,
  pub username: String,
  #[serde(default)]
  pub private_key_path: String,
  #[serde(default)]
  pub config_host: String,
  #[serde(default)]
  pub host_key_policy: String,
}

pub fn ssh_profile_secret_id(profile_id: &str) -> String {
  format!("ssh-profile:{profile_id}")
}

pub fn filter_visible_databases(
  node: &connector::utils::TreeNode,
  visible: Option<&[String]>,
  fallback_db: &str,
) -> connector::utils::TreeNode {
  let mut next = node.clone();
  let Some(visible) = visible else {
    return next;
  };
  let Some(children) = next.children.as_mut() else {
    return next;
  };
  if children.iter().any(|child| child.node_type == "database") {
    children.retain(|child| child.node_type != "database" || visible.iter().any(|name| name == &child.name));
  } else if !fallback_db.is_empty() && !visible.iter().any(|name| name == fallback_db) {
    children.clear();
  }
  next
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SshProfilesFile {
  #[serde(default)]
  pub profiles: Vec<SshProfile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct EditorViewState {
  #[serde(default)]
  pub cursors: std::collections::HashMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DurableState {
  pub settings: AppSettings,
  pub connections: Vec<SavedConnection>,
  pub workspace: WorkspaceData,
  pub ssh_profiles: Vec<SshProfile>,
  pub editor_views: EditorViewState,
}

static PERSIST_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConnectionsFile {
  #[serde(default)]
  pub connections: Vec<SavedConnection>,
}

pub fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

pub fn new_id() -> String {
  uuid::Uuid::new_v4().to_string()
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
  fs::read_to_string(path)
    .ok()
    .and_then(|s| serde_json::from_str(&s).ok())
    .unwrap_or_default()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
  }
  let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
  atomic_write(path, text.as_bytes())
}

fn temp_write_path(path: &Path) -> PathBuf {
  let file_name = path
    .file_name()
    .and_then(|name| name.to_str())
    .unwrap_or("data");
  let parent = path.parent().unwrap_or_else(|| Path::new("."));
  parent.join(format!(".{file_name}.{}.tmp", new_id()))
}

fn replace_file(from: &Path, to: &Path) -> Result<(), String> {
  match fs::rename(from, to) {
    Ok(()) => Ok(()),
    Err(first) => {
      if !to.exists() {
        return Err(first.to_string());
      }
      // Windows rename can fail when the destination already exists on older
      // filesystems. Move the current file aside, then put the new file in place.
      let backup = temp_write_path(to);
      fs::rename(to, &backup).map_err(|err| err.to_string())?;
      match fs::rename(from, to) {
        Ok(()) => {
          let _ = fs::remove_file(&backup);
          Ok(())
        }
        Err(err) => {
          let _ = fs::rename(&backup, to);
          Err(err.to_string())
        }
      }
    }
  }
}

fn sync_parent_dir(path: &Path) {
  #[cfg(unix)]
  {
    if let Some(parent) = path.parent() {
      if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
      }
    }
  }
  #[cfg(not(unix))]
  {
    let _ = path;
  }
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
  let tmp = temp_write_path(path);
  let write_tmp = (|| -> Result<(), String> {
    let mut file = File::create(&tmp).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(())
  })();
  if let Err(err) = write_tmp {
    let _ = fs::remove_file(&tmp);
    return Err(err);
  }
  if let Err(err) = replace_file(&tmp, path) {
    let _ = fs::remove_file(&tmp);
    return Err(err);
  }
  sync_parent_dir(path);
  Ok(())
}

pub fn push_pending_run(runs: &mut Vec<QueryRun>, run: QueryRun) {
  runs.insert(0, run);
  runs.truncate(500);
}

pub fn complete_query_run(
  runs: &mut [QueryRun],
  id: &str,
  ok: bool,
  elapsed_ms: Option<u128>,
) -> bool {
  let Some(run) = runs.iter_mut().find(|run| run.id == id) else {
    return false;
  };
  run.ok = ok;
  run.elapsed_ms = elapsed_ms;
  true
}

pub fn load_settings(dir: &Path) -> AppSettings {
  read_json(&dir.join("settings.json"))
}

pub fn save_settings(dir: &Path, settings: &AppSettings) -> Result<(), String> {
  write_json(&dir.join("settings.json"), settings)
}

pub fn load_connections(dir: &Path) -> Vec<SavedConnection> {
  let path = dir.join("connections.json");
  if let Ok(text) = fs::read_to_string(&path) {
    if let Ok(file) = serde_json::from_str::<ConnectionsFile>(&text) {
      if !file.connections.is_empty() {
        return file.connections;
      }
    }
    if let Ok(list) = serde_json::from_str::<Vec<SavedConnection>>(&text) {
      return list;
    }
  }
  Vec::new()
}

pub fn save_connections(dir: &Path, connections: &[SavedConnection]) -> Result<(), String> {
  write_json(
    &dir.join("connections.json"),
    &ConnectionsFile {
      connections: connections.to_vec(),
    },
  )
}

pub fn load_workspace(dir: &Path) -> WorkspaceData {
  read_json(&dir.join("workspace.json"))
}

pub fn save_workspace(dir: &Path, data: &WorkspaceData) -> Result<(), String> {
  write_json(&dir.join("workspace.json"), data)
}

pub fn load_layout(dir: &Path) -> Option<Value> {
  fs::read_to_string(dir.join("layout.json"))
    .ok()
    .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn save_layout(dir: &Path, value: &Value) -> Result<(), String> {
  write_json(&dir.join("layout.json"), value)
}

pub fn load_ssh_profiles(dir: &Path) -> Vec<SshProfile> {
  read_json::<SshProfilesFile>(&dir.join("ssh-profiles.json")).profiles
}

pub fn save_ssh_profiles(dir: &Path, profiles: &[SshProfile]) -> Result<(), String> {
  write_json(
    &dir.join("ssh-profiles.json"),
    &SshProfilesFile {
      profiles: profiles.to_vec(),
    },
  )
}

pub fn load_editor_view_state(dir: &Path) -> EditorViewState {
  read_json(&dir.join("editor-view-state.json"))
}

pub fn save_editor_view_state(dir: &Path, state: &EditorViewState) -> Result<(), String> {
  write_json(&dir.join("editor-view-state.json"), state)
}

pub fn load_durable(dir: &Path) -> DurableState {
  DurableState {
    settings: load_settings(dir),
    connections: load_connections(dir),
    workspace: load_workspace(dir),
    ssh_profiles: load_ssh_profiles(dir),
    editor_views: load_editor_view_state(dir),
  }
}

pub fn persist_merged(dir: &Path, local: &DurableState, base: &DurableState) -> Result<DurableState, String> {
  let _guard = PERSIST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
  let disk = load_durable(dir);
  let merged = merge_durable(base, local, &disk);
  save_settings(dir, &merged.settings)?;
  save_connections(dir, &merged.connections)?;
  save_workspace(dir, &merged.workspace)?;
  save_ssh_profiles(dir, &merged.ssh_profiles)?;
  save_editor_view_state(dir, &merged.editor_views)?;
  Ok(merged)
}

pub fn merge_durable(base: &DurableState, local: &DurableState, disk: &DurableState) -> DurableState {
  DurableState {
    settings: merge_settings(&base.settings, &local.settings, &disk.settings),
    connections: merge_by_id(
      &base.connections,
      &local.connections,
      &disk.connections,
      |item| item.id.as_str(),
    ),
    workspace: merge_workspace(&base.workspace, &local.workspace, &disk.workspace),
    ssh_profiles: merge_by_id(
      &base.ssh_profiles,
      &local.ssh_profiles,
      &disk.ssh_profiles,
      |item| item.id.as_str(),
    ),
    editor_views: merge_editor_views(&base.editor_views, &local.editor_views, &disk.editor_views),
  }
}

fn merge_settings(base: &AppSettings, local: &AppSettings, disk: &AppSettings) -> AppSettings {
  AppSettings {
    dark: pick_changed(base.dark, local.dark, disk.dark),
    locale: pick_changed_clone(&base.locale, &local.locale, &disk.locale),
    page_size: pick_changed(base.page_size, local.page_size, disk.page_size),
    split_statements: pick_changed(base.split_statements, local.split_statements, disk.split_statements),
    session_idle_secs: pick_changed(base.session_idle_secs, local.session_idle_secs, disk.session_idle_secs),
    font_size: pick_changed(base.font_size, local.font_size, disk.font_size),
    main_font_family: pick_changed_clone(&base.main_font_family, &local.main_font_family, &disk.main_font_family),
    table_font_family: pick_changed_clone(&base.table_font_family, &local.table_font_family, &disk.table_font_family),
    table_font_size: pick_changed(base.table_font_size, local.table_font_size, disk.table_font_size),
    code_font_family: pick_changed_clone(&base.code_font_family, &local.code_font_family, &disk.code_font_family),
    code_font_size: pick_changed(base.code_font_size, local.code_font_size, disk.code_font_size),
    formatter: pick_changed_clone(&base.formatter, &local.formatter, &disk.formatter),
    sqlfmt_path: pick_changed_clone(&base.sqlfmt_path, &local.sqlfmt_path, &disk.sqlfmt_path),
    hotkey_overrides: merge_map(&base.hotkey_overrides, &local.hotkey_overrides, &disk.hotkey_overrides),
    csv: pick_changed_clone(&base.csv, &local.csv, &disk.csv),
    precision: pick_changed(base.precision, local.precision, disk.precision),
    default_beautify: pick_changed(base.default_beautify, local.default_beautify, disk.default_beautify),
  }
}

fn merge_workspace(base: &WorkspaceData, local: &WorkspaceData, disk: &WorkspaceData) -> WorkspaceData {
  WorkspaceData {
    sql_folders: merge_string_list(&base.sql_folders, &local.sql_folders, &disk.sql_folders),
    favorites: merge_by_id(&base.favorites, &local.favorites, &disk.favorites, |item| item.id.as_str()),
    bookmarks: merge_by_id(&base.bookmarks, &local.bookmarks, &disk.bookmarks, |item| item.id.as_str()),
    runs: merge_by_id(&base.runs, &local.runs, &disk.runs, |item| item.id.as_str()),
    search_history: {
      let mut history = merge_string_list(&base.search_history, &local.search_history, &disk.search_history);
      history.truncate(20);
      history
    },
    last_scratch_id: pick_changed_clone(&base.last_scratch_id, &local.last_scratch_id, &disk.last_scratch_id),
    where_history: merge_string_list(&base.where_history, &local.where_history, &disk.where_history),
    order_by_history: merge_string_list(&base.order_by_history, &local.order_by_history, &disk.order_by_history),
  }
}

fn merge_editor_views(base: &EditorViewState, local: &EditorViewState, disk: &EditorViewState) -> EditorViewState {
  EditorViewState {
    cursors: merge_map(&base.cursors, &local.cursors, &disk.cursors),
  }
}

fn pick_changed<T: PartialEq + Copy>(base: T, local: T, disk: T) -> T {
  if local != base { local } else { disk }
}

fn pick_changed_clone<T: PartialEq + Clone>(base: &T, local: &T, disk: &T) -> T {
  if local != base { local.clone() } else { disk.clone() }
}

fn merge_by_id<T, F>(base: &[T], local: &[T], disk: &[T], id_of: F) -> Vec<T>
where
  T: Clone + PartialEq,
  F: Fn(&T) -> &str,
{
  if local == base {
    return disk.to_vec();
  }
  let local_ids: HashSet<&str> = local.iter().map(&id_of).collect();
  let deleted: HashSet<&str> = base
    .iter()
    .map(&id_of)
    .filter(|id| !local_ids.contains(id))
    .collect();
  let mut out = Vec::new();
  let mut seen = HashSet::new();
  for item in disk {
    let id = id_of(item);
    if deleted.contains(id) {
      continue;
    }
    if let Some(local_item) = local.iter().find(|candidate| id_of(candidate) == id) {
      let base_item = base.iter().find(|candidate| id_of(candidate) == id);
      if base_item != Some(local_item) {
        out.push(local_item.clone());
      } else {
        out.push(item.clone());
      }
    } else {
      out.push(item.clone());
    }
    seen.insert(id.to_string());
  }
  for item in local {
    let id = id_of(item);
    if !seen.insert(id.to_string()) {
      continue;
    }
    let unchanged = base.iter().any(|candidate| id_of(candidate) == id && candidate == item);
    if unchanged {
      continue;
    }
    out.push(item.clone());
  }
  out
}

fn merge_string_list(base: &[String], local: &[String], disk: &[String]) -> Vec<String> {
  if local == base {
    return disk.to_vec();
  }
  let local_set: HashSet<&str> = local.iter().map(String::as_str).collect();
  let deleted: HashSet<&str> = base
    .iter()
    .map(String::as_str)
    .filter(|item| !local_set.contains(item))
    .collect();
  let mut out = local.to_vec();
  for item in disk {
    if deleted.contains(item.as_str()) {
      continue;
    }
    if !out.iter().any(|existing| existing == item) {
      out.push(item.clone());
    }
  }
  out
}

fn merge_map<T: Clone + PartialEq>(
  base: &HashMap<String, T>,
  local: &HashMap<String, T>,
  disk: &HashMap<String, T>,
) -> HashMap<String, T> {
  if local == base {
    return disk.clone();
  }
  let mut out = disk.clone();
  for key in base.keys() {
    if !local.contains_key(key) {
      out.remove(key);
    }
  }
  for (key, value) in local {
    if base.get(key) != Some(value) {
      out.insert(key.clone(), value.clone());
    }
  }
  out
}

fn parse_json_value(value: &Value) -> Value {
  match value {
    Value::String(text) => serde_json::from_str(text).unwrap_or_else(|_| value.clone()),
    other => other.clone(),
  }
}

fn db_list_from_value(value: &Value) -> Vec<Value> {
  let value = parse_json_value(value);
  if let Some(list) = value.as_array() {
    return list.clone();
  }
  if let Some(list) = value.get("dbList").and_then(|v| v.as_array()) {
    return list.clone();
  }
  if let Some(state) = value.get("state") {
    let state = parse_json_value(state);
    if let Some(list) = state.get("dbList").and_then(|v| v.as_array()) {
      return list.clone();
    }
  }
  if let Some(connections) = value.get("connections") {
    return db_list_from_value(connections);
  }
  Vec::new()
}

fn merge_tauri_connection_settings(item: &Value, conn: &mut SavedConnection) {
  let visible = item.get("visibleDatabases").cloned();
  let refresh = item.get("schemaRefreshMinutes").cloned();
  if visible.is_none() && refresh.is_none() {
    return;
  }
  let mut cfg = conn.config.clone().unwrap_or_else(|| json!({}));
  let Some(obj) = cfg.as_object_mut() else {
    return;
  };
  if let Some(visible) = visible {
    obj.entry("visibleDatabases").or_insert(visible);
  }
  if let Some(refresh) = refresh {
    obj.entry("schemaRefreshMinutes").or_insert(refresh);
  }
  conn.config = Some(cfg);
}

fn saved_connection_from_tauri(item: Value) -> Option<SavedConnection> {
  let mut conn = serde_json::from_value::<SavedConnection>(item.clone()).ok()?;
  merge_tauri_connection_settings(&item, &mut conn);
  Some(conn)
}

pub fn import_tauri_connections(tauri_dir: &Path) -> Vec<SavedConnection> {
  let path = tauri_dir.join("connections.json");
  let Ok(text) = fs::read_to_string(path) else {
    return Vec::new();
  };
  let Ok(value) = serde_json::from_str::<Value>(&text) else {
    return Vec::new();
  };
  db_list_from_value(&value)
    .into_iter()
    .filter_map(saved_connection_from_tauri)
    .collect()
}


#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn import_reads_zustand_db_list() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-import-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let json = r#"{
      "state": {
        "dbList": [
          {"id":"c1","displayName":"Local","dialect":"duckdb","config":{"path":"a.duckdb"}}
        ]
      }
    }"#;
    fs::write(dir.join("connections.json"), json).unwrap();
    let list = import_tauri_connections(&dir);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "c1");
    assert_eq!(list[0].display_name, "Local");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn import_reads_tauri_plugin_store_connections_file() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-import-tauri-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let json = r#"{
      "connections": {
        "state": {
          "dbList": [
            {
              "id": "pg1",
              "displayName": "Warehouse",
              "dialect": "postgres",
              "config": {"host": "db.local", "database": "app"},
              "visibleDatabases": ["app", "analytics"],
              "schemaRefreshMinutes": 15
            },
            {
              "id": "my1",
              "displayName": "Shop",
              "dialect": "mysql",
              "config": {"host": "127.0.0.1"},
              "visibleDatabases": ["shop"],
              "schemaRefreshMinutes": 0
            }
          ]
        },
        "version": 0
      }
    }"#;
    fs::write(dir.join("connections.json"), json).unwrap();
    let list = import_tauri_connections(&dir);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "pg1");
    assert_eq!(list[0].display_name, "Warehouse");
    assert_eq!(
      list[0].visible_databases(),
      Some(vec!["app".into(), "analytics".into()])
    );
    assert_eq!(list[0].schema_refresh_minutes(), 15);
    assert_eq!(list[1].id, "my1");
    assert_eq!(list[1].visible_databases(), Some(vec!["shop".into()]));
    assert_eq!(list[1].schema_refresh_minutes(), 0);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn import_reads_top_level_db_list_and_keeps_config_settings() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-import-dblist-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let json = r#"{
      "dbList": [
        {
          "id": "c2",
          "displayName": "Duck",
          "dialect": "duckdb",
          "config": {
            "path": "a.duckdb",
            "visibleDatabases": ["main"],
            "schemaRefreshMinutes": 5
          }
        }
      ]
    }"#;
    fs::write(dir.join("connections.json"), json).unwrap();
    let list = import_tauri_connections(&dir);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].visible_databases(), Some(vec!["main".into()]));
    assert_eq!(list[0].schema_refresh_minutes(), 5);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn overlay_keeps_ssl_and_ssh_fields_missing_from_the_form() {
    let base = DialectPayload {
      dialect: "mysql".into(),
      host: Some("old-host".into()),
      ssl_mode: Some("require".into()),
      ssh_enabled: Some(true),
      ssh_host: Some("bastion".into()),
      ssh_port: Some("22".into()),
      ssh_username: Some("deploy".into()),
      ssh_private_key_path: Some("/k".into()),
      ..Default::default()
    };
    let form = DialectPayload {
      connection_id: Some("c1".into()),
      dialect: "mysql".into(),
      host: Some("new-host".into()),
      database: Some("app".into()),
      ..Default::default()
    };
    let merged = overlay_connection_form(base, form);
    assert_eq!(merged.host.as_deref(), Some("new-host"));
    assert_eq!(merged.database.as_deref(), Some("app"));
    assert_eq!(merged.ssl_mode.as_deref(), Some("require"));
    assert_eq!(merged.ssh_port.as_deref(), Some("22"));
    assert_eq!(merged.ssh_username.as_deref(), Some("deploy"));
    assert_eq!(merged.connection_id.as_deref(), Some("c1"));
    assert!(merged.password.is_none());
  }

  #[test]
  fn payload_reads_nested_ssh_tunnel_fields() {
    let conn = SavedConnection {
      id: "c1".into(),
      display_name: "mysql".into(),
      dialect: "mysql".into(),
      config: Some(json!({
        "host": "db",
        "ssh_tunnel": {
          "enabled": true,
          "host": "bastion",
          "port": 2222,
          "username": "deploy",
          "private_key_path": "/k",
          "host_key_policy": "strict"
        }
      })),
    };
    let payload = conn.payload();
    assert_eq!(payload.ssh_enabled, Some(true));
    assert_eq!(payload.ssh_host.as_deref(), Some("bastion"));
    assert_eq!(payload.ssh_port.as_deref(), Some("2222"));
    assert_eq!(payload.ssh_username.as_deref(), Some("deploy"));
    assert_eq!(payload.ssh_private_key_path.as_deref(), Some("/k"));
    assert_eq!(payload.ssh_host_key_policy.as_deref(), Some("strict"));
  }

  #[test]
  fn ssh_profile_reads_legacy_json_without_new_fields() {
    let profile: SshProfile = serde_json::from_str(
      r#"{"id":"p1","name":"bastion","host":"10.0.0.1","port":"22","username":"deploy","private_key_path":"/k"}"#,
    )
    .unwrap();
    assert_eq!(profile.config_host, "");
    assert_eq!(profile.host_key_policy, "");
    assert_eq!(ssh_profile_secret_id("p1"), "ssh-profile:p1");
  }

  #[test]
  fn visible_database_filter_hides_unchecked_schema() {
    let node = connector::utils::TreeNode {
      name: "root".into(),
      path: "root".into(),
      node_type: "root".into(),
      schema: None,
      size: None,
      comment: None,
      children: Some(vec![
        connector::utils::TreeNode {
          name: "main".into(),
          path: "main".into(),
          node_type: "database".into(),
          schema: None,
          size: None,
          comment: None,
          children: None,
        },
        connector::utils::TreeNode {
          name: "analytics".into(),
          path: "analytics".into(),
          node_type: "database".into(),
          schema: None,
          size: None,
          comment: None,
          children: None,
        },
      ]),
    };
    let filtered = filter_visible_databases(&node, Some(&["main".into()]), "main");
    let names: Vec<_> = filtered
      .children
      .unwrap()
      .into_iter()
      .map(|child| child.name)
      .collect();
    assert_eq!(names, vec!["main"]);
  }

  #[test]
  fn hotkey_override_replaces_default_keys() {
    let def = crate::hotkeys::hotkey_def("run").unwrap();
    let mut overrides = HashMap::new();
    assert_eq!(
      crate::hotkeys::effective_keys(def, &overrides),
      vec!["ctrl-enter".to_string(), "cmd-enter".to_string()]
    );
    overrides.insert("run".into(), "Ctrl-Shift-R".into());
    assert_eq!(
      crate::hotkeys::effective_keys(def, &overrides),
      vec!["ctrl-shift-r".to_string()]
    );
    assert_eq!(crate::hotkeys::display_key(def, &overrides), "Ctrl+Shift+R");
  }

  #[test]
  fn hotkey_conflict_detects_shared_effective_key() {
    let mut overrides = HashMap::new();
    assert_eq!(
      crate::hotkeys::find_conflict("run", "ctrl-p", &overrides).map(|def| def.id),
      Some("open_anything")
    );
    overrides.insert("open_anything".into(), "ctrl-shift-p".into());
    assert!(crate::hotkeys::find_conflict("run", "ctrl-p", &overrides).is_none());
    assert_eq!(
      crate::hotkeys::find_conflict("run", "ctrl-shift-p", &overrides).map(|def| def.id),
      Some("open_anything")
    );
  }

  fn favorite(id: &str, title: &str) -> FavoriteItem {
    FavoriteItem {
      id: id.into(),
      title: title.into(),
      kind: "table".into(),
      connection_id: Some("c1".into()),
      table: Some(title.into()),
      sql: None,
    }
  }

  fn durable_with_favorites(favorites: Vec<FavoriteItem>) -> DurableState {
    DurableState {
      settings: AppSettings::default(),
      connections: Vec::new(),
      workspace: WorkspaceData {
        favorites,
        ..Default::default()
      },
      ssh_profiles: Vec::new(),
      editor_views: EditorViewState::default(),
    }
  }

  #[test]
  fn persist_merged_keeps_other_window_favorites() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-merge-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let empty = durable_with_favorites(Vec::new());
    persist_merged(&dir, &empty, &empty).unwrap();

    let window_a = durable_with_favorites(vec![favorite("f1", "orders")]);
    persist_merged(&dir, &window_a, &empty).unwrap();

    let window_b = durable_with_favorites(vec![favorite("f2", "items")]);
    persist_merged(&dir, &window_b, &empty).unwrap();

    let disk = load_durable(&dir);
    let ids: Vec<_> = disk.workspace.favorites.iter().map(|item| item.id.as_str()).collect();
    assert!(ids.contains(&"f1"));
    assert!(ids.contains(&"f2"));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn persist_merged_does_not_restore_deleted_favorite() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-merge-del-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let both = durable_with_favorites(vec![favorite("f1", "orders"), favorite("f2", "items")]);
    persist_merged(&dir, &both, &durable_with_favorites(Vec::new())).unwrap();

    let after_delete = durable_with_favorites(vec![favorite("f2", "items")]);
    persist_merged(&dir, &after_delete, &both).unwrap();

    let stale = durable_with_favorites(vec![
      favorite("f1", "orders"),
      favorite("f2", "items"),
      favorite("f3", "users"),
    ]);
    persist_merged(&dir, &stale, &both).unwrap();

    let disk = load_durable(&dir);
    let ids: Vec<_> = disk.workspace.favorites.iter().map(|item| item.id.as_str()).collect();
    assert!(ids.contains(&"f2"));
    assert!(ids.contains(&"f3"));
    assert!(!ids.contains(&"f1"));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn persist_merged_keeps_newer_settings_from_disk() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-merge-settings-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let base = DurableState {
      settings: AppSettings::default(),
      connections: Vec::new(),
      workspace: WorkspaceData::default(),
      ssh_profiles: Vec::new(),
      editor_views: EditorViewState::default(),
    };
    persist_merged(&dir, &base, &base).unwrap();

    let mut newer = base.clone();
    newer.settings.locale = "zh-CN".into();
    persist_merged(&dir, &newer, &base).unwrap();

    let mut stale = base.clone();
    stale.settings.page_size = 50;
    persist_merged(&dir, &stale, &base).unwrap();

    let disk = load_durable(&dir);
    assert_eq!(disk.settings.locale, "zh-CN");
    assert_eq!(disk.settings.page_size, 50);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn clause_history_keeps_recent_unique_terms() {
    let mut terms = Vec::new();
    push_clause_term(&mut terms, "id > 1");
    push_clause_term(&mut terms, "qty > 2");
    push_clause_term(&mut terms, "id > 1");
    assert_eq!(terms, vec!["id > 1", "qty > 2"]);
  }

  #[test]
  fn atomic_write_overwrites_existing_json() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-atomic-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    save_settings(&dir, &AppSettings::default()).unwrap();
    let mut next = AppSettings::default();
    next.locale = "zh-CN".into();
    next.page_size = 25;
    save_settings(&dir, &next).unwrap();
    let loaded = load_settings(&dir);
    assert_eq!(loaded.locale, "zh-CN");
    assert_eq!(loaded.page_size, 25);
    let leftovers: Vec<_> = fs::read_dir(&dir)
      .unwrap()
      .filter_map(|entry| entry.ok())
      .map(|entry| entry.file_name().to_string_lossy().into_owned())
      .filter(|name| name.ends_with(".tmp"))
      .collect();
    assert!(leftovers.is_empty(), "temporary files should be renamed away: {leftovers:?}");
    assert!(path.exists());
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn atomic_write_keeps_original_when_replace_fails() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-atomic-fail-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("connections.json");
    fs::write(&path, "{\"connections\":[]}").unwrap();
    let missing = dir.join("missing.tmp");
    let err = replace_file(&missing, &path).unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\"connections\":[]}");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn query_history_records_pending_then_completion() {
    let mut runs = Vec::new();
    push_pending_run(
      &mut runs,
      QueryRun {
        id: "r1".into(),
        sql: "select 1".into(),
        connection_id: Some("c1".into()),
        at: 1,
        elapsed_ms: None,
        ok: false,
      },
    );
    assert_eq!(runs.len(), 1);
    assert!(!runs[0].ok);
    assert!(complete_query_run(&mut runs, "r1", true, Some(12)));
    assert!(runs[0].ok);
    assert_eq!(runs[0].elapsed_ms, Some(12));
    assert!(complete_query_run(&mut runs, "r1", false, Some(40)));
    assert_eq!(runs.len(), 1);
    assert!(!runs[0].ok);
    assert!(!complete_query_run(&mut runs, "missing", true, Some(1)));
  }

  #[test]
  fn download_url_allows_only_https_github_hosts() {
    assert!(crate::update::allowed_download_url("https://github.com/l1xnan/duckling/releases/download/v0.61.0/app.exe").is_ok());
    assert!(crate::update::allowed_download_url("https://objects.githubusercontent.com/github-production-release-asset/app.exe").is_ok());
    assert!(crate::update::allowed_download_url("https://release-assets.githubusercontent.com/github-production-release-asset/app.exe").is_ok());
    assert!(crate::update::allowed_download_url("http://github.com/l1xnan/duckling/releases/download/app.exe").is_err());
    assert!(crate::update::allowed_download_url("https://evil.example/github.com/app.exe").is_err());
    assert!(crate::update::allowed_download_url("https://github.com.evil.example/app.exe").is_err());
    assert!(crate::update::allowed_download_url("https://user@github.com/app.exe").is_err());
  }

  #[test]
  fn asset_name_rejects_paths_and_keeps_single_filename() {
    assert_eq!(
      crate::update::sanitize_asset_name("duckling-gpui-setup.exe").unwrap(),
      "duckling-gpui-setup.exe"
    );
    assert!(crate::update::sanitize_asset_name("../evil.exe").is_err());
    assert!(crate::update::sanitize_asset_name("dir/setup.exe").is_err());
    assert!(crate::update::sanitize_asset_name("dir\\setup.exe").is_err());
    assert!(crate::update::sanitize_asset_name("/tmp/setup.exe").is_err());
    assert!(crate::update::sanitize_asset_name("C:\\setup.exe").is_err());
    let path = crate::update::installer_path("duckling-gpui-setup.exe").unwrap();
    assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("duckling-gpui-setup.exe"));
    assert!(path.ends_with(std::path::Path::new("duckling-gpui-updates").join("duckling-gpui-setup.exe")));
  }

  #[test]
  fn version_compare_and_gpui_asset_pick() {
    assert!(crate::update::is_newer("v0.2.0", "0.1.0"));
    assert!(!crate::update::is_newer("0.1.0", "0.1.0"));
    assert!(!crate::update::is_newer("0.1.0", "0.2.0"));
    assert!(crate::update::versions_match("v0.1.0", "0.1.0"));
    assert!(!crate::update::versions_match("0.61.0", "0.1.0"));
    let package: serde_json::Value =
      serde_json::from_str(include_str!("../../../package.json")).unwrap();
    assert_eq!(
      crate::update::current_version(),
      package["version"].as_str().unwrap()
    );
    let tauri_assets = vec![
      ("Duckling_0.61.0_x64_en-US.msi".into(), "msi".into()),
      ("Duckling_0.61.0_x64-setup.exe".into(), "exe".into()),
    ];
    assert!(crate::update::pick_gpui_asset(&tauri_assets).is_none());
    let gpui_assets = vec![
      ("Duckling_0.61.0_x64-setup.exe".into(), "tauri".into()),
      ("duckling-gpui_0.61.0_x64-setup.exe".into(), "win".into()),
      ("duckling-gpui_0.61.0_aarch64.dmg".into(), "mac".into()),
      ("duckling-gpui_0.61.0_amd64.AppImage".into(), "linux".into()),
    ];
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &gpui_assets,
        crate::update::UpdateOs::Windows,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_x64-setup.exe".into())
    );
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &gpui_assets,
        crate::update::UpdateOs::Macos,
        crate::update::UpdateArch::Aarch64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_aarch64.dmg".into())
    );
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &gpui_assets,
        crate::update::UpdateOs::Linux,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_amd64.AppImage".into())
    );
    assert!(
      crate::update::pick_gpui_asset_for(
        &gpui_assets,
        crate::update::UpdateOs::Linux,
        crate::update::UpdateArch::Aarch64
      )
      .is_none()
    );
  }

  #[test]
  fn sha256_digest_and_checksum_file_parsing() {
    let digest = crate::update::parse_sha256_digest(
      "sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae",
    )
    .unwrap();
    assert_eq!(digest.len(), 64);
    assert!(crate::update::verify_sha256(b"foo", &digest).is_ok());
    assert!(crate::update::verify_sha256(b"bar", &digest).is_err());
    let sums = "\
2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae  duckling-gpui_0.61.0_amd64.AppImage
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  other.bin
";
    assert_eq!(
      crate::update::checksum_from_sums(sums, "duckling-gpui_0.61.0_amd64.AppImage").as_deref(),
      Some("2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae")
    );
  }

  fn packaged_update_assets() -> Vec<(String, String)> {
    vec![
      ("duckling-gpui_0.61.0_x64-setup.exe".into(), "win-setup".into()),
      ("duckling-gpui_0.61.0_windows_x64.zip".into(), "win-zip".into()),
      ("duckling-gpui_0.61.0_aarch64.dmg".into(), "mac-arm".into()),
      ("duckling-gpui_0.61.0_x64.dmg".into(), "mac-x64".into()),
      ("duckling-gpui_0.61.0_macos_aarch64.zip".into(), "mac-arm-zip".into()),
      ("duckling-gpui_0.61.0_macos_x64.zip".into(), "mac-x64-zip".into()),
      ("duckling-gpui_0.61.0_amd64.AppImage".into(), "linux-appimage".into()),
      ("duckling-gpui_0.61.0_amd64.deb".into(), "linux-deb".into()),
      ("Duckling_0.61.0_x64-setup.exe".into(), "tauri".into()),
    ]
  }

  #[test]
  fn packaged_asset_names_match_each_platform() {
    let assets = packaged_update_assets();
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Windows,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_x64-setup.exe".into())
    );
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Macos,
        crate::update::UpdateArch::Aarch64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_aarch64.dmg".into())
    );
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Macos,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_x64.dmg".into())
    );
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Linux,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_amd64.AppImage".into())
    );
    assert!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Linux,
        crate::update::UpdateArch::Aarch64
      )
      .is_none()
    );
    assert!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Windows,
        crate::update::UpdateArch::Aarch64
      )
      .is_none()
    );
  }

  #[test]
  fn packaged_linux_deb_is_used_when_appimage_is_absent() {
    let assets = vec![
      ("duckling-gpui_0.61.0_amd64.deb".into(), "linux-deb".into()),
      ("duckling-gpui_0.61.0_linux_amd64.tar.gz".into(), "linux-tar".into()),
    ];
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Linux,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_amd64.deb".into())
    );
  }

  #[test]
  fn portable_zip_does_not_cross_operating_systems() {
    let assets = vec![("duckling-gpui_0.61.0_windows_x64.zip".into(), "win-zip".into())];
    assert_eq!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Windows,
        crate::update::UpdateArch::X64
      )
      .map(|item| item.0),
      Some("duckling-gpui_0.61.0_windows_x64.zip".into())
    );
    assert!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Macos,
        crate::update::UpdateArch::X64
      )
      .is_none()
    );
    assert!(
      crate::update::pick_gpui_asset_for(
        &assets,
        crate::update::UpdateOs::Linux,
        crate::update::UpdateArch::X64
      )
      .is_none()
    );
  }

  #[test]
  fn gpui_release_tags_normalize_to_package_versions() {
    assert_eq!(crate::update::normalize_version("gpui-v0.61.0"), "0.61.0");
    assert_eq!(crate::update::normalize_version("v0.61.0"), "0.61.0");
    assert!(crate::update::versions_match("gpui-v0.61.0", "0.61.0"));
    assert!(crate::update::is_newer("gpui-v0.62.0", "0.61.0"));
    assert!(crate::update::is_gpui_release_tag("gpui-v0.61.0"));
    assert!(!crate::update::is_gpui_release_tag("v0.61.0"));
  }

  #[test]
  fn sha256sums_txt_matches_packaged_asset_names() {
    let sums = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  duckling-gpui_0.61.0_x64-setup.exe
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  duckling-gpui_0.61.0_aarch64.dmg
cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc  duckling-gpui_0.61.0_x64.dmg
dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd  duckling-gpui_0.61.0_amd64.deb
eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee  duckling-gpui_0.61.0_amd64.AppImage
";
    assert_eq!(
      crate::update::checksum_from_sums(sums, "duckling-gpui_0.61.0_x64-setup.exe").as_deref(),
      Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
    );
    assert_eq!(
      crate::update::checksum_from_sums(sums, "duckling-gpui_0.61.0_aarch64.dmg").as_deref(),
      Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
    );
    assert_eq!(
      crate::update::checksum_from_sums(sums, "duckling-gpui_0.61.0_x64.dmg").as_deref(),
      Some("cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc")
    );
    assert_eq!(
      crate::update::checksum_from_sums(sums, "duckling-gpui_0.61.0_amd64.deb").as_deref(),
      Some("dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd")
    );
    assert_eq!(
      crate::update::parse_sha256_digest("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff")
        .as_deref(),
      Some("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff")
    );
  }
}
