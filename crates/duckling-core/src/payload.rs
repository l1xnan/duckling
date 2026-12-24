use serde::{Deserialize, Serialize};

use connector::ConnectionConfig;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct DialectPayload {
  #[serde(default, alias = "connectionId")]
  pub connection_id: Option<String>,
  #[serde(default)]
  pub dialect: String,
  pub path: Option<String>,
  pub username: Option<String>,
  pub password: Option<String>,
  pub host: Option<String>,
  pub port: Option<String>,
  pub database: Option<String>,
  pub cwd: Option<String>,
  pub uri: Option<String>,
  pub token: Option<String>,
  #[serde(default, alias = "disableSsl")]
  pub disable_ssl: Option<bool>,
  #[serde(default)]
  pub glob: Option<String>,
  #[serde(default, alias = "sslMode")]
  pub ssl_mode: Option<String>,
  #[serde(default, alias = "sshEnabled")]
  pub ssh_enabled: Option<bool>,
  #[serde(default, alias = "sshHost")]
  pub ssh_host: Option<String>,
  #[serde(default, alias = "sshPort")]
  pub ssh_port: Option<String>,
  #[serde(default, alias = "sshUsername")]
  pub ssh_username: Option<String>,
  #[serde(default, alias = "sshPassword")]
  pub ssh_password: Option<String>,
  #[serde(default, alias = "sshPrivateKeyPath")]
  pub ssh_private_key_path: Option<String>,
  #[serde(default, alias = "sshPassphrase")]
  pub ssh_passphrase: Option<String>,
  #[serde(default, alias = "sshHostKeyPolicy")]
  pub ssh_host_key_policy: Option<String>,
}

pub fn payload_to_config(payload: DialectPayload) -> ConnectionConfig {
  ConnectionConfig {
    dialect: payload.dialect,
    path: payload.path,
    username: payload.username,
    password: payload.password,
    host: payload.host,
    port: payload.port,
    database: payload.database,
    cwd: payload.cwd,
    uri: payload.uri,
    token: payload.token,
    disable_ssl: payload.disable_ssl,
    glob: payload.glob,
    ssl_mode: payload.ssl_mode,
    ssh: None,
  }
  .with_ssh_ex(
    payload.ssh_enabled,
    payload.ssh_host,
    payload.ssh_port,
    payload.ssh_username,
    payload.ssh_password,
    payload.ssh_private_key_path,
    payload.ssh_passphrase,
    payload.ssh_host_key_policy,
  )
}

pub fn get_ast_dialect(dialect: &str) -> Box<dyn sqlparser::dialect::Dialect> {
  connector::dialect::ast::convert_dialect(dialect)
}

#[allow(clippy::too_many_arguments)]
pub fn build_ssh_config(
  ssh_enabled: Option<bool>,
  ssh_host: Option<String>,
  ssh_port: Option<String>,
  ssh_username: Option<String>,
  ssh_password: Option<String>,
  ssh_private_key_path: Option<String>,
  ssh_passphrase: Option<String>,
) -> Option<connector::ssh_tunnel::DbSshConfig> {
  build_ssh_config_ex(
    ssh_enabled,
    ssh_host,
    ssh_port,
    ssh_username,
    ssh_password,
    ssh_private_key_path,
    ssh_passphrase,
    None,
  )
}

#[allow(clippy::too_many_arguments)]
pub fn build_ssh_config_ex(
  ssh_enabled: Option<bool>,
  ssh_host: Option<String>,
  ssh_port: Option<String>,
  ssh_username: Option<String>,
  ssh_password: Option<String>,
  ssh_private_key_path: Option<String>,
  ssh_passphrase: Option<String>,
  ssh_host_key_policy: Option<String>,
) -> Option<connector::ssh_tunnel::DbSshConfig> {
  ConnectionConfig::default()
    .with_ssh_ex(
      ssh_enabled,
      ssh_host,
      ssh_port,
      ssh_username,
      ssh_password,
      ssh_private_key_path,
      ssh_passphrase,
      ssh_host_key_policy,
    )
    .ssh
}
