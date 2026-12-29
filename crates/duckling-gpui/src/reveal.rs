use connector::utils::TreeNode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevealNode {
  pub conn_id: String,
  pub node_id: String,
  pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevealTarget {
  pub conn_id: String,
  pub node_id: String,
}

pub fn normalize_db_path(path: &str) -> String {
  let without_unc = path
    .strip_prefix(r"\\?\")
    .or_else(|| path.strip_prefix("//?/"))
    .unwrap_or(path);
  let normalized = without_unc.replace('\\', "/");
  if normalized.len() > 1 {
    normalized.trim_end_matches('/').to_string()
  } else {
    normalized
  }
}

pub const EXPLORER_ID_TYPE_SUFFIX: &str = "!~!";

pub fn explorer_node_id(conn_id: &str, node: &TreeNode) -> String {
  let base = if matches!(node.node_type.as_str(), "table" | "view" | "file")
    || is_file_node_type(&node.node_type)
  {
    format!("table:{conn_id}:{}", node.path)
  } else {
    format!("node:{conn_id}:{}", node.path)
  };
  format!("{base}{}{}", EXPLORER_ID_TYPE_SUFFIX, node.node_type)
}

pub fn strip_explorer_id_type(id: &str) -> &str {
  id.split_once(EXPLORER_ID_TYPE_SUFFIX)
    .map(|(head, _)| head)
    .unwrap_or(id)
}

pub fn explorer_id_node_type(id: &str) -> Option<&str> {
  id.split_once(EXPLORER_ID_TYPE_SUFFIX).map(|(_, kind)| kind)
}

pub fn parse_table_explorer_id(id: &str) -> Option<(String, String)> {
  let id = strip_explorer_id_type(id);
  let rest = id.strip_prefix("table:")?;
  let (conn_id, path) = rest.split_once(':')?;
  Some((conn_id.to_string(), path.to_string()))
}

pub fn parse_node_explorer_id(id: &str) -> Option<(String, String)> {
  let id = strip_explorer_id_type(id);
  let rest = id.strip_prefix("node:")?;
  let (conn_id, path) = rest.split_once(':')?;
  Some((conn_id.to_string(), path.to_string()))
}

pub fn explorer_connection_id(id: &str) -> Option<String> {
  if let Some(conn_id) = id.strip_prefix("conn:") {
    return Some(conn_id.to_string());
  }
  parse_table_explorer_id(id)
    .or_else(|| parse_node_explorer_id(id))
    .map(|(conn_id, _)| conn_id)
}

pub fn is_file_node_type(node_type: &str) -> bool {
  matches!(
    node_type.to_ascii_lowercase().as_str(),
    "csv" | "tsv" | "parquet" | "xlsx" | "json" | "jsonl" | "ndjson"
  )
}

pub fn is_browsable_data_file(path: &str) -> bool {
  let ext = std::path::Path::new(path)
    .extension()
    .and_then(|ext| ext.to_str())
    .unwrap_or("")
    .to_ascii_lowercase();
  matches!(
    ext.as_str(),
    "csv" | "tsv" | "parquet" | "xlsx" | "json" | "jsonl" | "ndjson"
  )
}

fn is_leaf_file_root(node: &TreeNode) -> bool {
  node.children.is_none()
    && (matches!(
      node.node_type.to_ascii_lowercase().as_str(),
      "table" | "view" | "file"
    ) || is_file_node_type(&node.node_type))
}

pub fn data_file_icon_kind(path: &str) -> Option<&'static str> {
  let ext = std::path::Path::new(path)
    .extension()
    .and_then(|ext| ext.to_str())?
    .to_ascii_lowercase();
  match ext.as_str() {
    "csv" | "tsv" | "json" | "jsonl" | "ndjson" => Some("text"),
    "parquet" | "xlsx" | "duckdb" | "db" | "sqlite" => Some("file"),
    _ => None,
  }
}

pub fn collect_reveal_nodes(conn_id: &str, tree: &TreeNode) -> Vec<RevealNode> {
  let mut out = Vec::new();
  walk(conn_id, tree, true, &mut out);
  out
}

fn walk(conn_id: &str, node: &TreeNode, is_root: bool, out: &mut Vec<RevealNode>) {
  if !is_root || is_leaf_file_root(node) {
    out.push(RevealNode {
      conn_id: conn_id.to_string(),
      node_id: explorer_node_id(conn_id, node),
      path: normalize_db_path(&node.path),
    });
  }
  if let Some(children) = &node.children {
    for child in children {
      walk(conn_id, child, false, out);
    }
  }
}

fn find_exact<'a>(nodes: &'a [RevealNode], want: &str) -> Option<&'a RevealNode> {
  nodes.iter().find(|node| node.path == want)
}

