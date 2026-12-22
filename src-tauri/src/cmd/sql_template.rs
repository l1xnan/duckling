use std::collections::BTreeMap;

pub use duckling_cli::sql_template::{AnalyzeSqlTemplateResult, ExpandSqlTemplateResult};

#[tauri::command]
pub async fn analyze_sql_template(sql: String) -> Result<AnalyzeSqlTemplateResult, String> {
  duckling_cli::sql_template::analyze_sql_template_inner(&sql)
}

#[tauri::command]
pub async fn expand_sql_template(
  sql: String,
  overrides: Option<BTreeMap<String, Vec<String>>>,
) -> Result<ExpandSqlTemplateResult, String> {
  duckling_cli::sql_template::expand_sql_template_inner(&sql, overrides.as_ref())
}

#[cfg(test)]
mod tests {
  use super::*;
  use duckling_cli::sql_template::{analyze_sql_template_inner, expand_sql_template_inner};

  #[test]
  fn shared_template_expand_matches_desktop_behavior() {
    let sql = "SELECT * FROM {{ table }}";
    let analyzed = analyze_sql_template_inner(sql).unwrap();
    assert_eq!(analyzed.missing, vec!["table".to_string()]);

    let mut overrides = BTreeMap::new();
    overrides.insert("table".to_string(), vec!["items".to_string()]);
    let expanded = expand_sql_template_inner(sql, Some(&overrides)).unwrap();
    assert_eq!(expanded.statements[0].sql.trim(), "SELECT * FROM items");
  }
}
