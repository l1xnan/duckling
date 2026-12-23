use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::conn::ConnFlags;

const APP_IDENTIFIER: &str = "com.duckling.dev";
const KEYRING_SERVICE: &str = "app.duckling.connections";

#[derive(Debug, Clone)]
pub struct SavedConnection {
  pub id: String,
  pub name: String,
  pub dialect: String,
  pub source: &'static str,
  pub flags: ConnFlags,
}

#[derive(Debug, Default, Deserialize)]
struct ConnectionSecrets {
  #[serde(default)]
  password: Option<String>,
  #[serde(default)]
  ssh_password: Option<String>,
  #[serde(default)]
  ssh_passphrase: Option<String>,
  #[serde(default)]
  token: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct SshProfile {
  id: String,
  #[serde(default)]
  host: Option<String>,
  #[serde(default)]
  port: Option<String>,
  #[serde(default)]
  username: Option<String>,
  #[serde(default)]
  private_key_path: Option<String>,
  #[serde(default)]
  host_key_policy: Option<String>,
}

pub fn app_data_dir() -> PathBuf {
  if let Ok(path) = env::var("DUCKLING_APP_DATA")
    && !path.trim().is_empty()
  {
    return PathBuf::from(path);
  }
  #[cfg(windows)]
  {
    if let Ok(appdata) = env::var("APPDATA")
      && !appdata.trim().is_empty()
    {
      return PathBuf::from(appdata).join(APP_IDENTIFIER);
    }
    let home = env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
      .join("AppData")
      .join("Roaming")
      .join(APP_IDENTIFIER)
  }
  #[cfg(target_os = "macos")]
  {
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    return PathBuf::from(home)
      .join("Library")
      .join("Application Support")
      .join(APP_IDENTIFIER);
  }
  #[cfg(not(any(windows, target_os = "macos")))]
  {
    if let Ok(xdg) = env::var("XDG_DATA_HOME")
      && !xdg.trim().is_empty()
    {
      return PathBuf::from(xdg).join(APP_IDENTIFIER);
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
      .join(".local")
      .join("share")
      .join(APP_IDENTIFIER)
  }
}

pub fn list_app_connections() -> anyhow::Result<Vec<SavedConnection>> {
  list_app_connections_in(&app_data_dir())
}

pub fn list_app_connections_in(dir: &Path) -> anyhow::Result<Vec<SavedConnection>> {
  let connections_path = dir.join("connections.json");
  if !connections_path.is_file() {
    return Ok(Vec::new());
  }
  let raw = fs::read_to_string(&connections_path)?;
  let db_list = parse_db_list(&raw)?;
  let ssh_profiles = load_ssh_profiles(dir);
  let mut out = Vec::new();
  for item in db_list {
    if let Some(saved) = saved_from_db_item(dir, &item, &ssh_profiles) {
      out.push(saved);
    }
  }
  Ok(out)
}

pub fn find_app_connection(name: &str) -> anyhow::Result<Option<SavedConnection>> {
  find_app_connection_in(&app_data_dir(), name)
}

pub fn find_app_connection_in(dir: &Path, name: &str) -> anyhow::Result<Option<SavedConnection>> {
  let name = name.trim();
  if name.is_empty() {
    return Ok(None);
  }
  let all = list_app_connections_in(dir)?;
  if let Some(found) = all.iter().find(|c| c.id == name) {
    return Ok(Some(found.clone()));
  }
  let exact: Vec<_> = all.iter().filter(|c| c.name == name).cloned().collect();
  if exact.len() == 1 {
    return Ok(exact.into_iter().next());
  }
  if exact.len() > 1 {
    anyhow::bail!("multiple saved connections named '{name}'; pass the connection id");
  }
  let lower = name.to_ascii_lowercase();
  let ci: Vec<_> = all
    .into_iter()
    .filter(|c| c.name.to_ascii_lowercase() == lower)
    .collect();
  if ci.len() == 1 {
    return Ok(ci.into_iter().next());
  }
  if ci.len() > 1 {
    anyhow::bail!("multiple saved connections named '{name}'; pass the connection id");
  }
  Ok(None)
}

pub fn public_saved_connection(saved: &SavedConnection) -> Value {
  serde_json::json!({
    "id": saved.id,
    "name": saved.name,
    "displayName": saved.name,
    "dialect": saved.dialect,
    "source": saved.source,
    "connection": crate::conn::public_conn_summary(&saved.flags),
  })
}

fn parse_db_list(raw: &str) -> anyhow::Result<Vec<Value>> {
  let value: Value = serde_json::from_str(raw)?;
  let payload = unwrap_store_value(&value, "connections");
  let state = payload.get("state").cloned().unwrap_or(payload);
  Ok(
    state
      .get("dbList")
      .and_then(|v| v.as_array())
      .cloned()
      .unwrap_or_default(),
  )
}

fn unwrap_store_value(value: &Value, key: &str) -> Value {
  let inner = value.get(key).cloned().unwrap_or_else(|| value.clone());
  if let Some(s) = inner.as_str() {
    serde_json::from_str(s).unwrap_or(inner)
  } else {
    inner
  }
}

fn load_ssh_profiles(dir: &Path) -> BTreeMap<String, SshProfile> {
  let path = dir.join("ssh-profiles.json");
  let Ok(raw) = fs::read_to_string(path) else {
    return BTreeMap::new();
  };
  let Ok(value) = serde_json::from_str::<Value>(&raw) else {
    return BTreeMap::new();
  };
  let payload = unwrap_store_value(&value, "sshProfiles");
  let state = payload.get("state").cloned().unwrap_or(payload);
  let mut map = BTreeMap::new();
  if let Some(items) = state.get("profiles").and_then(|v| v.as_array()) {
    for item in items {
      if let Ok(profile) = serde_json::from_value::<SshProfile>(item.clone()) {
        map.insert(profile.id.clone(), profile);
      }
    }
  }
  map
}

fn saved_from_db_item(
  dir: &Path,
  item: &Value,
  ssh_profiles: &BTreeMap<String, SshProfile>,
) -> Option<SavedConnection> {
  let id = item.get("id")?.as_str()?.trim().to_string();
  if id.is_empty() {
    return None;
  }
  let name = item
    .get("displayName")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(&id)
    .to_string();
  let config = item.get("config").cloned().unwrap_or(Value::Null);
  let dialect = config
    .get("dialect")
    .and_then(|v| v.as_str())
    .or_else(|| item.get("dialect").and_then(|v| v.as_str()))
    .unwrap_or("")
    .to_string();
  if dialect.is_empty() {
    return None;
  }

  let mut flags = ConnFlags {
    dialect: Some(dialect.clone()),
    path: json_str(&config, "path"),
    host: json_str(&config, "host"),
    port: json_str(&config, "port"),
    database: json_str(&config, "database"),
    username: json_str(&config, "username"),
    cwd: json_str(&config, "cwd"),
    uri: json_str(&config, "uri"),
    glob: json_str(&config, "glob"),
    disable_ssl: config.get("disable_ssl").and_then(|v| v.as_bool()),
    ssl_mode: json_str(&config, "ssl_mode"),
    ..Default::default()
  };

  apply_ssh_tunnel(&mut flags, &config, ssh_profiles);
  apply_legacy_ssh(&mut flags, &config);
  apply_secrets(&mut flags, &load_secrets(dir, &id));
  if let Some(profile_id) = ssh_profile_id(&config) {
    let ssh_secrets = load_secrets(dir, &format!("ssh-profile:{profile_id}"));
    if flags.ssh_password.is_none() {
      flags.ssh_password = ssh_secrets.ssh_password;
    }
    if flags.ssh_passphrase.is_none() {
      flags.ssh_passphrase = ssh_secrets.ssh_passphrase;
    }
  }

  Some(SavedConnection {
    id,
    name,
    dialect,
    source: "app",
    flags,
  })
}

fn apply_ssh_tunnel(
  flags: &mut ConnFlags,
  config: &Value,
  ssh_profiles: &BTreeMap<String, SshProfile>,
) {
  let Some(tunnel) = config.get("ssh_tunnel") else {
    return;
  };
  let enabled = tunnel
    .get("enabled")
    .and_then(|v| v.as_bool())
    .unwrap_or(true);
  if !enabled {
    return;
  }
  let profile = tunnel
    .get("profile_id")
    .and_then(|v| v.as_str())
    .and_then(|id| ssh_profiles.get(id));
  flags.ssh_host = json_str(tunnel, "host").or_else(|| profile.and_then(|p| p.host.clone()));
  flags.ssh_port = json_str(tunnel, "port")
    .or_else(|| profile.and_then(|p| p.port.clone()))
    .or(Some("22".into()));
  flags.ssh_username =
    json_str(tunnel, "username").or_else(|| profile.and_then(|p| p.username.clone()));
  flags.ssh_private_key_path = json_str(tunnel, "private_key_path")
    .or_else(|| profile.and_then(|p| p.private_key_path.clone()));
  flags.ssh_host_key_policy = json_str(tunnel, "host_key_policy")
    .or_else(|| profile.and_then(|p| p.host_key_policy.clone()))
    .or(Some("insecure".into()));
  flags.ssh_password = json_str(tunnel, "password");
  flags.ssh_passphrase = json_str(tunnel, "passphrase");
}

fn apply_legacy_ssh(flags: &mut ConnFlags, config: &Value) {
  if flags.ssh_host.is_some() {
    return;
  }
  if config.get("ssh_enabled").and_then(|v| v.as_bool()) != Some(true)
    && json_str(config, "ssh_host").is_none()
  {
    return;
  }
  flags.ssh_host = json_str(config, "ssh_host");
  flags.ssh_port = json_str(config, "ssh_port").or(Some("22".into()));
  flags.ssh_username = json_str(config, "ssh_username");
  flags.ssh_private_key_path = json_str(config, "ssh_private_key_path");
  flags.ssh_host_key_policy = json_str(config, "ssh_host_key_policy");
  flags.ssh_password = json_str(config, "ssh_password");
  flags.ssh_passphrase = json_str(config, "ssh_passphrase");
}

fn ssh_profile_id(config: &Value) -> Option<String> {
  config
    .pointer("/ssh_tunnel/profile_id")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned)
}

fn apply_secrets(flags: &mut ConnFlags, secrets: &ConnectionSecrets) {
  if flags.password.is_none() {
    flags.password = nonempty(secrets.password.clone());
  }
  if flags.token.is_none() {
    flags.token = nonempty(secrets.token.clone());
  }
  if flags.ssh_password.is_none() {
    flags.ssh_password = nonempty(secrets.ssh_password.clone());
  }
  if flags.ssh_passphrase.is_none() {
    flags.ssh_passphrase = nonempty(secrets.ssh_passphrase.clone());
  }
}

fn load_secrets(dir: &Path, connection_id: &str) -> ConnectionSecrets {
  if let Some(secrets) = read_keyring(connection_id) {
    return secrets;
  }
  read_vault(dir, connection_id).unwrap_or_default()
}

fn read_keyring(connection_id: &str) -> Option<ConnectionSecrets> {
  let entry = keyring::Entry::new(KEYRING_SERVICE, connection_id).ok()?;
  let payload = entry.get_password().ok()?;
  serde_json::from_str(&payload).ok()
}

fn read_vault(dir: &Path, connection_id: &str) -> Option<ConnectionSecrets> {
  let path = dir
    .join("connection-secrets")
    .join(format!("{}.json", sanitize_connection_id(connection_id)));
  let raw = fs::read_to_string(path).ok()?;
  serde_json::from_str(&raw).ok()
}

fn sanitize_connection_id(connection_id: &str) -> String {
  connection_id
    .chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
        c
      } else {
        '_'
      }
    })
    .collect()
}