fn find_exact_ci<'a>(nodes: &'a [RevealNode], want: &str) -> Option<&'a RevealNode> {
  let lower = want.to_lowercase();
  nodes.iter().find(|node| node.path.to_lowercase() == lower)
}

fn find_deepest_ancestor<'a>(nodes: &'a [RevealNode], want: &str) -> Option<&'a RevealNode> {
  let lower = want.to_lowercase();
  let mut best: Option<&RevealNode> = None;
  for node in nodes {
    if node.path.is_empty() {
      continue;
    }
    let path = node.path.to_lowercase();
    if lower != path && !lower.starts_with(&format!("{path}/")) {
      continue;
    }
    if best.map(|item| node.path.len() > item.path.len()).unwrap_or(true) {
      best = Some(node);
    }
  }
  best
}

pub fn resolve_table_reveal(
  conn_id: &str,
  table_id: &str,
  trees: &[(String, TreeNode)],
) -> Option<RevealTarget> {
  let nodes: Vec<RevealNode> = trees
    .iter()
    .flat_map(|(id, tree)| collect_reveal_nodes(id, tree))
    .collect();
  let exact_id = format!("table:{conn_id}:{table_id}");
  if let Some(node) = nodes
    .iter()
    .find(|node| strip_explorer_id_type(&node.node_id) == exact_id)
  {
    return Some(RevealTarget {
      conn_id: conn_id.to_string(),
      node_id: node.node_id.clone(),
    });
  }
  let node_id = format!("node:{conn_id}:{table_id}");
  if let Some(node) = nodes
    .iter()
    .find(|node| strip_explorer_id_type(&node.node_id) == node_id)
  {
    return Some(RevealTarget {
      conn_id: conn_id.to_string(),
      node_id: node.node_id.clone(),
    });
  }
  let same: Vec<RevealNode> = nodes.into_iter().filter(|node| node.conn_id == conn_id).collect();
  let want = normalize_db_path(table_id);
  find_exact(&same, &want)
    .or_else(|| find_exact_ci(&same, &want))
    .map(|node| RevealTarget {
      conn_id: node.conn_id.clone(),
      node_id: node.node_id.clone(),
    })
}

pub fn resolve_file_reveal(path: &str, trees: &[(String, TreeNode)]) -> Option<RevealTarget> {
  let nodes: Vec<RevealNode> = trees
    .iter()
    .flat_map(|(id, tree)| collect_reveal_nodes(id, tree))
    .collect();
  let want = normalize_db_path(path);
  find_exact(&nodes, &want)
    .or_else(|| find_exact_ci(&nodes, &want))
    .or_else(|| find_deepest_ancestor(&nodes, &want))
    .map(|node| RevealTarget {
      conn_id: node.conn_id.clone(),
      node_id: node.node_id.clone(),
    })
}

pub fn ancestor_node_ids(conn_id: &str, tree: &TreeNode, node_id: &str) -> Vec<String> {
  let mut ancestors = Vec::new();
  let _ = walk_ancestors(conn_id, tree, true, node_id, &mut ancestors);
  ancestors
}

fn walk_ancestors(
  conn_id: &str,
  node: &TreeNode,
  is_root: bool,
  target: &str,
  ancestors: &mut Vec<String>,
) -> bool {
  let id = if is_root && !is_leaf_file_root(node) {
    format!("conn:{conn_id}")
  } else {
    explorer_node_id(conn_id, node)
  };
  if strip_explorer_id_type(&id) == strip_explorer_id_type(target) {
    if is_root && is_leaf_file_root(node) {
      ancestors.push(format!("conn:{conn_id}"));
    }
    return true;
  }
  if let Some(children) = &node.children {
    for child in children {
      if walk_ancestors(conn_id, child, false, target, ancestors) {
        if !is_root {
          ancestors.push(id);
        } else {
          ancestors.push(format!("conn:{conn_id}"));
        }
        return true;
      }
    }
  }
  false
}

#[cfg(test)]
mod tests {
  use super::*;

  fn node(name: &str, path: &str, node_type: &str, children: Option<Vec<TreeNode>>) -> TreeNode {
    TreeNode {
      name: name.into(),
      path: path.into(),
      node_type: node_type.into(),
      schema: None,
      size: None,
      comment: None,
      children,
    }
  }

