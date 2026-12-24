use std::collections::BTreeMap;

pub use duckling_core::sql_template::{AnalyzeSqlTemplateResult, ExpandSqlTemplateResult};

#[tauri::command]
pub async fn analyze_sql_template(sql: String) -> Result<AnalyzeSqlTemplateResult, String> {
  duckling_core::sql_template::analyze_sql_template(&sql)
}

#[tauri::command]
pub async fn expand_sql_template(
  sql: String,
  overrides: Option<BTreeMap<String, Vec<String>>>,
) -> Result<ExpandSqlTemplateResult, String> {
  duckling_core::sql_template::expand_sql_template(&sql, overrides.as_ref())
}

#[cfg(test)]
mod tests {
  use super::*;
  use duckling_core::sql_template::{analyze_sql_template, expand_sql_template};

  #[test]
  fn shared_template_expand_matches_desktop_behavior() {
    let sql = "SELECT * FROM {{ table }}";
    let analyzed = analyze_sql_template(sql).unwrap();
    assert_eq!(analyzed.missing, vec!["table".to_string()]);

    let mut overrides = BTreeMap::new();
    overrides.insert("table".to_string(), vec!["items".to_string()]);
    let expanded = expand_sql_template(sql, Some(&overrides)).unwrap();
    assert_eq!(expanded.statements[0].sql.trim(), "SELECT * FROM items");
  }
}
