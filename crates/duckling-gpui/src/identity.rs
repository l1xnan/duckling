use std::path::PathBuf;

pub const APP_ID: &str = "com.duckling.gpui";
pub const KEYRING_SERVICE: &str = "app.duckling.gpui.connections";
pub const TAURI_APP_ID: &str = "com.duckling.dev";
pub const TAURI_KEYRING_SERVICE: &str = duckling_core::secret_store::DEFAULT_KEYRING_SERVICE;

pub fn data_dir() -> PathBuf {
  duckling_core::files::default_data_dir(APP_ID)
}

pub fn tauri_data_dir() -> PathBuf {
  duckling_core::files::default_data_dir(TAURI_APP_ID)
}

pub fn init() {
  duckling_core::secret_store::set_keyring_service(KEYRING_SERVICE);
}
