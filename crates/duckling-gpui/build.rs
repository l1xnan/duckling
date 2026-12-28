fn main() {
  println!("cargo:rerun-if-changed=../../package.json");
  println!("cargo:rerun-if-changed=packaging/windows/duckling-gpui.rc");
  println!("cargo:rerun-if-changed=Packager.toml");
  println!("cargo:rerun-if-changed=../../src-tauri/icons/icon.ico");

  #[cfg(windows)]
  embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
  let version = product_version();
  let mut parts = version.split('.');
  let major = parts.next().unwrap_or("0");
  let minor = parts.next().unwrap_or("0");
  let patch = parts
    .next()
    .unwrap_or("0")
    .split(|ch: char| !ch.is_ascii_digit())
    .next()
    .unwrap_or("0");
  let macros = [
    format!("DUCKLING_VERSION_MAJOR={major}"),
    format!("DUCKLING_VERSION_MINOR={minor}"),
    format!("DUCKLING_VERSION_PATCH={patch}"),
    format!("DUCKLING_VERSION_STRING=\"{version}\""),
  ];
  embed_resource::compile("packaging/windows/duckling-gpui.rc", macros.as_slice())
    .manifest_optional()
    .unwrap();
}

#[cfg(windows)]
fn product_version() -> String {
  let raw = std::fs::read_to_string("../../package.json").unwrap_or_default();
  raw
    .split("\"version\"")
    .nth(1)
    .and_then(|rest| rest.split('"').nth(1))
    .map(str::trim)
    .filter(|value| !value.is_empty())
    .map(str::to_string)
    .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}
