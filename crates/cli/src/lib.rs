pub mod app_connections;
pub mod app_data;
pub mod args;
pub mod cli_path;
pub mod conn;
pub mod mcp;
pub mod ops;
pub mod output;
pub mod profiles;
pub mod redact;
pub mod run;
pub mod sql_guard;
pub mod sql_params;
pub mod sql_template;
pub mod workspace;

pub use run::{ensure_cli_console, is_cli_only_bin, run_cli, should_run_cli};

pub const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CLI_NAME: &str = "duckling";
