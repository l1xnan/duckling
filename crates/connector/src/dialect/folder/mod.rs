use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

use arrow::array::{Array, StringArray};
use async_trait::async_trait;
use glob::glob;

use crate::dialect::Connection;
use crate::dialect::duckdb::duckdb_sync;
use crate::dialect::file_list;
use crate::utils::{FunctionMeta, Metadata, RawArrowData, TreeNode};

#[derive(Debug, Default, Clone)]
pub struct FolderConnection {
  pub path: String,
  pub cwd: Option<String>,
}

#[async_trait]
impl Connection for FolderConnection {
  async fn get_db(&self) -> anyhow::Result<TreeNode> {
    let path = self.path.clone();
    crate::dialect::run_blocking(move || {
      directory_tree(&path).ok_or_else(|| anyhow::anyhow!("null"))
    })
    .await
  }

  async fn list_databases(&self) -> anyhow::Result<Vec<String>> {
    // Folder connection has no database concept; return empty.
    Ok(vec![])
  }

  fn dialect(&self) -> &'static str {
    "folder"
  }

  async fn query(&self, sql: &str, _limit: usize, _offset: usize) -> anyhow::Result<RawArrowData> {
    let path = self.path.clone();
    let sql = sql.to_string();
    crate::dialect::run_blocking(move || {
      let conn = duckdb::Connection::open_in_memory()?;
      conn.execute(&format!("SET file_search_path='{path}'"), [])?;
      duckdb_sync::query(&conn, &sql)
    })
    .await
  }

  async fn query_count(&self, sql: &str) -> anyhow::Result<usize> {
    let path = self.path.clone();
    let sql = sql.to_string();
    crate::dialect::run_blocking(move || {
      let conn = duckdb::Connection::open_in_memory()?;
      conn.execute(&format!("SET file_search_path='{path}'"), [])?;
      let total = conn.query_row(&sql, [], |row| row.get::<_, i64>(0))? as usize;
      Ok(total)
    })
    .await
  }

  async fn all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    let this = self.clone();
    crate::dialect::run_blocking(move || this._all_columns()).await
  }

  async fn functions(&self) -> anyhow::Result<Vec<FunctionMeta>> {
    let path = self.path.clone();
    crate::dialect::run_blocking(move || {
      let conn = duckdb::Connection::open_in_memory()?;
      conn.execute(&format!("SET file_search_path='{path}'"), [])?;
      duckdb_sync::list_functions(&conn)
    })
    .await
  }

  async fn show_column(&self, _schema: Option<&str>, table: &str) -> anyhow::Result<RawArrowData> {
    // read_xxx() 函数表达式 → 直接透传
    if crate::dialect::duckdb::is_file_function(table) {
      let sql = format!("DESCRIBE SELECT * FROM {table}");
      log::info!("show columns: {}", &sql);
      return self.query(&sql, 0, 0).await;
    }

    let path = Path::new(table);
    let ext = path_extension_lower(path);
    let sql = if path.is_dir() {
      let mut tmp = vec![];
      let pattern = format!("{table}/**/*.parquet");
      if exist_glob(&pattern) {
        tmp.push(format!("SELECT '*.parquet' as file_type, * FROM (DESCRIBE select * FROM read_parquet('{pattern}', union_by_name = true))"));
      }

      let pattern = format!("{table}/**/*.csv");
      if exist_glob(&pattern) {
        tmp.push(format!("SELECT '*.csv' as file_type, * FROM (DESCRIBE select * FROM read_csv('{pattern}', union_by_name = true))"));
      }

      let pattern = format!("{table}/**/*.tsv");
      if exist_glob(&pattern) {
        tmp.push(format!("SELECT '*.tsv' as file_type, * FROM (DESCRIBE select * FROM read_csv('{pattern}', union_by_name = true, delim = '\t'))"));
      }

      tmp.join("\n union all \n")
    } else if ext == "parquet" {
      format!("DESCRIBE select * from read_parquet('{table}')")
    } else if ext == "csv" {
      format!("DESCRIBE select * from read_csv('{table}', union_by_name=true)")
    } else if ext == "tsv" {
      format!("DESCRIBE select * from read_csv('{table}', union_by_name=true, delim='\t')")
    } else if ext == "xlsx" {
      format!("DESCRIBE select * from read_xlsx('{table}', ignore_errors=true)")
    } else if ext == "json" || ext == "jsonl" {
      format!("DESCRIBE select * from read_json('{table}', union_by_name=true)")
    } else {
      String::new()
    };
    log::info!("show columns: {}", &sql);
    self.query(&sql, 0, 0).await
  }

  /// A folder connection is a filesystem directory: it has no schema, and its
  /// "tables" are the readable files below it.
  async fn list_files(&self, path: &str) -> anyhow::Result<RawArrowData> {
    let dir = path.to_string();
    crate::dialect::run_blocking(move || file_list::file_list(&dir)).await
  }

  async fn drop_table(&self, _schema: Option<&str>, table: &str) -> anyhow::Result<String> {
    let path = resolve_folder_drop_path(&self.path, table)?;
    if path.is_dir() {
      fs::remove_dir_all(&path)?;
    } else {
      fs::remove_file(&path)?;
    }
    Ok(String::new())
  }
  async fn table_row_count(&self, table: &str, r#where: &str) -> anyhow::Result<usize> {
    let path = self.path.clone();
    let sql = self._table_count_sql(table, r#where);
    crate::dialect::run_blocking(move || {
      let conn = duckdb::Connection::open_in_memory()?;
      conn.execute(&format!("SET file_search_path='{path}'"), [])?;
      let total = conn.query_row(&sql, [], |row| row.get::<_, u32>(0))?;
      Ok(total.to_string().parse()?)
    })
    .await
  }

  fn normalize(&self, name: &str) -> String {
    name.to_string()
  }

  async fn export(
    &self,
    sql: &str,
    file: &str,
    format: &str,
    options: &crate::utils::ExportOptions,
    cancel: Option<&crate::cancel::CancelToken>,
  ) -> anyhow::Result<()> {
    if let Some(t) = cancel {
      t.check()?;
    }
    let path = self.path.clone();
    let sql = sql.to_string();
    let file = file.to_string();
    let format = format.to_string();
    let options = options.clone();
    crate::dialect::run_blocking(move || {
      let conn = duckdb::Connection::open_in_memory()?;
      conn.execute(&format!("SET file_search_path='{path}'"), [])?;
      duckdb_sync::export(&conn, &sql, &file, &format, &options)
    })
    .await
  }

  #[allow(clippy::unused_async)]
  async fn find(&self, value: &str, table: &str) -> anyhow::Result<RawArrowData> {
    let path = Path::new(table);

    let ext = path_extension_lower(path);
    let sql = if path.is_dir() {
      let mut tmp = vec![];
      let pattern = format!("{table}/**/*.parquet");
      if exist_glob(&pattern) {
        tmp.push(format!(
          "select * FROM read_parquet('{pattern}', union_by_name=true, filename=true)"
        ));
      }

      let pattern = format!("{table}/**/*.csv");
      if exist_glob(&pattern) {
        tmp.push(format!(
          "select * FROM read_csv('{pattern}', union_by_name=true, filename=true)"
        ));
      }

      let pattern = format!("{table}/**/*.tsv");
      if exist_glob(&pattern) {
        tmp.push(format!(
          "select * FROM read_csv('{pattern}', union_by_name=true, filename=true, delim='\t')"
        ));
      }

      tmp.join("\n union all \n")
    } else if ext == "parquet" {
      format!("select * from read_parquet('{table}', union_by_name=true, filename=true)")
    } else if ext == "csv" {
      format!("select * from read_csv('{table}', union_by_name=true, filename=true)")
    } else if ext == "tsv" {
      format!("select * from read_csv('{table}', union_by_name=true, filename=true, delim='\t')")
    } else if ext == "xlsx" {
      format!("select * from read_xlsx('{table}', ignore_errors=true)")
    } else if ext == "json" || ext == "jsonl" {
      format!("select * from read_json('{table}', union_by_name=true, filename=true)")
    } else {
      String::new()
    };

    if sql.is_empty() {
      return Err(anyhow::anyhow!("file does not exist"));
    }
    log::info!("show columns: {}", &sql);

    let describe = format!("SELECT * FROM (DESCRIBE {sql})");
    let res = self.query(&describe, 0, 0).await;

    let mut likes = vec![];
    if let Ok(r) = res
      && let Some(col) = r.batch.column_by_name("column_name")
      && let Some(arr) = col.as_any().downcast_ref::<StringArray>()
    {
      for c in arr.into_iter().flatten() {
        let like = format!(
          "select filename, '{c}' as col from ({sql}) where CAST(\"{c}\" AS VARCHAR) like '%{value}%'"
        );
        likes.push(like);
      }
    }
    let detail = likes.join("\n union all \n");
    let sql = format!("select filename, col, count(*) as count from ({detail}) group by all");
    log::info!("{}", sql);
    self.query(&sql, 0, 0).await
  }
}

