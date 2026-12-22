use clap::{Parser, Subcommand};

use crate::conn::ConnFlags;

#[derive(Debug, Parser)]
#[command(
  name = "duckling",
  version,
  about = "Duckling desktop app, CLI, and MCP server for database browsing, SQL, and agent tools"
)]
pub struct Cli {
  #[command(flatten)]
  pub conn: ConnFlags,

  /// Output format: json, table, csv, tsv, markdown. Default: table on a TTY, json otherwise.
  #[arg(long, global = true, env = "DUCKLING_FORMAT")]
  pub format: Option<String>,

  /// Shortcut for `--format json`.
  #[arg(long, global = true)]
  pub json: bool,

  /// Maximum rows returned by query/browse (default 200).
  #[arg(long, global = true, default_value_t = 200)]
  pub limit: usize,

  /// Row offset for query/browse.
  #[arg(long, global = true, default_value_t = 0)]
  pub offset: usize,

  /// Query timeout in milliseconds (default 30000).
  #[arg(long, global = true, default_value_t = 30_000)]
  pub timeout_ms: u64,

  /// Reject write/DDL SQL.
  #[arg(long, global = true)]
  pub read_only: bool,

  /// Allow write/DDL SQL even when the session default is read-only.
  #[arg(long, global = true)]
  pub allow_write: bool,

  /// Print the planned SQL without executing it.
  #[arg(long, global = true)]
  pub dry_run: bool,

  #[command(subcommand)]
  pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
  /// Print CLI version and connector dialects.
  Version,
  /// List supported dialects.
  Dialects,
  /// Check environment, config path, and optional connection.
  Doctor,
  /// List CLI commands and MCP tools for agents.
  Tools,
  /// Test a connection.
  Test,
  /// Show dialect capabilities.
  Capabilities,
  /// List databases / schemas.
  Databases,
  /// Dump the schema tree.
  Schema,
  /// List tables and views.
  Tables,
  /// Show columns for a table.
  Columns {
    #[arg(long)]
    table: String,
    #[arg(long)]
    schema: Option<String>,
  },
  /// List columns for every table.
  AllColumns,
  /// Describe a table (columns, row count, indexes, relations, DDL).
  Describe {
    #[arg(long)]
    table: String,
    #[arg(long)]
    schema: Option<String>,
  },
  /// List indexes for a table.
  Indexes {
    #[arg(long)]
    table: String,
    #[arg(long)]
    schema: Option<String>,
  },
  /// Show CREATE TABLE / view DDL.
  ShowCreate {
    #[arg(long)]
    table: String,
    #[arg(long)]
    schema: Option<String>,
  },
  /// List foreign-key neighbors and join columns.
  RelatedTables {
    #[arg(long)]
    table: String,
    #[arg(long)]
    schema: Option<String>,
  },
  /// Search table names, column names, and comments.
  SearchSchema {
    #[arg(long)]
    pattern: String,
  },
  /// Run SQL. Reads stdin when SQL is `-` or omitted and stdin is piped.
  Query {
    sql: Option<String>,
    #[arg(long)]
    sql_file: Option<String>,
    /// JSON array of `?` placeholder values.
    #[arg(long)]
    params: Option<String>,
  },
  /// Run write/DDL SQL (requires --allow-write).
  Execute {
    sql: Option<String>,
    #[arg(long)]
    sql_file: Option<String>,
    /// JSON array of `?` placeholder values.
    #[arg(long)]
    params: Option<String>,
  },
  /// Browse a table with optional filter / order.
  Browse {
    #[arg(long)]
    table: String,
    #[arg(long = "where")]
    where_: Option<String>,
    #[arg(long)]
    order_by: Option<String>,
    #[arg(long)]
    select_extras: Option<String>,
  },
  /// Count rows in a table.
  Count {
    #[arg(long)]
    table: String,
    #[arg(long = "where")]
    where_: Option<String>,
  },
  /// Sample rows from a table.
  Sample {
    #[arg(long)]
    table: String,
  },
  /// Column profile statistics and top values.
  ProfileColumn {
    #[arg(long)]
    table: String,
    #[arg(long)]
    column: String,
  },
  /// Search for a value across tables.
  Find {
    #[arg(long)]
    value: String,
    #[arg(long, default_value = "")]
    path: String,
  },
  /// List SQL functions.
  Functions,
  /// List files for folder/quack connections.
  Files {
    #[arg(long, default_value = "")]
    path: String,
  },
  /// Export a query to csv/tsv/json/parquet/xlsx.
  Export {
    #[arg(long)]
    sql: Option<String>,
    #[arg(long)]
    sql_file: Option<String>,
    #[arg(long)]
    file: String,
    #[arg(long)]
    export_format: Option<String>,
  },
  /// Drop a table (requires --allow-write).
  DropTable {
    #[arg(long)]
    table: String,
    #[arg(long)]
    schema: Option<String>,
  },
  /// Format SQL.
  Format { sql: Option<String> },
  /// Run EXPLAIN for a statement.
  Explain {
    sql: Option<String>,
    #[arg(long)]
    analyze: bool,
    /// JSON array of `?` placeholder values.
    #[arg(long)]
    params: Option<String>,
  },
  /// Classify SQL without connecting or executing.
  ValidateSql { sql: Option<String> },
  /// Show the current CLI/MCP session flags.
  Session,
  /// Read recent desktop query history from workspace.json.
  QueryHistory,
  /// Read saved desktop SQL bookmarks from workspace.json.
  SavedQueries,
  /// Analyze or expand SQL templates.
  Template {
    #[command(subcommand)]
    action: TemplateCmd,
  },
  /// Manage named connection profiles.
  Profile {
    #[command(subcommand)]
    action: ProfileCmd,
  },
  /// List CLI profiles and saved desktop connections.
  Connections,
  /// Start an MCP server on stdio.
  Mcp {
    /// Default MCP sessions to read-only (default true).
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    mcp_read_only: bool,
  },
}

#[derive(Debug, Subcommand)]
pub enum TemplateCmd {
  Analyze {
    sql: Option<String>,
  },
  Expand {
    sql: Option<String>,
    /// JSON object of variable overrides, e.g. '{"table":["a","b"]}'.
    #[arg(long)]
    vars: Option<String>,
  },
}

#[derive(Debug, Subcommand)]
pub enum ProfileCmd {
  List,
  Show { name: String },
  Add { name: String },
  Remove { name: String },
  Default { name: Option<String> },
}
