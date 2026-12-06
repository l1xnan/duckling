//! Postgres → [`PreviewGrid`] decoder (Phase 3 IR).

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use rust_decimal::Decimal;
use tokio_postgres::types::{FromSql, Kind, Type};
use tokio_postgres::{Column, Row};

use crate::preview::{LogicalKind, PreviewCell, PreviewColumn, PreviewGrid};
use crate::utils::{truncate_bytes_for_preview, truncate_utf8_for_preview};

/// `information_schema` columns are domains (`sql_identifier`, `cardinal_number`).
/// `FromSql` only accepts the base type, so peel domains before choosing a decoder.
fn base_type(ty: &Type) -> &Type {
  let mut current = ty;
  for _ in 0..8 {
    match current.kind() {
      Kind::Domain(inner) => current = inner,
      _ => break,
    }
  }
  current
}

fn column_kind(col: &Column) -> LogicalKind {
  match *base_type(col.type_()) {
    Type::BOOL => LogicalKind::Bool,
    Type::INT2 | Type::INT4 | Type::INT8 | Type::OID => LogicalKind::Int,
    Type::FLOAT4 | Type::FLOAT8 => LogicalKind::Float,
    Type::BYTEA => LogicalKind::Bytes,
    _ => LogicalKind::Text,
  }
}

fn decode_cell(col: &Column, row: &Row, col_i: usize, kind: LogicalKind) -> PreviewCell {
  let ty = base_type(col.type_());
  match kind {
    LogicalKind::Bool => row
      .try_get::<_, Option<bool>>(col_i)
      .ok()
      .flatten()
      .map(PreviewCell::Bool)
      .unwrap_or(PreviewCell::Null),
    LogicalKind::Int => match *ty {
      Type::INT2 => row
        .try_get::<_, Option<i16>>(col_i)
        .ok()
        .flatten()
        .map(|v| PreviewCell::Int(v as i64))
        .unwrap_or(PreviewCell::Null),
      Type::INT4 => row
        .try_get::<_, Option<i32>>(col_i)
        .ok()
        .flatten()
        .map(|v| PreviewCell::Int(v as i64))
        .unwrap_or(PreviewCell::Null),
      Type::OID => row
        .try_get::<_, Option<u32>>(col_i)
        .ok()
        .flatten()
        .map(|v| PreviewCell::Int(v as i64))
        .unwrap_or(PreviewCell::Null),
      _ => row
        .try_get::<_, Option<i64>>(col_i)
        .ok()
        .flatten()
        .map(PreviewCell::Int)
        .unwrap_or(PreviewCell::Null),
    },
    LogicalKind::Float => match *ty {
      Type::FLOAT4 => row
        .try_get::<_, Option<f32>>(col_i)
        .ok()
        .flatten()
        .map(|v| PreviewCell::Float(v as f64))
        .unwrap_or(PreviewCell::Null),
      _ => row
        .try_get::<_, Option<f64>>(col_i)
        .ok()
        .flatten()
        .map(PreviewCell::Float)
        .unwrap_or(PreviewCell::Null),
    },
    LogicalKind::Bytes => row
      .try_get::<_, Option<Vec<u8>>>(col_i)
      .ok()
      .flatten()
      .map(|b| PreviewCell::Bytes(truncate_bytes_for_preview(&b)))
      .unwrap_or(PreviewCell::Null),
    LogicalKind::Text | LogicalKind::Unknown => decode_text(ty, row, col_i),
  }
}

fn text_cell(value: String) -> PreviewCell {
  PreviewCell::Text(truncate_utf8_for_preview(&value))
}

