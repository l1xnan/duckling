pub fn table_tab_title(table: &str) -> String {
  let table = table.trim();
  if table.is_empty() || table.contains('(') {
    return table.to_string();
  }
  if table.contains('/') || table.contains('\\') {
    table
      .rsplit(['/', '\\'])
      .find(|part| !part.is_empty())
      .unwrap_or(table)
      .to_string()
  } else {
    table.to_string()
  }
}

#[cfg(test)]
mod tests {
  use super::table_tab_title;

  #[test]
  fn data_file_tabs_use_the_file_name() {
    assert_eq!(table_tab_title("/data/sales/q1.parquet"), "q1.parquet");
    assert_eq!(table_tab_title(r"C:\data\sales\q1.csv"), "q1.csv");
    assert_eq!(table_tab_title("/data/sales/"), "sales");
  }

  #[test]
  fn table_names_and_sql_expressions_stay_intact() {
    assert_eq!(table_tab_title("users"), "users");
    assert_eq!(table_tab_title("public.orders"), "public.orders");
    assert_eq!(
      table_tab_title("read_parquet('/data/*.parquet', union_by_name=true, filename=true)"),
      "read_parquet('/data/*.parquet', union_by_name=true, filename=true)"
    );
  }
}
