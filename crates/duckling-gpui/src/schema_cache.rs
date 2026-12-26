use std::collections::HashMap;
use std::fs;
use std::path::Path;

use connector::utils::TreeNode;
use serde::{Deserialize, Serialize};

use crate::persist::{atomic_write, now_ms, SavedConnection};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedTreeNode {
  pub name: String,
  pub path: String,
  pub node_type: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub schema: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub size: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub comment: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub children: Option<Vec<CachedTreeNode>>,
}

impl CachedTreeNode {
  pub fn from_tree(node: &TreeNode) -> Self {
    Self {
      name: node.name.clone(),
      path: node.path.clone(),
      node_type: node.node_type.clone(),
      schema: node.schema.clone(),
      size: node.size,
      comment: node.comment.clone(),
      children: node
        .children
        .as_ref()
        .map(|children| children.iter().map(Self::from_tree).collect()),
    }
  }

  pub fn to_tree(&self) -> TreeNode {
    TreeNode {
      name: self.name.clone(),
      path: self.path.clone(),
      node_type: self.node_type.clone(),
      schema: self.schema.clone(),
      size: self.size,
      comment: self.comment.clone(),
      children: self
        .children
        .as_ref()
        .map(|children| children.iter().map(Self::to_tree).collect()),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaCacheEntry {
  pub fingerprint: String,
  pub cached_at: u64,
  pub tree: CachedTreeNode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SchemaCacheFile {
  #[serde(default)]
  pub entries: HashMap<String, SchemaCacheEntry>,
}

pub fn cache_path(dir: &Path) -> std::path::PathBuf {
  dir.join("schema-cache.json")
}

pub fn connection_fingerprint(conn: &SavedConnection) -> String {
  let payload = conn.payload();
  format!(
    "{}|{}|{}|{}|{}|{}|{}",
    conn.dialect,
    payload.path.unwrap_or_default(),
    payload.host.unwrap_or_default(),
    payload.port.unwrap_or_default(),
    payload.database.unwrap_or_default(),
    payload.uri.unwrap_or_default(),
    payload.glob.unwrap_or_default(),
  )
}

pub fn load_schema_cache(dir: &Path) -> SchemaCacheFile {
  fs::read_to_string(cache_path(dir))
    .ok()
    .and_then(|text| serde_json::from_str(&text).ok())
    .unwrap_or_default()
}

pub fn save_schema_cache(dir: &Path, cache: &SchemaCacheFile) -> Result<(), String> {
  let text = serde_json::to_string_pretty(cache).map_err(|err| err.to_string())?;
  if let Some(parent) = cache_path(dir).parent() {
    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
  }
  atomic_write(&cache_path(dir), text.as_bytes())
}

pub fn trees_for_connections(
  cache: &SchemaCacheFile,
  connections: &[SavedConnection],
) -> HashMap<String, TreeNode> {
  let mut out = HashMap::new();
  for conn in connections {
    let Some(entry) = cache.entries.get(&conn.id) else {
      continue;
    };
    if entry.fingerprint != connection_fingerprint(conn) {
      continue;
    }
    out.insert(conn.id.clone(), entry.tree.to_tree());
  }
  out
}

pub fn upsert_tree(cache: &mut SchemaCacheFile, conn: &SavedConnection, tree: &TreeNode) {
  cache.entries.insert(
    conn.id.clone(),
    SchemaCacheEntry {
      fingerprint: connection_fingerprint(conn),
      cached_at: now_ms(),
      tree: CachedTreeNode::from_tree(tree),
    },
  );
}

pub fn invalidate_connection(cache: &mut SchemaCacheFile, conn_id: &str) -> bool {
  cache.entries.remove(conn_id).is_some()
}

pub fn retain_connections(cache: &mut SchemaCacheFile, connections: &[SavedConnection]) {
  let ids: std::collections::HashSet<&str> = connections.iter().map(|conn| conn.id.as_str()).collect();
  cache.entries.retain(|id, entry| {
    ids.contains(id.as_str())
      && connections
        .iter()
        .find(|conn| conn.id == *id)
        .map(|conn| entry.fingerprint == connection_fingerprint(conn))
        .unwrap_or(false)
  });
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  fn conn(id: &str, path: &str) -> SavedConnection {
    SavedConnection {
      id: id.into(),
      display_name: id.into(),
      dialect: "duckdb".into(),
      config: Some(json!({ "path": path })),
    }
  }

  fn tree(name: &str) -> TreeNode {
    TreeNode {
      name: name.into(),
      path: name.into(),
      node_type: "root".into(),
      schema: None,
      size: None,
      comment: None,
      children: Some(vec![TreeNode {
        name: "orders".into(),
        path: "orders".into(),
        node_type: "table".into(),
        schema: None,
        size: None,
        comment: None,
        children: None,
      }]),
    }
  }

  #[test]
  fn cache_round_trip_and_fingerprint_invalidation() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-schema-cache-{}", crate::persist::new_id()));
    fs::create_dir_all(&dir).unwrap();
    let connection = conn("c1", "a.duckdb");
    let mut cache = SchemaCacheFile::default();
    upsert_tree(&mut cache, &connection, &tree("root"));
    save_schema_cache(&dir, &cache).unwrap();

    let loaded = load_schema_cache(&dir);
    let trees = trees_for_connections(&loaded, &[connection.clone()]);
    assert_eq!(trees["c1"].children.as_ref().unwrap()[0].name, "orders");

    let moved = conn("c1", "b.duckdb");
    assert!(trees_for_connections(&loaded, &[moved.clone()]).is_empty());

    let mut stale = loaded;
    retain_connections(&mut stale, &[moved]);
    assert!(stale.entries.is_empty());

    let mut again = cache;
    assert!(invalidate_connection(&mut again, "c1"));
    assert!(again.entries.is_empty());
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn missing_or_corrupt_cache_loads_empty() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-schema-cache-bad-{}", crate::persist::new_id()));
    fs::create_dir_all(&dir).unwrap();
    assert!(load_schema_cache(&dir).entries.is_empty());
    fs::write(cache_path(&dir), "{not json").unwrap();
    assert!(load_schema_cache(&dir).entries.is_empty());
    let _ = fs::remove_dir_all(&dir);
  }
}
