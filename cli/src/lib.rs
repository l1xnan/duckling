pub mod args;
pub mod conn;
pub mod mcp;
pub mod ops;
pub mod output;
pub mod profiles;
pub mod redact;
pub mod sql_guard;
pub mod sql_template;

pub const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CLI_NAME: &str = "duckling-cli";
