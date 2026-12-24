pub const KEYRING_SERVICE: &str = "app.duckling.connections";

pub fn init() {
  duckling_core::secret_store::set_keyring_service(KEYRING_SERVICE);
}
