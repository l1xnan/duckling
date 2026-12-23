use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conn::ConnFlags;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
  #[serde(flatten)]
  pub conn: ConnFlags,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfileStore {
  #[serde(default)]
  pub default: Option<String>,
  #[serde(default)]
  pub connections: BTreeMap<String, Profile>,
}

pub fn default_config_path() -> PathBuf {
  if let Ok(p) = env::var("DUCKLING_CLI_CONFIG")
    && !p.trim().is_empty()
  {
    return PathBuf::from(p);
  }
  if let Ok(home) = env::var("DUCKLING_CLI_HOME")
    && !home.trim().is_empty()
  {
    return PathBuf::from(home).join("cli-connections.json");
  }
  if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
    && !xdg.trim().is_empty()
  {
    return PathBuf::from(xdg)
      .join("duckling")
      .join("cli-connections.json");
  }
  if let Ok(appdata) = env::var("APPDATA")
    && !appdata.trim().is_empty()
  {
    return PathBuf::from(appdata)
      .join("com.duckling.dev")
      .join("cli-connections.json");
  }
  let home = env::var("HOME").unwrap_or_else(|_| ".".into());
  PathBuf::from(home)
    .join(".config")
    .join("duckling")
    .join("cli-connections.json")
}

pub fn load_store(path: &Path) -> anyhow::Result<ProfileStore> {
  if !path.exists() {
    return Ok(ProfileStore::default());
  }
  let raw = fs::read_to_string(path)?;
  if raw.trim().is_empty() {
    return Ok(ProfileStore::default());
  }
  Ok(serde_json::from_str(&raw)?)
}

pub fn save_store(path: &Path, store: &ProfileStore) -> anyhow::Result<()> {
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent)?;
  }
  let raw = serde_json::to_string_pretty(store)?;
  fs::write(path, raw)?;
  Ok(())
}

pub fn interpolate_env(value: &str) -> String {
  let mut out = String::new();
  let mut rest = value;
  while let Some(start) = rest.find("${") {
    out.push_str(&rest[..start]);
    rest = &rest[start + 2..];
    if let Some(end) = rest.find('}') {
      let key = &rest[..end];
      out.push_str(&env::var(key).unwrap_or_default());
      rest = &rest[end + 1..];
    } else {
      out.push_str("${");
      break;
    }
  }
  out.push_str(rest);
  out
}

pub fn interpolate_flags(flags: &ConnFlags) -> ConnFlags {
  let mut next = flags.clone();
  next.url = next.url.as_deref().map(interpolate_env);
  next.path = next.path.as_deref().map(interpolate_env);
  next.host = next.host.as_deref().map(interpolate_env);
  next.port = next.port.as_deref().map(interpolate_env);
  next.database = next.database.as_deref().map(interpolate_env);
  next.username = next.username.as_deref().map(interpolate_env);
  next.password = next.password.as_deref().map(interpolate_env);
  next.uri = next.uri.as_deref().map(interpolate_env);
  next.token = next.token.as_deref().map(interpolate_env);
  next.cwd = next.cwd.as_deref().map(interpolate_env);
  next.glob = next.glob.as_deref().map(interpolate_env);
  next.ssl_mode = next.ssl_mode.as_deref().map(interpolate_env);
  next.ssh_host = next.ssh_host.as_deref().map(interpolate_env);
  next.ssh_port = next.ssh_port.as_deref().map(interpolate_env);
  next.ssh_username = next.ssh_username.as_deref().map(interpolate_env);
  next.ssh_password = next.ssh_password.as_deref().map(interpolate_env);
  next.ssh_private_key_path = next.ssh_private_key_path.as_deref().map(interpolate_env);
  next.ssh_passphrase = next.ssh_passphrase.as_deref().map(interpolate_env);
  next
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn interpolates_env_placeholders() {
    unsafe { env::set_var("DUCKLING_TEST_PW", "s3cret") };
    assert_eq!(interpolate_env("pw=${DUCKLING_TEST_PW}"), "pw=s3cret");
  }
}
