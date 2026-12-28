#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaObject {
  pub conn_id: String,
  pub path: String,
  pub name: String,
  pub kind: SchemaObjectKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaObjectKind {
  Database,
  Schema,
  Table,
  View,
  File,
}

impl SchemaObjectKind {
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Database => "database",
      Self::Schema => "schema",
      Self::Table => "table",
      Self::View => "view",
      Self::File => "file",
    }
  }

  pub fn opens_table(self) -> bool {
    matches!(self, Self::Table | Self::View | Self::File)
  }
}

fn classify(node_type: &str) -> Option<SchemaObjectKind> {
  match node_type.to_ascii_lowercase().as_str() {
    "database" => Some(SchemaObjectKind::Database),
    "schema" => Some(SchemaObjectKind::Schema),
    "table" => Some(SchemaObjectKind::Table),
    "view" => Some(SchemaObjectKind::View),
    "csv" | "tsv" | "parquet" | "xlsx" | "json" | "jsonl" | "ndjson" | "file" => {
      Some(SchemaObjectKind::File)
    }
    _ => None,
  }
}

pub fn collect_schema_objects(conn_id: &str, node: &connector::utils::TreeNode) -> Vec<SchemaObject> {
  let mut out = Vec::new();
  walk(conn_id, node, true, &mut out);
  out
}

fn walk(conn_id: &str, node: &connector::utils::TreeNode, is_root: bool, out: &mut Vec<SchemaObject>) {
  if !is_root || node.children.is_none() {
    if let Some(kind) = classify(&node.node_type) {
      out.push(SchemaObject {
        conn_id: conn_id.to_string(),
        path: node.path.clone(),
        name: node.name.clone(),
        kind,
      });
    }
  }
  if let Some(children) = &node.children {
    for child in children {
      walk(conn_id, child, false, out);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn node(name: &str, path: &str, node_type: &str, children: Option<Vec<connector::utils::TreeNode>>) -> connector::utils::TreeNode {
    connector::utils::TreeNode {
      name: name.into(),
      path: path.into(),
      node_type: node_type.into(),
      schema: None,
      size: None,
      comment: None,
      children,
    }
  }

  #[test]
  fn collects_databases_tables_and_views() {
    let tree = node(
      "root",
      "root",
      "root",
      Some(vec![node(
        "app",
        "app",
        "database",
        Some(vec![
          node("orders", "app.orders", "table", None),
          node("order_view", "app.order_view", "view", None),
        ]),
      )]),
    );
    let items = collect_schema_objects("c1", &tree);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].kind, SchemaObjectKind::Database);
    assert_eq!(items[1].kind, SchemaObjectKind::Table);
    assert_eq!(items[2].kind, SchemaObjectKind::View);
    assert!(items[1].kind.opens_table());
  }

  #[test]
  fn collects_folder_files() {
    let tree = node(
      "data",
      "/data",
      "path",
      Some(vec![node("sales.csv", "/data/sales.csv", "csv", None)]),
    );
    let items = collect_schema_objects("folder1", &tree);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, SchemaObjectKind::File);
    assert_eq!(items[0].path, "/data/sales.csv");
  }

  #[test]
  fn collects_file_connection_root_and_uppercase_types() {
    let tree = node("UPPER.CSV", "/data/UPPER.CSV", "CSV", None);
    let items = collect_schema_objects("file1", &tree);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, SchemaObjectKind::File);
    assert_eq!(items[0].path, "/data/UPPER.CSV");
  }
}