impl FolderConnection {
  #[allow(dead_code)]
  fn new(path: &str) -> Self {
    Self {
      path: String::from(path),
      cwd: None,
    }
  }

  fn _all_columns(&self) -> anyhow::Result<Vec<Metadata>> {
    // 遍历目录并过滤文件
    let files: Vec<_> = WalkDir::new(self.path.clone())
      .into_iter()
      .filter_map(|e| e.ok()) // 过滤无效路径[7](@ref)
      .filter(|entry| {
        let path = entry.path();
        // 排除目录，仅保留文件
        path.is_file()
          && path // 提取扩展名并匹配目标类型
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| file_list::READABLE_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
            .unwrap_or(false)
      })
      .collect();

    let mut data = vec![];
    for file in files {
      let path = file
        .path()
        .strip_prefix(&self.path)?
        .display()
        .to_string()
        .replace('\\', "/");
      data.push(Metadata {
        database: String::new(),
        schema: None,
        table: format!("./{}", path),
        columns: vec![],
      });
    }
    Ok(data)
  }
}

/// Build a directory tree that only includes `.sql` files and folders that contain them.
pub fn sql_directory_tree<P: AsRef<Path>>(path: P) -> Option<TreeNode> {
  let path = path.as_ref();
  let name = path
    .file_name()
    .unwrap_or_default()
    .to_string_lossy()
    .to_string();
  let display_path = path.display().to_string().replace('\\', "/");

  if path.is_file() {
    let is_sql = path
      .extension()
      .map(|ext| ext.eq_ignore_ascii_case("sql"))
      .unwrap_or(false);
    if !is_sql {
      return None;
    }
    return Some(TreeNode {
      name,
      path: display_path,
      schema: None,
      children: None,
      node_type: "sql".to_string(),
      size: path.metadata().ok().map(|m| m.len()),
      comment: None,
    });
  }

  if !path.is_dir() {
    return None;
  }

  let mut child_nodes = Vec::new();
  if let Ok(entries) = fs::read_dir(path) {
    for entry in entries.flatten() {
      if let Some(child_node) = sql_directory_tree(entry.path()) {
        child_nodes.push(child_node);
      }
    }
  }

  child_nodes.sort_by(|a, b| {
    (a.node_type == "path")
      .cmp(&(b.node_type == "path"))
      .reverse()
      .then(a.name.cmp(&b.name))
  });

  Some(TreeNode {
    name: if name.is_empty() {
      display_path.clone()
    } else {
      name
    },
    path: display_path,
    schema: None,
    children: Some(child_nodes),
    node_type: "path".to_string(),
    size: None,
    comment: None,
  })
}

