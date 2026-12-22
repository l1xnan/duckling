#![cfg(test)]

use std::net::TcpStream;
use std::time::Duration;

use crate::config::{open, ConnectionConfig};
use crate::dialect::Connection;
use crate::dialect::contract::{ContractFixture, run_core_contract};
use crate::dialect::mssql::MssqlConnection;
use crate::dialect::mysql::MySqlConnection;
use crate::dialect::postgres::{PostgresConnection, SslMode};

fn port_open(port: u16) -> bool {
  TcpStream::connect_timeout(
    &format!("127.0.0.1:{port}").parse().unwrap(),
    Duration::from_millis(200),
  )
  .is_ok()
}

#[tokio::test]
async fn mariadb_live_contract() {
  if !port_open(3306) {
    return;
  }
  let conn = MySqlConnection::with_dialect(
    "127.0.0.1".into(),
    "3306".into(),
    "duckling".into(),
    "duckling".into(),
    Some("duckling".into()),
    None,
    "mariadb",
  );
  let table = crate::dialect::contract::contract_table_name();
  {
    let mut session = match conn.get_conn() {
      Ok(s) => s,
      Err(_) => return,
    };
    use mysql::prelude::*;
    session
      .query_drop(format!(
        "CREATE TABLE {table} (id INT PRIMARY KEY, name VARCHAR(32), score DOUBLE)"
      ))
      .unwrap();
    session
      .query_drop(format!(
        "INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"
      ))
      .unwrap();
  }
  let show_column = format!("duckling.{table}");
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &show_column,
    },
  )
  .await;
  if let Ok(mut session) = conn.get_conn() {
    use mysql::prelude::*;
    let _ = session.query_drop(format!("DROP TABLE IF EXISTS {table}"));
  }
}

#[tokio::test]
async fn tidb_live_contract() {
  if !port_open(4000) {
    return;
  }
  let conn = MySqlConnection::with_dialect(
    "127.0.0.1".into(),
    "4000".into(),
    "root".into(),
    String::new(),
    Some("duckling".into()),
    None,
    "tidb",
  );
  let table = crate::dialect::contract::contract_table_name();
  {
    let mut session = match conn.get_conn() {
      Ok(s) => s,
      Err(_) => return,
    };
    use mysql::prelude::*;
    session
      .query_drop(format!(
        "CREATE TABLE {table} (id INT PRIMARY KEY, name VARCHAR(32), score DOUBLE)"
      ))
      .unwrap();
    session
      .query_drop(format!(
        "INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"
      ))
      .unwrap();
  }
  let show_column = format!("duckling.{table}");
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &show_column,
    },
  )
  .await;
  if let Ok(mut session) = conn.get_conn() {
    use mysql::prelude::*;
    let _ = session.query_drop(format!("DROP TABLE IF EXISTS {table}"));
  }
}

#[tokio::test]
async fn tidb_dialect_opens_with_default_port() {
  let conn = open(ConnectionConfig {
    dialect: "tidb".into(),
    host: Some("127.0.0.1".into()),
    username: Some("root".into()),
    ..Default::default()
  })
  .unwrap();
  assert_eq!(conn.dialect(), "tidb");
}

#[tokio::test]
async fn cockroach_live_contract() {
  if !port_open(26257) {
    return;
  }
  let conn = PostgresConnection::with_dialect(
    "127.0.0.1".into(),
    "26257".into(),
    "root".into(),
    String::new(),
    Some("duckling".into()),
    None,
    SslMode::Disable,
    "cockroachdb",
  );
  let table = crate::dialect::contract::contract_table_name().to_ascii_lowercase();
  let client = match conn.get_client("duckling").await {
    Ok(c) => c,
    Err(_) => return,
  };
  client
    .execute(
      &format!("CREATE TABLE {table} (id INT PRIMARY KEY, name STRING, score FLOAT)"),
      &[],
    )
    .await
    .unwrap();
  client
    .execute(
      &format!("INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"),
      &[],
    )
    .await
    .unwrap();
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &table,
    },
  )
  .await;
  let _ = client
    .execute(&format!("DROP TABLE IF EXISTS {table}"), &[])
    .await;
}

#[tokio::test]
async fn mssql_live_contract() {
  if !port_open(1433) {
    return;
  }
  let conn = MssqlConnection::new(
    "127.0.0.1".into(),
    "1433".into(),
    "sa".into(),
    "Duckling_2026!".into(),
    Some("duckling".into()),
    None,
  );
  let table = crate::dialect::contract::contract_table_name();
  if conn
    .query(
      &format!("CREATE TABLE {table} (id INT PRIMARY KEY, name NVARCHAR(32), score FLOAT)"),
      0,
      0,
    )
    .await
    .is_err()
  {
    return;
  }
  conn
    .query(
      &format!("INSERT INTO {table} (id, name, score) VALUES (1, 'a', 1.5), (2, 'b', 2.5)"),
      0,
      0,
    )
    .await
    .unwrap();
  run_core_contract(
    &conn,
    &ContractFixture {
      table: &table,
      show_column: &table,
    },
  )
  .await;
  let _ = conn
    .query(&format!("DROP TABLE IF EXISTS {table}"), 0, 0)
    .await;
}