  fn sample_trees() -> Vec<(String, TreeNode)> {
    vec![
      (
        "c1".into(),
        node(
          "root",
          "root",
          "root",
          Some(vec![node(
            "app",
            "app",
            "database",
            Some(vec![node("orders", "app.orders", "table", None)]),
          )]),
        ),
      ),
      (
        "folder1".into(),
        node(
          "data",
          "/data/sales",
          "path",
          Some(vec![
            node("q1", "/data/sales/q1", "path", Some(vec![node("a.csv", "/data/sales/q1/a.csv", "csv", None)])),
            node("b.parquet", r"\data\sales\b.parquet", "parquet", None),
          ]),
        ),
      ),
    ]
  }

  #[test]
  fn matches_table_by_id_and_normalized_path() {
    let trees = sample_trees();
    let hit = resolve_table_reveal("c1", "app.orders", &trees).unwrap();
    assert_eq!(hit.node_id, "table:c1:app.orders!~!table");
    let ci = resolve_table_reveal("c1", "APP.ORDERS", &trees).unwrap();
    assert_eq!(ci.node_id, "table:c1:app.orders!~!table");
  }

  #[test]
  fn matches_file_across_connections_and_ancestors() {
    let trees = sample_trees();
    let file = resolve_file_reveal("/data/sales/q1/a.csv", &trees).unwrap();
    assert_eq!(file.conn_id, "folder1");
    assert_eq!(file.node_id, "table:folder1:/data/sales/q1/a.csv!~!csv");
    let nested = resolve_file_reveal("/data/sales/q1/missing.csv", &trees).unwrap();
    assert_eq!(nested.node_id, "node:folder1:/data/sales/q1!~!path");
    let windows = resolve_file_reveal(r"\data\sales\b.parquet", &trees).unwrap();
    assert_eq!(windows.node_id, "table:folder1:\\data\\sales\\b.parquet!~!parquet");
  }

  #[test]
  fn ancestor_ids_include_connection_and_folders() {
    let trees = sample_trees();
    let ancestors = ancestor_node_ids("c1", &trees[0].1, "table:c1:app.orders");
    assert!(ancestors.contains(&"node:c1:app!~!database".to_string()));
    assert!(ancestors.contains(&"conn:c1".to_string()));
  }

  #[test]
  fn folder_files_use_table_ids_and_file_icons() {
    let csv = node("a.csv", "/data/sales/a.csv", "csv", None);
    let parquet = node("b.parquet", "/data/sales/b.parquet", "parquet", None);
    let dir = node("q1", "/data/sales/q1", "path", Some(vec![]));
    assert_eq!(
      explorer_node_id("folder1", &csv),
      "table:folder1:/data/sales/a.csv!~!csv"
    );
    assert_eq!(
      explorer_node_id("folder1", &parquet),
      "table:folder1:/data/sales/b.parquet!~!parquet"
    );
    assert_eq!(
      explorer_node_id("folder1", &dir),
      "node:folder1:/data/sales/q1!~!path"
    );
    assert_eq!(data_file_icon_kind("/data/sales/a.csv"), Some("text"));
    assert_eq!(data_file_icon_kind("/data/sales/b.parquet"), Some("file"));
    assert_eq!(data_file_icon_kind("/data/sales/c.json"), Some("text"));
    assert_eq!(data_file_icon_kind("orders"), None);
    let upper = node("UPPER.CSV", "/data/sales/UPPER.CSV", "CSV", None);
    assert_eq!(
      explorer_node_id("folder1", &upper),
      "table:folder1:/data/sales/UPPER.CSV!~!CSV"
    );
    assert!(is_browsable_data_file("/data/sales/UPPER.CSV"));
    assert!(!is_browsable_data_file("/data/sales/shop.sqlite"));
  }

  #[test]
  fn file_connection_root_is_revealed_and_searchable() {
    let tree = node("sales.csv", "/data/sales.csv", "csv", None);
    let hit = resolve_file_reveal("/data/sales.csv", &[("file1".into(), tree.clone())]).unwrap();
    assert_eq!(hit.node_id, "table:file1:/data/sales.csv!~!csv");
    let ancestors = ancestor_node_ids("file1", &tree, "table:file1:/data/sales.csv!~!csv");
    assert_eq!(ancestors, vec!["conn:file1".to_string()]);
  }

  #[test]
  fn normalize_strips_unc_and_trailing_slash() {
    assert_eq!(normalize_db_path(r"\\?\C:\data\sales\"), "C:/data/sales");
    assert_eq!(normalize_db_path("/data/sales/"), "/data/sales");
  }
}
