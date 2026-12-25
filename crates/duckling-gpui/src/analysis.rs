use std::collections::BTreeMap;

use serde_json::Value;

use crate::copy::cell_text;

#[derive(Clone, Debug)]
pub struct ColumnProfile {
  pub name: String,
  pub total: usize,
  pub nulls: usize,
  pub distinct: usize,
  pub min: Option<String>,
  pub max: Option<String>,
  pub distribution: Vec<(String, usize)>,
}

pub fn profile_column(name: &str, values: &[Value]) -> ColumnProfile {
  let total = values.len();
  let mut nulls = 0usize;
  let mut counts: BTreeMap<String, usize> = BTreeMap::new();
  let mut min: Option<String> = None;
  let mut max: Option<String> = None;
  for v in values {
    if v.is_null() {
      nulls += 1;
      continue;
    }
    let text = cell_text(Some(v));
    *counts.entry(text.clone()).or_insert(0) += 1;
    min = Some(match min {
      Some(cur) if cur <= text => cur,
      _ => text.clone(),
    });
    max = Some(match max {
      Some(cur) if cur >= text => cur,
      _ => text,
    });
  }
  let mut distribution: Vec<(String, usize)> = counts.into_iter().collect();
  distribution.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
  let distinct = distribution.len();
  distribution.truncate(50);
  ColumnProfile {
    name: name.to_string(),
    total,
    nulls,
    distinct,
    min,
    max,
    distribution,
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agg {
  Count,
  Sum,
  Avg,
  Min,
  Max,
}

impl Agg {
  pub fn as_sql(self) -> &'static str {
    match self {
      Agg::Count => "count",
      Agg::Sum => "sum",
      Agg::Avg => "avg",
      Agg::Min => "min",
      Agg::Max => "max",
    }
  }
}

pub fn profile_from_sql(source_sql: &str, column: &str, dialect: &str) -> (String, String) {
  let col = crate::sql::quote_ident_for(column, dialect);
  let inner = source_sql.trim().trim_end_matches(';');
  let from = format!("FROM (\n{inner}\n) AS __duckling_profile");
  let stats = format!(
    "SELECT COUNT(*) AS total, SUM(CASE WHEN {col} IS NULL THEN 1 ELSE 0 END) AS null_count, COUNT(DISTINCT {col}) AS distinct_count, MIN({col}) AS min_value, MAX({col}) AS max_value {from}"
  );
  let dist = format!(
    "SELECT {col} AS value, COUNT(*) AS count {from} GROUP BY {col} ORDER BY count DESC LIMIT 50"
  );
  (stats, dist)
}

pub fn profile_from_table(
  table: &str,
  column: &str,
  dialect: &str,
  where_sql: Option<&str>,
  extras: Option<&str>,
) -> (String, String) {
  let extras = crate::sql::normalize_select_extras(extras);
  let table_sql = if let Some(extras) = extras {
    format!(
      "SELECT *{extras} FROM {}",
      crate::sql::quote_table_expr(table, dialect)
    )
  } else {
    format!("SELECT * FROM {}", crate::sql::quote_table_expr(table, dialect))
  };
  let source = if let Some(where_sql) = where_sql.map(str::trim).filter(|s| !s.is_empty()) {
    format!("SELECT * FROM (\n{table_sql}\n) AS __duckling_src WHERE {where_sql}")
  } else {
    table_sql
  };
  profile_from_sql(&source, column, dialect)
}

pub fn profile_from_query_rows(
  name: &str,
  stats: &serde_json::Map<String, Value>,
  dist_rows: &[serde_json::Map<String, Value>],
) -> ColumnProfile {
  let total = json_usize(stats, "total");
  let nulls = json_usize(stats, "null_count");
  let distinct = json_usize(stats, "distinct_count");
  let min = json_text(stats, "min_value");
  let max = json_text(stats, "max_value");
  let mut distribution = dist_rows
    .iter()
    .map(|row| {
      let value = json_text(row, "value").unwrap_or_default();
      let count = json_usize(row, "count");
      (value, count)
    })
    .collect::<Vec<_>>();
  distribution.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
  ColumnProfile {
    name: name.to_string(),
    total,
    nulls,
    distinct,
    min,
    max,
    distribution,
  }
}

fn json_lookup<'a>(row: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a Value> {
  row.get(key).or_else(|| {
    row
      .iter()
      .find(|(name, _)| name.eq_ignore_ascii_case(key))
      .map(|(_, value)| value)
  })
}

fn json_usize(row: &serde_json::Map<String, Value>, key: &str) -> usize {
  match json_lookup(row, key) {
    Some(Value::Number(n)) => n.as_u64().or_else(|| n.as_f64().map(|v| v as u64)).unwrap_or(0) as usize,
    Some(Value::String(s)) => s.parse().unwrap_or(0),
    _ => 0,
  }
}

fn json_text(row: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
  match json_lookup(row, key) {
    None | Some(Value::Null) => None,
    Some(value) => {
      let text = cell_text(Some(value));
      if text.is_empty() { None } else { Some(text) }
    }
  }
}

pub const COLUMN_CARDINALITY_WARN: usize = 200;

pub fn distinct_values_sql(source_sql: &str, column: &str, dialect: &str, limit: usize) -> String {
  let col = crate::sql::quote_ident_for(column, dialect);
  let inner = source_sql.trim().trim_end_matches(';');
  format!("SELECT DISTINCT {col} AS value FROM (\n{inner}\n) AS __duckling_pivot_vals ORDER BY 1 LIMIT {limit}")
}