fn json_str(value: &Value, key: &str) -> Option<String> {
  value
    .get(key)
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToOwned::to_owned)
}

fn nonempty(value: Option<String>) -> Option<String> {
  value.and_then(|s| {
    let trimmed = s.trim();
    if trimmed.is_empty() { None } else { Some(s) }
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::{SystemTime, UNIX_EPOCH};

  fn temp_dir() -> PathBuf {
    let dir = env::temp_dir().join(format!(
      "duckling_app_conn_{}_{}",
      std::process::id(),
      SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
  }

  #[test]
  fn parses_plugin_store_connections_and_vault_secrets() {
    let dir = temp_dir();
    let db = dir.join("demo.db");
    fs::write(&db, b"").unwrap();
    let store = serde_json::json!({
      "connections": {
        "state": {
          "dbList": [{
            "id": "conn_1",
            "dialect": "sqlite",
            "displayName": "Demo DB",
            "config": { "dialect": "sqlite", "path": db }
          }]
        },
        "version": 0
      }
    });
    fs::write(dir.join("connections.json"), store.to_string()).unwrap();
    fs::create_dir_all(dir.join("connection-secrets")).unwrap();
    fs::write(
      dir.join("connection-secrets").join("conn_1.json"),
      r#"{"password":"secret"}"#,
    )
    .unwrap();

    let list = list_app_connections_in(&dir).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "conn_1");
    assert_eq!(list[0].name, "Demo DB");
    assert_eq!(list[0].flags.dialect.as_deref(), Some("sqlite"));
    assert_eq!(list[0].flags.password.as_deref(), Some("secret"));

    let by_name = find_app_connection_in(&dir, "Demo DB").unwrap().unwrap();
    assert_eq!(by_name.id, "conn_1");
    let _ = fs::remove_dir_all(dir);
  }
}