pub fn directory_tree<P: AsRef<Path>>(path: P) -> Option<TreeNode> {
  let path = path.as_ref();
  let is_dir = path.is_dir();
  let name = path
    .file_name()
    .unwrap_or_default()
    .to_string_lossy()
    .to_string();

  let mut node_type = String::from("path");
  let mut size = None;

  if !is_dir {
    size = path.metadata().ok().map(|m| m.len());

    if path.extension().is_some() {
      let file_ext = path_extension_lower(path);
      if !file_list::READABLE_EXTENSIONS.contains(&file_ext.as_str()) {
        return None;
      }

      if name.starts_with("~$") && file_ext == "xlsx" {
        return None;
      }

      node_type = file_ext;
    }
  };

  let mut children = None;

  if is_dir {
    if let Ok(entries) = fs::read_dir(path) {
      let mut child_nodes = Vec::new();
      for entry in entries.flatten() {
        let child_path = entry.path();
        if let Some(child_node) = directory_tree(&child_path) {
          child_nodes.push(child_node);
        }
      }

      child_nodes.sort_by(|a, b| {
        (a.node_type == "path")
          .cmp(&(b.node_type == "path"))
          .reverse()
          .then(a.name.cmp(&b.name))
      });

      children = Some(child_nodes);
    }
  }

  Some(TreeNode {
    name,
    path: path.display().to_string().replace('\\', "/"),
    schema: None,
    children,
    node_type,
    size,
    comment: None,
  })
}

