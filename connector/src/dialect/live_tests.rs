#![cfg(test)]

use std::net::TcpStream;
use std::time::Duration;

use crate::config::{open, ConnectionConfig};
use crate::dialect::Connection;
use crate::dialect::contract::{ContractFixture, run_core_contract};
use crate::dialect::cassandra::CassandraConnection;
use crate::dialect::elasticsearch::ElasticsearchConnection;
use crate::dialect::mongodb::MongoConnection;
use crate::dialect::mssql::MssqlConnection;
use crate::dialect::mysql::MySqlConnection;
use crate::dialect::postgres::{PostgresConnection, SslMode};
use crate::dialect::redis::RedisConnection;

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
async fn redis_live_scan_and_get() {
  if !port_open(6379) {
    return;
  }
  let client = redis::Client::open("redis://127.0.0.1:6379/0").unwrap();
  let mut raw = client.get_multiplexed_async_connection().await.unwrap();
  let _: () = redis::cmd("SET")
    .arg("user:1")
    .arg("ada")
    .query_async(&mut raw)
    .await
    .unwrap();
  let _: () = redis::cmd("HSET")
    .arg("user:1:profile")
    .arg("role")
    .arg("admin")
    .query_async(&mut raw)
    .await
    .unwrap();

  let conn = RedisConnection::new(
    "127.0.0.1".into(),
    "6379".into(),
    String::new(),
    String::new(),
    Some("0".into()),
    None,
  );
  let tree = conn.get_db().await.unwrap();
  assert_eq!(tree.node_type, "root");
  let page = conn
    .paging_query("SELECT * FROM user", Some(10), Some(0))
    .await
    .unwrap();
  assert!(page.batch.num_rows() >= 1);
  let got = conn.query("GET user:1", 0, 0).await.unwrap();
  assert_eq!(got.batch.num_rows(), 1);
  let keys_err = conn.query("KEYS *", 0, 0).await;
  assert!(keys_err.is_err());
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
async fn mongodb_live_query_and_browse() {
  if !port_open(27017) {
    return;
  }
  let client = mongodb::Client::with_uri_str("mongodb://127.0.0.1:27017")
    .await
    .unwrap();
  let coll = client
    .database("duckling")
    .collection::<mongodb::bson::Document>("items");
  let _ = coll.drop().await;
  coll
    .insert_many(vec![
      mongodb::bson::doc! { "id": 1, "name": "a", "score": 1.5 },
      mongodb::bson::doc! { "id": 2, "name": "b", "score": 2.5 },
    ])
    .await
    .unwrap();

  let conn = MongoConnection::new(
    "127.0.0.1".into(),
    "27017".into(),
    String::new(),
    String::new(),
    Some("duckling".into()),
    None,
  );
  let res = conn
    .query("SELECT id, name, score FROM items", 0, 0)
    .await
    .unwrap();
  assert_eq!(res.batch.num_rows(), 2);
  let page = conn
    .paging_query("SELECT id, name FROM items", Some(1), Some(0))
    .await
    .unwrap();
  assert_eq!(page.batch.num_rows(), 1);
  let tree = conn.get_db().await.unwrap();
  assert_eq!(tree.node_type, "root");
  let count = conn.table_row_count("items", "").await.unwrap();
  assert_eq!(count, 2);
  let json = conn
    .query(
      r#"{"collection":"items","filter":{"id":1},"projection":{"name":1}}"#,
      0,
      0,
    )
    .await
    .unwrap();
  assert_eq!(json.batch.num_rows(), 1);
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

#[tokio::test]
async fn elasticsearch_live_search_and_browse() {
  if !port_open(9200) {
    return;
  }
  let conn = ElasticsearchConnection::new(
    "127.0.0.1".into(),
    "9200".into(),
    String::new(),
    String::new(),
    None,
    None,
  );
  let res = conn
    .query("SELECT id, name, score FROM items", 10, 0)
    .await
    .unwrap();
  assert!(res.batch.num_rows() >= 2);
  let tree = conn.get_db().await.unwrap();
  assert_eq!(tree.node_type, "root");
  let count = conn.table_row_count("items", "").await.unwrap();
  assert!(count >= 2);
  let dsl = conn
    .query(r#"{"index":"items","query":{"match_all":{}},"size":1}"#, 0, 0)
    .await
    .unwrap();
  assert_eq!(dsl.batch.num_rows(), 1);
}

#[tokio::test]
async fn cassandra_live_cql_contract() {
  if !port_open(9042) {
    return;
  }
  let conn = CassandraConnection::new(
    "127.0.0.1".into(),
    "9042".into(),
    String::new(),
    String::new(),
    None,
    None,
  );
  let table = crate::dialect::contract::contract_table_name().to_ascii_lowercase();
  conn
    .query(
      "CREATE KEYSPACE IF NOT EXISTS duckling WITH replication = {'class':'SimpleStrategy','replication_factor':1}",
      0,
      0,
    )
    .await
    .ok();
  let create = format!(
    "CREATE TABLE IF NOT EXISTS duckling.{table} (id int PRIMARY KEY, name text, score double)"
  );
  if conn.query(&create, 0, 0).await.is_err() {
    return;
  }
  conn
    .query(
      &format!("INSERT INTO duckling.{table} (id, name, score) VALUES (1, 'a', 1.5)"),
      0,
      0,
    )
    .await
    .unwrap();
  conn
    .query(
      &format!("INSERT INTO duckling.{table} (id, name, score) VALUES (2, 'b', 2.5)"),
      0,
      0,
    )
    .await
    .unwrap();
  let res = conn
    .query(
      &format!("SELECT id, name, score FROM duckling.{table}"),
      0,
      0,
    )
    .await
    .unwrap();
  assert_eq!(res.batch.num_rows(), 2);
  let tree = conn.get_db().await.unwrap();
  assert_eq!(tree.node_type, "root");
  let _ = conn
    .query(&format!("DROP TABLE IF EXISTS duckling.{table}"), 0, 0)
    .await;
}