fn decode_text(ty: &Type, row: &Row, col_i: usize) -> PreviewCell {
  match *ty {
    Type::NUMERIC => row
      .try_get::<_, Option<Decimal>>(col_i)
      .ok()
      .flatten()
      .map(|d| text_cell(d.to_string()))
      .unwrap_or(PreviewCell::Null),
    Type::DATE => row
      .try_get::<_, Option<NaiveDate>>(col_i)
      .ok()
      .flatten()
      .map(|d| text_cell(d.to_string()))
      .unwrap_or(PreviewCell::Null),
    Type::TIMESTAMP => row
      .try_get::<_, Option<NaiveDateTime>>(col_i)
      .ok()
      .flatten()
      .map(|d| text_cell(d.to_string()))
      .unwrap_or(PreviewCell::Null),
    Type::TIMESTAMPTZ => row
      .try_get::<_, Option<DateTime<Utc>>>(col_i)
      .ok()
      .flatten()
      .map(|d| text_cell(d.to_rfc3339()))
      .unwrap_or(PreviewCell::Null),
    Type::TIME => row
      .try_get::<_, Option<NaiveTime>>(col_i)
      .ok()
      .flatten()
      .map(|d| text_cell(d.to_string()))
      .unwrap_or(PreviewCell::Null),
    Type::JSON | Type::JSONB => row
      .try_get::<_, Option<serde_json::Value>>(col_i)
      .ok()
      .flatten()
      .map(|v| text_cell(v.to_string()))
      .unwrap_or(PreviewCell::Null),
    Type::UUID | Type::INTERVAL | Type::TIMETZ | Type::MONEY => row
      .try_get::<_, Option<PgRaw>>(col_i)
      .ok()
      .flatten()
      .and_then(|raw| format_binary(ty, &raw.0))
      .map(text_cell)
      .unwrap_or(PreviewCell::Null),
    _ => {
      if matches!(ty.kind(), Kind::Enum(_))
        && let Ok(Some(label)) = row.try_get::<_, Option<PgLabel>>(col_i)
      {
        return text_cell(label.0);
      }
      if let Ok(v) = row.try_get::<_, Option<String>>(col_i) {
        return v.map(text_cell).unwrap_or(PreviewCell::Null);
      }
      if let Ok(v) = row.try_get::<_, Option<serde_json::Value>>(col_i) {
        return v
          .map(|j| text_cell(j.to_string()))
          .unwrap_or(PreviewCell::Null);
      }
      if let Ok(v) = row.try_get::<_, Option<Vec<u8>>>(col_i) {
        return v
          .map(|b| {
            let t = truncate_bytes_for_preview(&b);
            text_cell(String::from_utf8_lossy(&t).into_owned())
          })
          .unwrap_or(PreviewCell::Null);
      }
      PreviewCell::Null
    }
  }
}

fn format_binary(ty: &Type, raw: &[u8]) -> Option<String> {
  match *ty {
    Type::UUID => format_uuid(raw),
    Type::INTERVAL => format_interval(raw),
    Type::TIMETZ => format_timetz(raw),
    Type::MONEY => format_money(raw),
    _ => None,
  }
}

fn format_uuid(bytes: &[u8]) -> Option<String> {
  if bytes.len() != 16 {
    return None;
  }
  Some(format!(
    "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
    bytes[0],
    bytes[1],
    bytes[2],
    bytes[3],
    bytes[4],
    bytes[5],
    bytes[6],
    bytes[7],
    bytes[8],
    bytes[9],
    bytes[10],
    bytes[11],
    bytes[12],
    bytes[13],
    bytes[14],
    bytes[15],
  ))
}

fn format_interval(raw: &[u8]) -> Option<String> {
  if raw.len() != 16 {
    return None;
  }
  let micros = i64::from_be_bytes(raw[0..8].try_into().ok()?);
  let days = i32::from_be_bytes(raw[8..12].try_into().ok()?);
  let months = i32::from_be_bytes(raw[12..16].try_into().ok()?);
  Some(format_interval_parts(months, days, micros))
}

fn format_interval_parts(months: i32, days: i32, micros: i64) -> String {
  let years = months / 12;
  let months = months % 12;
  let sign = if micros < 0 { -1 } else { 1 };
  let micros = micros.abs();
  let hours = micros / 3_600_000_000;
  let minutes = (micros % 3_600_000_000) / 60_000_000;
  let whole_seconds = (micros % 60_000_000) / 1_000_000;
  let frac = (micros % 1_000_000) as u32;
  let mut parts = Vec::new();
  if years != 0 {
    parts.push(format!("{years} years"));
  }
  if months != 0 {
    parts.push(format!("{months} mons"));
  }
  if days != 0 {
    parts.push(format!("{days} days"));
  }
  if hours != 0 || minutes != 0 || whole_seconds != 0 || frac != 0 || parts.is_empty() {
    let time = if frac == 0 {
      format!("{hours:02}:{minutes:02}:{whole_seconds:02}")
    } else {
      format!("{hours:02}:{minutes:02}:{whole_seconds:02}.{frac:06}")
    };
    if sign < 0 {
      parts.push(format!("-{time}"));
    } else {
      parts.push(time);
    }
  }
  parts.join(" ")
}