fn normalize_lexically(path: &Path) -> PathBuf {
  let mut out = PathBuf::new();
  for component in path.components() {
    match component {
      Component::CurDir => {}
      Component::ParentDir => {
        let _ = out.pop();
      }
      other => out.push(other.as_os_str()),
    }
  }
  out
}

pub fn resolve_folder_drop_path(root: &str, table: &str) -> anyhow::Result<PathBuf> {
  let root = root.trim();
  let table = table.trim();
  if root.is_empty() {
    anyhow::bail!("folder connection has no path");
  }
  if table.is_empty() {
    anyhow::bail!("table path is empty");
  }
  let root_path = normalize_lexically(Path::new(root));
  let raw = Path::new(table);
  let joined = if raw.is_absolute() {
    raw.to_path_buf()
  } else {
    let stripped = table
      .strip_prefix("./")
      .or_else(|| table.strip_prefix(".\\"))
      .unwrap_or(table);
    root_path.join(stripped)
  };
  let target = normalize_lexically(&joined);
  if target == root_path {
    anyhow::bail!("cannot drop the folder root");
  }
  if !target.starts_with(&root_path) {
    anyhow::bail!("path is outside the folder connection");
  }
  Ok(target)
}

fn path_extension_lower(path: &Path) -> String {
  path
    .extension()
    .and_then(|ext| ext.to_str())
    .unwrap_or("")
    .to_ascii_lowercase()
}

fn exist_glob(pattern: &str) -> bool {
  if let Ok(ref mut items) = glob(pattern)
    && let Some(Ok(_)) = items.next()
  {
    return true;
  }
  false
}

#[cfg(test)]
mod drop_path_tests {
  use super::resolve_folder_drop_path;
  use std::path::PathBuf;

  #[test]
  fn keeps_paths_inside_the_folder_root() {
    let path = resolve_folder_drop_path("/data/sales", "/data/sales/a.csv").unwrap();
    assert_eq!(path, PathBuf::from("/data/sales/a.csv"));
  }

  #[test]
  fn rejects_parent_escape_and_root() {
    assert!(resolve_folder_drop_path("/data/sales", "/data/secret.csv").is_err());
    assert!(resolve_folder_drop_path("/data/sales", "../secret.csv").is_err());
    assert!(resolve_folder_drop_path("/data/sales", "/data/sales").is_err());
  }
}

#[test]
fn directory_tree_lists_uppercase_data_files() {
  let dir = std::env::temp_dir().join(format!("duckling-folder-case-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(dir.join("UPPER.CSV"), "id\n1\n").unwrap();
  std::fs::write(dir.join("notes.JSON"), "[]").unwrap();
  std::fs::write(dir.join("skip.TXT"), "no").unwrap();
  let tree = directory_tree(&dir).unwrap();
  let children = tree.children.unwrap();
  let mut names: Vec<_> = children.iter().map(|node| (node.name.clone(), node.node_type.clone())).collect();
  names.sort();
  assert_eq!(
    names,
    vec![
      ("UPPER.CSV".into(), "csv".into()),
      ("notes.JSON".into(), "json".into()),
    ]
  );
  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "requires local parquet-testing fixtures"]
async fn test_table() {
  use arrow::util::pretty::print_batches;
  let _d = FolderConnection::new(r"D:\Code\duckdb\data\parquet-testing");
  let res = _d
    .find("123", r"D:/Code/duckdb/data/parquet-testing/decimal")
    .await
    .unwrap();
  let _ = print_batches(&[res.batch]);
}
