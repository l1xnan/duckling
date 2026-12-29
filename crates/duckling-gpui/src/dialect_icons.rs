use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::{Icon, IconName, Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, IntoElement};

pub const DIALECTS: &[&str] = &[
  "duckdb",
  "sqlite",
  "mysql",
  "mariadb",
  "tidb",
  "postgres",
  "cockroachdb",
  "clickhouse",
  "folder",
  "file",
  "quack",
];

fn small_asset(name: AssetIcon) -> Icon {
  Icon::new(name).with_size(Size::Small)
}

fn small_lucide(name: IconName) -> Icon {
  Icon::new(name).with_size(Size::Small)
}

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
  small_lucide(IconName::HardDrive)
}

pub fn tree_type_icon(node_type: &str, path: &str, folder_expanded: bool) -> Icon {
  let node_type = node_type.trim().to_ascii_lowercase();
  if let Some(bytes) = dialect_icon_bytes(&node_type) {
    return Icon::default().data(bytes).with_size(Size::Small);
  }
  match node_type.as_str() {
    "path" => {
      if folder_expanded {
        small_asset(AssetIcon::FolderOpen)
      } else {
        small_asset(AssetIcon::FolderClosed)
      }
    }
    "folder" => small_lucide(IconName::Folder),
    "root" => small_asset(AssetIcon::Database),
    "database" => small_asset(AssetIcon::Database),
    "schema" => small_asset(AssetIcon::Layers),
    "table" => small_asset(AssetIcon::Table),
    "view" => small_asset(AssetIcon::ScanEye),
    "csv" | "tsv" => small_asset(AssetIcon::FileSpreadsheet),
    "parquet" => small_asset(AssetIcon::FileType),
    "xlsx" => small_asset(AssetIcon::FileSpreadsheet),
    "json" | "jsonl" | "ndjson" => small_asset(AssetIcon::FileTypeCorner),
    "file" => small_lucide(IconName::File),
    _ if path_is_data_extension(path, "csv") || path_is_data_extension(path, "tsv") => {
      small_asset(AssetIcon::FileSpreadsheet)
    }
    _ if path_is_data_extension(path, "parquet") => small_asset(AssetIcon::FileType),
    _ if path_is_data_extension(path, "xlsx") => small_asset(AssetIcon::FileSpreadsheet),
    _ if matches_path_ext(path, &["json", "jsonl", "ndjson"]) => {
      small_asset(AssetIcon::FileTypeCorner)
    }
    _ => small_lucide(IconName::Inbox),
  }
}

fn path_is_data_extension(path: &str, ext: &str) -> bool {
  std::path::Path::new(path)
    .extension()
    .and_then(|e| e.to_str())
    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn matches_path_ext(path: &str, exts: &[&str]) -> bool {
  std::path::Path::new(path)
    .extension()
    .and_then(|e| e.to_str())
    .is_some_and(|e| exts.iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}

pub fn tree_type_icon_element(node_type: &str, path: &str, folder_expanded: bool) -> AnyElement {
  tree_type_icon(node_type, path, folder_expanded).into_any_element()
}

pub fn panel_database_icon() -> Icon {
  small_asset(AssetIcon::Database)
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
  fn tree_types_map_to_icons() {
    let _ = tree_type_icon("schema", "", false);
    let _ = tree_type_icon("view", "app.users", false);
    let _ = tree_type_icon("csv", "/a.csv", false);
  }

  #[test]
  fn folder_and_file_use_bundled_icons() {
    assert!(dialect_icon_bytes("folder").is_none());
    assert!(dialect_icon_bytes("file").is_none());
    let _ = connection_icon("folder");
    let _ = connection_icon("file");
  }
}