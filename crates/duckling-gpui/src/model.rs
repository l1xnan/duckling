use connector::utils::Metadata;
use connector::utils::Title;
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default)]
pub enum LoadState {
  #[default]
  Idle,
  Loading,
  Loaded,
  Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct GridData {
  pub columns: Vec<Title>,
  pub rows: Vec<Map<String, Value>>,
  pub total: usize,
  pub sql: String,
  pub source_sql: String,
  pub elapsed_ms: Option<u128>,
  pub hidden: Vec<String>,
  pub filter: String,
  pub transposed: bool,
  pub page: usize,
  pub page_size: usize,
  pub where_sql: Option<String>,
  pub order_by: Option<String>,
  pub select_extras: Option<String>,
}

impl GridData {
  pub fn visible_columns(&self) -> Vec<Title> {
    self
      .columns
      .iter()
      .filter(|c| !self.hidden.iter().any(|h| h == &c.name))
      .cloned()
      .collect()
  }

  pub fn filtered_rows(&self) -> Vec<&Map<String, Value>> {
    let q = self.filter.trim().to_lowercase();
    self
      .rows
      .iter()
      .filter(|row| {
        if q.is_empty() {
          return true;
        }
        row.values().any(|v| crate::copy::cell_text(Some(v)).to_lowercase().contains(&q))
      })
      .collect()
  }
}

#[derive(Clone, Debug)]
pub struct SchemaCache {
  pub tables: Vec<(String, Vec<String>)>,
  pub functions: Vec<String>,
}

impl Default for SchemaCache {
  fn default() -> Self {
    Self {
      tables: Vec::new(),
      functions: Vec::new(),
    }
  }
}

impl SchemaCache {
  pub fn from_metadata(metadata: Vec<Metadata>, functions: Vec<String>) -> Self {
    let mut tables = Vec::new();
    for m in &metadata {
      let name = if m.database.is_empty() {
        m.table.clone()
      } else {
        format!("{}.{}", m.database, m.table)
      };
      tables.push((name, m.columns.iter().map(|(c, _)| c.clone()).collect()));
      tables.push((m.table.clone(), m.columns.iter().map(|(c, _)| c.clone()).collect()));
    }
    Self { tables, functions }
  }
}