pub fn crosstab_sql(
  source_sql: &str,
  row: &str,
  col: &str,
  values: &[String],
  measure: &str,
  agg: Agg,
  dialect: &str,
) -> String {
  let row_ident = crate::sql::quote_ident_for(row, dialect);
  let col_ident = crate::sql::quote_ident_for(col, dialect);
  let mut select = vec![row_ident.clone()];
  for value in values {
    let alias = crate::sql::quote_ident_for(value, dialect);
    let lit = value.replace('\'', "''");
    let agg_expr = if agg == Agg::Count && measure.is_empty() {
      format!("SUM(CASE WHEN {col_ident} = '{lit}' THEN 1 ELSE 0 END)")
    } else {
      let measure_ident = crate::sql::quote_ident_for(measure, dialect);
      match agg {
        Agg::Count => format!("SUM(CASE WHEN {col_ident} = '{lit}' THEN 1 ELSE 0 END)"),
        Agg::Sum => format!("SUM(CASE WHEN {col_ident} = '{lit}' THEN {measure_ident} ELSE 0 END)"),
        Agg::Avg => format!("AVG(CASE WHEN {col_ident} = '{lit}' THEN {measure_ident} END)"),
        Agg::Min => format!("MIN(CASE WHEN {col_ident} = '{lit}' THEN {measure_ident} END)"),
        Agg::Max => format!("MAX(CASE WHEN {col_ident} = '{lit}' THEN {measure_ident} END)"),
      }
    };
    select.push(format!("{agg_expr} AS {alias}"));
  }
  let inner = source_sql.trim().trim_end_matches(';');
  format!(
    "SELECT {} FROM (\n{inner}\n) AS pivot_src GROUP BY {row_ident} ORDER BY {row_ident}",
    select.join(", ")
  )
}

pub fn pivot_sql(
  source_sql: &str,
  rows: &[String],
  cols: &[String],
  measure: &str,
  agg: Agg,
  dialect: &str,
) -> String {
  let mut select = Vec::new();
  for r in rows {
    select.push(crate::sql::quote_ident_for(r, dialect));
  }
  for c in cols {
    select.push(crate::sql::quote_ident_for(c, dialect));
  }
  let agg_expr = if agg == Agg::Count && measure.is_empty() {
    "count(*)".to_string()
  } else {
    format!("{}({})", agg.as_sql(), crate::sql::quote_ident_for(measure, dialect))
  };
  select.push(format!("{agg_expr} as value"));
  let mut group = rows.to_vec();
  group.extend(cols.iter().cloned());
  let group_sql = if group.is_empty() {
    String::new()
  } else {
    format!(
      " group by {}",
      group
        .iter()
        .map(|c| crate::sql::quote_ident_for(c, dialect))
        .collect::<Vec<_>>()
        .join(", ")
    )
  };
  format!(
    "select {} from ({}) as pivot_src{group_sql}",
    select.join(", "),
    source_sql.trim().trim_end_matches(';')
  )
}

pub fn numeric_stats(values: &[Value]) -> (Option<f64>, Option<f64>, Option<f64>, usize) {
  let mut nums = Vec::new();
  for v in values {
    if let Some(n) = v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) {
      nums.push(n);
    }
  }
  if nums.is_empty() {
    return (None, None, None, 0);
  }
  let min = nums.iter().copied().fold(f64::INFINITY, f64::min);
  let max = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
  let mean = nums.iter().sum::<f64>() / nums.len() as f64;
  (Some(min), Some(max), Some(mean), nums.len())
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn profile_counts_nulls_and_distinct() {
    let values = vec![json!("a"), json!("a"), json!(null), json!("b")];
    let p = profile_column("c", &values);
    assert_eq!(p.total, 4);
    assert_eq!(p.nulls, 1);
    assert_eq!(p.distinct, 2);
  }

  #[test]
  fn pivot_sql_groups() {
    let sql = pivot_sql("select * from t", &["region".into()], &[], "amount", Agg::Sum, "postgres");
    assert!(sql.contains("sum(\"amount\")"));
    assert!(sql.contains("group by \"region\""));
    let mysql = pivot_sql(
      "select * from t",
      &["region".into()],
      &[],
      "amount",
      Agg::Sum,
      "mysql",
    );
    assert!(mysql.contains("sum(`amount`)"));
    assert!(mysql.contains("group by `region`"));
  }

  #[test]
  fn profile_sql_counts_full_result() {
    let (stats, dist) = profile_from_sql("SELECT * FROM items", "id", "sqlite");
    assert!(stats.contains("COUNT(*) AS total"));
    assert!(stats.contains("FROM (\nSELECT * FROM items\n) AS __duckling_profile"));
    assert!(dist.contains("GROUP BY"));
    let (table_stats, _) = profile_from_table("items", "id", "sqlite", Some("id > 1"), None);
    assert!(table_stats.contains("WHERE id > 1"));
  }

  #[test]
  fn crosstab_sql_spreads_column_values() {
    let sql = crosstab_sql(
      "select * from items",
      "category",
      "name",
      &["alpha".into(), "beta".into()],
      "qty",
      Agg::Sum,
      "sqlite",
    );
    assert!(sql.contains("GROUP BY \"category\"") || sql.contains("GROUP BY category"));
    assert!(sql.contains("alpha"));
    assert!(sql.contains("beta"));
    assert!(!sql.contains("group by \"category\", \"name\"") && !sql.contains("group by category, name"));
  }
}