fn format_timetz(raw: &[u8]) -> Option<String> {
  if raw.len() != 12 {
    return None;
  }
  let micros = i64::from_be_bytes(raw[0..8].try_into().ok()?);
  let offset = i32::from_be_bytes(raw[8..12].try_into().ok()?);
  let micros = micros.rem_euclid(86_400_000_000);
  let hours = micros / 3_600_000_000;
  let minutes = (micros % 3_600_000_000) / 60_000_000;
  let seconds = (micros % 60_000_000) / 1_000_000;
  let sign = if offset < 0 { '-' } else { '+' };
  let offset = offset.abs();
  let off_hours = offset / 3600;
  let off_minutes = (offset % 3600) / 60;
  Some(format!(
    "{hours:02}:{minutes:02}:{seconds:02}{sign}{off_hours:02}:{off_minutes:02}"
  ))
}

fn format_money(raw: &[u8]) -> Option<String> {
  if raw.len() != 8 {
    return None;
  }
  let cents = i64::from_be_bytes(raw.try_into().ok()?);
  let sign = if cents < 0 { "-" } else { "" };
  let cents = cents.abs();
  Some(format!("{sign}{}.{:02}", cents / 100, cents % 100))
}

struct PgRaw(Vec<u8>);

impl<'a> FromSql<'a> for PgRaw {
  fn from_sql(_: &Type, raw: &'a [u8]) -> Result<PgRaw, Box<dyn std::error::Error + Sync + Send>> {
    Ok(PgRaw(raw.to_vec()))
  }

  fn accepts(ty: &Type) -> bool {
    matches!(
      *ty,
      Type::UUID | Type::INTERVAL | Type::TIMETZ | Type::MONEY
    )
  }
}

struct PgLabel(String);

impl<'a> FromSql<'a> for PgLabel {
  fn from_sql(
    _: &Type,
    raw: &'a [u8],
  ) -> Result<PgLabel, Box<dyn std::error::Error + Sync + Send>> {
    let text = std::str::from_utf8(raw)?;
    Ok(PgLabel(text.to_owned()))
  }

  fn accepts(ty: &Type) -> bool {
    matches!(ty.kind(), Kind::Enum(_))
  }
}

/// Decode prepared-statement rows into [`PreviewGrid`].
pub fn rows_to_grid(columns: &[Column], rows: &[Row], sql: &str) -> PreviewGrid {
  let mut cols: Vec<PreviewColumn> = columns
    .iter()
    .map(|c| {
      PreviewColumn::new(
        c.name().to_string(),
        c.type_().name().to_string(),
        column_kind(c),
      )
    })
    .collect();

  for row in rows {
    for (col_i, col) in cols.iter_mut().enumerate() {
      let kind = col.kind;
      col.push(decode_cell(&columns[col_i], row, col_i, kind));
    }
  }

  PreviewGrid {
    columns: cols,
    sql: Some(sql.to_string()),
    total: None,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn peels_domain_to_its_base_type() {
    let domain = Type::new(
      "sql_identifier".into(),
      1,
      Kind::Domain(Type::VARCHAR),
      "information_schema".into(),
    );
    assert_eq!(base_type(&domain), &Type::VARCHAR);
    assert_eq!(base_type(&Type::INT8), &Type::INT8);
  }

  #[test]
  fn formats_uuid_interval_and_money() {
    let uuid = format_uuid(&[
      0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd,
      0xef,
    ]);
    assert_eq!(
      uuid.as_deref(),
      Some("01234567-89ab-cdef-0123-456789abcdef")
    );

    let mut interval = Vec::new();
    interval.extend_from_slice(&3_600_000_000i64.to_be_bytes());
    interval.extend_from_slice(&2i32.to_be_bytes());
    interval.extend_from_slice(&14i32.to_be_bytes());
    assert_eq!(
      format_interval(&interval).as_deref(),
      Some("1 years 2 mons 2 days 01:00:00")
    );

    assert_eq!(
      format_money(&12345i64.to_be_bytes()).as_deref(),
      Some("123.45")
    );
  }
}
