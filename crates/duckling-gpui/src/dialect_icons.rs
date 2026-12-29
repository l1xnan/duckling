use gpui_kit::component::{Icon, IconName, Sizable as _, Size};

const DUCKDB: &[u8] = include_bytes!("../assets/dialects/duckdb.svg");
const SQLITE: &[u8] = include_bytes!("../assets/dialects/sqlite.svg");
const MYSQL: &[u8] = include_bytes!("../assets/dialects/mysql.svg");
const MARIADB: &[u8] = include_bytes!("../assets/dialects/mariadb.svg");
const TIDB: &[u8] = include_bytes!("../assets/dialects/tidb.svg");
const POSTGRES: &[u8] = include_bytes!("../assets/dialects/postgres.svg");
const COCKROACHDB: &[u8] = include_bytes!("../assets/dialects/cockroachdb.svg");
const CLICKHOUSE: &[u8] = include_bytes!("../assets/dialects/clickhouse.svg");
const QUACK: &[u8] = include_bytes!("../assets/dialects/quack.svg");

pub fn dialect_icon_bytes(dialect: &str) -> Option<&'static [u8]> {
  match dialect.trim().to_ascii_lowercase().as_str() {
    "duckdb" => Some(DUCKDB),
    "sqlite" => Some(SQLITE),
    "mysql" => Some(MYSQL),
    "mariadb" => Some(MARIADB),
    "tidb" => Some(TIDB),
    "postgres" => Some(POSTGRES),
    "cockroachdb" => Some(COCKROACHDB),
    "clickhouse" => Some(CLICKHOUSE),
    "quack" => Some(QUACK),
    _ => None,
  }
}

pub fn connection_icon(dialect: &str) -> Icon {
  let dialect = dialect.trim().to_ascii_lowercase();
  if dialect == "folder" {
    return Icon::new(IconName::Folder).with_size(Size::Small);
  }
  if let Some(bytes) = dialect_icon_bytes(&dialect) {
    return Icon::default().data(bytes).with_size(Size::Small);
  }
  if dialect == "file" {
    return Icon::new(IconName::File).with_size(Size::Small);
  }
  Icon::new(IconName::HardDrive).with_size(Size::Small)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn known_dialects_have_brand_svgs() {
    for dialect in [
      "duckdb",
      "sqlite",
      "mysql",
      "mariadb",
      "tidb",
      "postgres",
      "cockroachdb",
      "clickhouse",
      "quack",
    ] {
      let bytes = dialect_icon_bytes(dialect).expect(dialect);
      assert!(bytes.starts_with(b"<svg"), "{dialect}");
    }
  }

  #[test]
  fn folder_and_file_use_bundled_icons() {
    assert!(dialect_icon_bytes("folder").is_none());
    assert!(dialect_icon_bytes("file").is_none());
    let _ = connection_icon("folder");
    let _ = connection_icon("file");
  }
}