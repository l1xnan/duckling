use connector::utils::TreeNode;

const SCHEMA_DIALECTS: &[&str] = &["postgres", "cockroachdb", "duckdb"];
const NO_DATABASE_DIALECTS: &[&str] = &["folder", "file", "quack"];
const PREFERRED_SCHEMAS: &[&str] = &["public", "main"];

fn dialect_key(dialect: &str) -> String {
  dialect.trim().to_ascii_lowercase()
}

fn trim_name(value: Option<&str>) -> Option<String> {
  value
    .map(str::trim)
    .filter(|name| !name.is_empty())
    .map(|name| name.to_string())
}

fn unique_sorted(mut names: Vec<String>) -> Vec<String> {
  names.retain(|name| !name.trim().is_empty());
  names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
  names.dedup();
  names
}

pub fn dialect_shows_database(dialect: &str) -> bool {
  let dialect = dialect_key(dialect);
  !dialect.is_empty() && !NO_DATABASE_DIALECTS.iter().any(|item| *item == dialect)
}

pub fn dialect_shows_schema(dialect: &str) -> bool {
  let dialect = dialect_key(dialect);
  SCHEMA_DIALECTS.iter().any(|item| *item == dialect)
}

fn database_nodes(tree: &TreeNode) -> Vec<&TreeNode> {
  let children = tree.children.as_deref().unwrap_or(&[]);
  let typed: Vec<&TreeNode> = children
    .iter()
    .filter(|child| child.node_type.eq_ignore_ascii_case("database"))
    .collect();
  if typed.is_empty() {
    children.iter().collect()
  } else {
    typed
  }
}

pub fn list_editor_databases(tree: Option<&TreeNode>, fallback: Option<&str>) -> Vec<String> {
  let mut names = Vec::new();
  if let Some(tree) = tree {
    names.extend(database_nodes(tree).into_iter().map(|node| node.name.clone()));
  }
  if names.is_empty() {
    if let Some(fallback) = trim_name(fallback) {
      names.push(fallback);
    }
  }
  unique_sorted(names)
}

fn collect_schema_names(node: &TreeNode, out: &mut Vec<String>) {
  if node.node_type.eq_ignore_ascii_case("schema") {
    out.push(node.name.clone());
  }
  if let Some(schema) = trim_name(node.schema.as_deref()) {
    out.push(schema);
  }
  if let Some(children) = &node.children {
    for child in children {
      collect_schema_names(child, out);
    }
  }
}

pub fn list_editor_schemas(tree: Option<&TreeNode>, dialect: &str, database: Option<&str>) -> Vec<String> {
  if !dialect_shows_schema(dialect) {
    return Vec::new();
  }
  let Some(tree) = tree else {
    return Vec::new();
  };
  let dialect = dialect_key(dialect);
  let db_name = trim_name(database);
  let mut names = Vec::new();
  if dialect == "postgres" || dialect == "cockroachdb" {
    let nodes = database_nodes(tree);
    let selected = db_name.as_ref().and_then(|name| {
      nodes
        .iter()
        .copied()
        .find(|node| node.name == *name || node.path == *name)
    });
    if let Some(node) = selected {
      if let Some(children) = &node.children {
        names.extend(
          children
            .iter()
            .filter(|child| child.node_type.eq_ignore_ascii_case("schema"))
            .map(|child| child.name.clone()),
        );
      }
    } else {
      for node in nodes {
        if let Some(children) = &node.children {
          names.extend(
            children
              .iter()
              .filter(|child| child.node_type.eq_ignore_ascii_case("schema"))
              .map(|child| child.name.clone()),
          );
        }
      }
    }
  } else {
    let nodes = database_nodes(tree);
    if let Some(name) = db_name.as_ref() {
      if let Some(node) = nodes
        .iter()
        .copied()
        .find(|node| node.name == *name || node.path == *name)
      {
        collect_schema_names(node, &mut names);
      }
    }
    if names.is_empty() {
      collect_schema_names(tree, &mut names);
    }
  }
  unique_sorted(names)
}

pub fn default_editor_schema(schemas: &[String]) -> Option<String> {
  for preferred in PREFERRED_SCHEMAS {
    if schemas.iter().any(|name| name == preferred) {
      return Some((*preferred).to_string());
    }
  }
  schemas.first().cloned()
}

pub fn query_schema_for_dialect(dialect: &str, schema: Option<&str>) -> Option<String> {
  if !dialect_shows_schema(dialect) {
    return None;
  }
  trim_name(schema)
}

pub fn schema_from_table_path(dialect: &str, table: &str) -> Option<String> {
  if !dialect_shows_schema(dialect) {
    return None;
  }
  let path = table.trim();
  if path.is_empty() || path.contains('/') || path.contains('\\') {
    return None;
  }
  let parts: Vec<&str> = path.split('.').filter(|part| !part.is_empty()).collect();
  let dialect = dialect_key(dialect);
  if dialect == "postgres" || dialect == "cockroachdb" {
    if parts.len() >= 3 {
      return Some(parts[parts.len() - 2].to_string());
    }
    if parts.len() == 2 {
      return Some(parts[0].to_string());
    }
    return None;
  }
  if dialect == "duckdb" {
    if parts.len() >= 3 {
      return Some(parts[1].to_string());
    }
    if parts.len() == 2 {
      return Some(parts[0].to_string());
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;

  fn node(name: &str, node_type: &str, schema: Option<&str>, children: Option<Vec<TreeNode>>) -> TreeNode {
    TreeNode {
      name: name.into(),
      path: name.into(),
      node_type: node_type.into(),
      schema: schema.map(|s| s.to_string()),
      size: None,
      comment: None,
      children,
    }
  }

  #[test]
  fn postgres_lists_schemas_for_selected_database() {
    let tree = node(
      "root",
      "root",
      None,
      Some(vec![node(
        "app",
        "database",
        None,
        Some(vec![
          node("public", "schema", Some("public"), None),
          node("sales", "schema", Some("sales"), None),
        ]),
      )]),
    );
    assert_eq!(
      list_editor_schemas(Some(&tree), "postgres", Some("app")),
      vec!["public".to_string(), "sales".to_string()]
    );
    assert_eq!(default_editor_schema(&["sales".into(), "public".into()]).as_deref(), Some("public"));
    assert_eq!(query_schema_for_dialect("postgres", Some("sales")).as_deref(), Some("sales"));
    assert!(query_schema_for_dialect("mysql", Some("sales")).is_none());
  }

  #[test]
  fn duckdb_collects_schema_from_table_nodes() {
    let tree = node(
      "root",
      "root",
      None,
      Some(vec![node(
        "memory",
        "database",
        None,
        Some(vec![node(
          "tables",
          "tables",
          None,
          Some(vec![node("orders", "table", Some("analytics"), None)]),
        )]),
      )]),
    );
    assert_eq!(
      list_editor_schemas(Some(&tree), "duckdb", Some("memory")),
      vec!["analytics".to_string()]
    );
    assert_eq!(
      schema_from_table_path("duckdb", "memory.analytics.orders").as_deref(),
      Some("analytics")
    );
    assert_eq!(
      schema_from_table_path("postgres", "app.sales.orders").as_deref(),
      Some("sales")
    );
  }
}
