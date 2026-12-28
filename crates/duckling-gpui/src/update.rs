use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const RELEASES_URL: &str = "https://api.github.com/repos/l1xnan/Duckling/releases?per_page=100";
const RELEASES_PAGE: &str = "https://github.com/l1xnan/duckling/releases";
const PACKAGE_JSON: &str = include_str!("../../../package.json");
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
  "github.com",
  "objects.githubusercontent.com",
  "release-assets.githubusercontent.com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOs {
  Windows,
  Macos,
  Linux,
  Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateArch {
  X64,
  Aarch64,
  Other,
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
  pub version: String,
  pub html_url: String,
  pub gpui_asset_name: Option<String>,
  pub gpui_asset_url: Option<String>,
  pub gpui_asset_digest: Option<String>,
  pub checksum_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
  tag_name: String,
  #[serde(default)]
  html_url: String,
  assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
  name: String,
  browser_download_url: String,
  #[serde(default)]
  digest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DownloadOpen {
  Installer,
  Folder,
}

pub fn current_os() -> UpdateOs {
  if cfg!(target_os = "windows") {
    UpdateOs::Windows
  } else if cfg!(target_os = "macos") {
    UpdateOs::Macos
  } else if cfg!(target_os = "linux") {
    UpdateOs::Linux
  } else {
    UpdateOs::Other
  }
}

pub fn current_arch() -> UpdateArch {
  if cfg!(target_arch = "x86_64") {
    UpdateArch::X64
  } else if cfg!(target_arch = "aarch64") {
    UpdateArch::Aarch64
  } else {
    UpdateArch::Other
  }
}

pub fn current_version() -> &'static str {
  static VERSION: OnceLock<String> = OnceLock::new();
  VERSION.get_or_init(|| {
    serde_json::from_str::<serde_json::Value>(PACKAGE_JSON)
      .ok()
      .and_then(|value| value.get("version")?.as_str().map(str::to_string))
      .filter(|value| !value.is_empty())
      .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
  })
}

pub fn normalize_version(value: &str) -> String {
  let trimmed = value.trim();
  let without_gpui = trimmed
    .strip_prefix("gpui-")
    .or_else(|| trimmed.strip_prefix("GPUI-"))
    .or_else(|| trimmed.strip_prefix("Gpui-"))
    .unwrap_or(trimmed);
  without_gpui
    .trim_start_matches('v')
    .trim_start_matches('V')
    .to_string()
}

pub fn is_gpui_release_tag(tag: &str) -> bool {
  let lower = tag.trim().to_ascii_lowercase();
  lower.starts_with("gpui-v") || lower.starts_with("gpui-")
}

pub fn parse_version(value: &str) -> Option<(u64, u64, u64)> {
  let normalized = normalize_version(value);
  let mut parts = normalized.split('.');
  let major = parts.next()?.parse().ok()?;
  let minor = parts.next().unwrap_or("0").parse().ok()?;
  let patch = parts
    .next()
    .unwrap_or("0")
    .split(|ch: char| !ch.is_ascii_digit())
    .next()
    .unwrap_or("0")
    .parse()
    .ok()?;
  Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
  match (parse_version(latest), parse_version(current)) {
    (Some(latest), Some(current)) => latest > current,
    _ => normalize_version(latest) != normalize_version(current),
  }
}

pub fn versions_match(left: &str, right: &str) -> bool {
  match (parse_version(left), parse_version(right)) {
    (Some(left), Some(right)) => left == right,
    _ => normalize_version(left) == normalize_version(right),
  }
}

pub fn is_gpui_asset_name(name: &str) -> bool {
  let lower = name.to_ascii_lowercase();
  if lower.ends_with(".sig") || lower == "latest.json" || is_checksum_asset_name(&lower) {
    return false;
  }
  lower.contains("gpui")
    && (lower.ends_with(".exe")
      || lower.ends_with(".msi")
      || lower.ends_with(".zip")
      || lower.ends_with(".dmg")
      || lower.ends_with(".appimage")
      || lower.ends_with(".deb")
      || lower.ends_with(".rpm"))
}

fn is_checksum_asset_name(lower: &str) -> bool {
  lower == "sha256sums"
    || lower == "sha256sums.txt"
    || lower == "checksums.txt"
    || lower == "checksums.sha256"
    || lower.ends_with(".sha256")
}

fn name_has_os_token(lower: &str, os: UpdateOs) -> bool {
  match os {
    UpdateOs::Windows => lower.contains("windows") || lower.contains("win64") || lower.contains("win32"),
    UpdateOs::Macos => lower.contains("macos") || lower.contains("darwin") || lower.contains("osx"),
    UpdateOs::Linux => lower.contains("linux"),
    UpdateOs::Other => false,
  }
}

fn asset_os(name: &str) -> Option<UpdateOs> {
  let lower = name.to_ascii_lowercase();
  if lower.ends_with(".exe") || lower.ends_with(".msi") {
    Some(UpdateOs::Windows)
  } else if lower.ends_with(".dmg") {
    Some(UpdateOs::Macos)
  } else if lower.ends_with(".appimage") || lower.ends_with(".deb") || lower.ends_with(".rpm") {
    Some(UpdateOs::Linux)
  } else if lower.ends_with(".zip") {
    if name_has_os_token(&lower, UpdateOs::Windows) {
      Some(UpdateOs::Windows)
    } else if name_has_os_token(&lower, UpdateOs::Macos) {
      Some(UpdateOs::Macos)
    } else if name_has_os_token(&lower, UpdateOs::Linux) {
      Some(UpdateOs::Linux)
    } else {
      None
    }
  } else {
    None
  }
}

fn name_has_arch(name: &str, arch: UpdateArch) -> bool {
  let lower = name.to_ascii_lowercase();
  match arch {
    UpdateArch::X64 => {
      lower.contains("x64")
        || lower.contains("x86_64")
        || lower.contains("amd64")
        || lower.contains("win64")
    }
    UpdateArch::Aarch64 => lower.contains("aarch64") || lower.contains("arm64"),
    UpdateArch::Other => false,
  }
}

fn name_has_any_arch(name: &str) -> bool {
  name_has_arch(name, UpdateArch::X64) || name_has_arch(name, UpdateArch::Aarch64)
}

fn asset_matches_platform(name: &str, os: UpdateOs, arch: UpdateArch) -> bool {
  if !is_gpui_asset_name(name) {
    return false;
  }
  if let Some(asset_os) = asset_os(name) {
    if asset_os != os {
      return false;
    }
  } else {
    return false;
  }
  if name_has_any_arch(name) {
    name_has_arch(name, arch)
  } else {
    true
  }
}

fn asset_rank(name: &str, os: UpdateOs) -> u8 {
  let lower = name.to_ascii_lowercase();
  match os {
    UpdateOs::Windows => {
      if lower.ends_with("setup.exe") || lower.ends_with(".exe") {
        0
      } else if lower.ends_with(".msi") {
        1
      } else {
        2
      }
    }
    UpdateOs::Macos => {
      if lower.ends_with(".dmg") {
        0
      } else {
        1
      }
    }
    UpdateOs::Linux => {
      if lower.ends_with(".appimage") {
        0
      } else if lower.ends_with(".deb") {
        1
      } else if lower.ends_with(".rpm") {
        2
      } else {
        3
      }
    }
    UpdateOs::Other => 9,
  }
}

pub fn pick_gpui_asset(assets: &[(String, String)]) -> Option<(String, String)> {
  pick_gpui_asset_for(assets, current_os(), current_arch())
}

pub fn pick_gpui_asset_for(
  assets: &[(String, String)],
  os: UpdateOs,
  arch: UpdateArch,
) -> Option<(String, String)> {
  assets
    .iter()
    .filter(|(name, _)| asset_matches_platform(name, os, arch))
    .min_by_key(|(name, _)| asset_rank(name, os))
    .cloned()
}

pub fn parse_sha256_digest(value: &str) -> Option<String> {
  let trimmed = value.trim();
  let hex = trimmed
    .strip_prefix("sha256:")
    .or_else(|| trimmed.strip_prefix("SHA256:"))
    .unwrap_or(trimmed)
    .trim();
  if hex.len() == 64 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
    Some(hex.to_ascii_lowercase())
  } else {
    None
  }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
  let digest = Sha256::digest(bytes);
  digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn verify_sha256(bytes: &[u8], expected: &str) -> Result<(), String> {
  let expected = parse_sha256_digest(expected).ok_or_else(|| "update checksum is not a SHA-256 hex digest".to_string())?;
  let actual = sha256_hex(bytes);
  if actual == expected {
    Ok(())
  } else {
    Err("downloaded update failed SHA-256 verification".into())
  }
}

pub fn checksum_from_sums(text: &str, asset_name: &str) -> Option<String> {
  for line in text.lines() {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
      continue;
    }
    let mut parts = line.split_whitespace();
    let Some(first) = parts.next() else {
      continue;
    };
    let Some(second) = parts.next() else {
      if let Some((name, digest)) = line.split_once('=') {
        if name.trim().eq_ignore_ascii_case(asset_name) {
          return parse_sha256_digest(digest);
        }
      }
      continue;
    };
    if first.eq_ignore_ascii_case(asset_name) {
      return parse_sha256_digest(second);
    }
    let file = second.trim_start_matches('*');
    if file.eq_ignore_ascii_case(asset_name) || file.ends_with(&format!("/{asset_name}")) {
      return parse_sha256_digest(first);
    }
  }
  None
}

fn pick_checksum_asset(assets: &[GithubAsset], gpui_asset_name: Option<&str>) -> Option<String> {
  if let Some(name) = gpui_asset_name {
    let sidecar = format!("{name}.sha256");
    if let Some(asset) = assets.iter().find(|asset| asset.name.eq_ignore_ascii_case(&sidecar)) {
      return Some(asset.browser_download_url.clone());
    }
  }
  assets.iter().find_map(|asset| {
    let lower = asset.name.to_ascii_lowercase();
    if lower == "sha256sums" || lower == "sha256sums.txt" || lower == "checksums.txt" || lower == "checksums.sha256"
    {
      Some(asset.browser_download_url.clone())
    } else {
      None
    }
  })
}

pub fn allowed_download_url(url: &str) -> Result<(), String> {
  let Some(rest) = url.strip_prefix("https://") else {
    return Err("update download URL must use https".into());
  };
  let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
  if authority.is_empty() || authority.contains('@') {
    return Err("update download URL host is not allowed".into());
  }
  let host = authority.split(':').next().unwrap_or("").trim_end_matches('.');
  if ALLOWED_DOWNLOAD_HOSTS
    .iter()
    .any(|allowed| host.eq_ignore_ascii_case(allowed))
  {
    Ok(())
  } else {
    Err("update download URL host is not allowed".into())
  }
}

pub fn sanitize_asset_name(name: &str) -> Result<String, String> {
  let name = name.trim();
  if name.is_empty() {
    return Err("update asset name is empty".into());
  }
  if name.contains("..")
    || name.contains('/')
    || name.contains('\\')
    || Path::new(name).is_absolute()
    || Path::new(name)
      .file_name()
      .and_then(|file| file.to_str())
      != Some(name)
  {
    return Err("update asset name is not a single filename".into());
  }
  Ok(name.to_string())
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
  reqwest::blocking::Client::builder()
    .user_agent("duckling-gpui")
    .timeout(Duration::from_secs(timeout_secs))
    .redirect(reqwest::redirect::Policy::custom(|attempt| {
      if attempt.previous().len() >= 8 {
        return attempt.error("too many update download redirects");
      }
      match allowed_download_url(attempt.url().as_str()) {
        Ok(()) => attempt.follow(),
        Err(err) => attempt.error(err),
      }
    }))
    .build()
    .map_err(|err| err.to_string())
}

fn release_info_from_github(release: GithubRelease) -> Result<ReleaseInfo, String> {
  let assets: Vec<(String, String)> = release
    .assets
    .iter()
    .map(|asset| (asset.name.clone(), asset.browser_download_url.clone()))
    .collect();
  let gpui_asset = pick_gpui_asset(&assets);
  if let Some((_, url)) = &gpui_asset {
    allowed_download_url(url)?;
  }
  let digest = gpui_asset.as_ref().and_then(|(name, _)| {
    release
      .assets
      .iter()
      .find(|asset| asset.name == *name)
      .and_then(|asset| asset.digest.as_deref())
      .and_then(parse_sha256_digest)
  });
  let checksum_url = pick_checksum_asset(&release.assets, gpui_asset.as_ref().map(|item| item.0.as_str()));
  if let Some(url) = &checksum_url {
    allowed_download_url(url)?;
  }
  Ok(ReleaseInfo {
    version: normalize_version(&release.tag_name),
    html_url: if release.html_url.trim().is_empty() {
      RELEASES_PAGE.to_string()
    } else {
      release.html_url
    },
    gpui_asset_name: gpui_asset.as_ref().map(|item| item.0.clone()),
    gpui_asset_url: gpui_asset.map(|item| item.1),
    gpui_asset_digest: digest,
    checksum_url,
  })
}

fn pick_gpui_release(releases: Vec<GithubRelease>) -> Option<GithubRelease> {
  releases.into_iter().find(|release| {
    is_gpui_release_tag(&release.tag_name)
      || release.assets.iter().any(|asset| is_gpui_asset_name(&asset.name))
  })
}

pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
  let client = reqwest::blocking::Client::builder()
    .user_agent("duckling-gpui")
    .timeout(Duration::from_secs(20))
    .build()
    .map_err(|err| err.to_string())?;
  let releases: Vec<GithubRelease> = client
    .get(RELEASES_URL)
    .send()
    .and_then(|resp| resp.error_for_status())
    .map_err(|err| err.to_string())?
    .json()
    .map_err(|err| err.to_string())?;
  let release = pick_gpui_release(releases).ok_or_else(|| "no GPUI GitHub release is published yet".to_string())?;
  release_info_from_github(release)
}

fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
  allowed_download_url(url)?;
  let bytes = http_client(300)?
    .get(url)
    .send()
    .and_then(|resp| resp.error_for_status())
    .map_err(|err| err.to_string())?
    .bytes()
    .map_err(|err| err.to_string())?;
  Ok(bytes.to_vec())
}

pub fn download_asset(url: &str, dest: &Path) -> Result<Vec<u8>, String> {
  if let Some(parent) = dest.parent() {
    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
  }
  let bytes = download_bytes(url)?;
  fs::write(dest, &bytes).map_err(|err| err.to_string())?;
  Ok(bytes)
}

fn expected_checksum(release: &ReleaseInfo, asset_name: &str) -> Result<Option<String>, String> {
  if let Some(digest) = &release.gpui_asset_digest {
    return Ok(Some(digest.clone()));
  }
  let Some(url) = &release.checksum_url else {
    return Ok(None);
  };
  let text = String::from_utf8(download_bytes(url)?).map_err(|err| err.to_string())?;
  if let Some(digest) = checksum_from_sums(&text, asset_name) {
    return Ok(Some(digest));
  }
  if release
    .checksum_url
    .as_deref()
    .is_some_and(|checksum_url| checksum_url.to_ascii_lowercase().ends_with(".sha256"))
  {
    return Ok(parse_sha256_digest(text.trim()));
  }
  Ok(None)
}

pub fn installer_path(asset_name: &str) -> Result<PathBuf, String> {
  let name = sanitize_asset_name(asset_name)?;
  Ok(std::env::temp_dir().join("duckling-gpui-updates").join(name))
}

fn open_path(path: &Path) -> Result<(), String> {
  open::that(path).map_err(|err| err.to_string())
}

fn open_url(url: &str) -> Result<(), String> {
  open::that(url).map_err(|err| err.to_string())
}

#[cfg(unix)]
fn make_executable_if_needed(path: &Path) {
  let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
    return;
  };
  if !name.to_ascii_lowercase().ends_with(".appimage") {
    return;
  }
  if let Ok(meta) = fs::metadata(path) {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = meta.permissions();
    perms.set_mode(0o755);
    let _ = fs::set_permissions(path, perms);
  }
}

pub fn open_installer(path: &Path) -> Result<(), String> {
  #[cfg(unix)]
  make_executable_if_needed(path);
  open_path(path)
}

fn download_and_prepare(release: &ReleaseInfo, dest: &Path) -> Result<DownloadOpen, String> {
  let url = release
    .gpui_asset_url
    .as_deref()
    .ok_or_else(|| "no GPUI update asset is available for this platform".to_string())?;
  let asset_name = release
    .gpui_asset_name
    .as_deref()
    .ok_or_else(|| "no GPUI update asset is available for this platform".to_string())?;
  let bytes = download_asset(url, dest)?;
  match expected_checksum(release, asset_name)? {
    Some(expected) => {
      if let Err(err) = verify_sha256(&bytes, &expected) {
        let _ = fs::remove_file(dest);
        return Err(err);
      }
      Ok(DownloadOpen::Installer)
    }
    None => Ok(DownloadOpen::Folder),
  }
}

pub fn check_for_updates(window: &mut Window, cx: &mut App) {
  window.push_notification(
    (
      NotificationType::Info,
      rust_i18n::t!("app.update_checking").to_string(),
    ),
    cx,
  );
  let handle = window.window_handle();
  cx.spawn(async move |cx| {
    let result = cx
      .background_spawn(async { fetch_latest_release() })
      .await;
    let _ = handle.update(cx, |_, window, cx| match result {
      Ok(release) => show_update_result(release, window, cx),
      Err(err) => {
        window.push_notification(
          (
            NotificationType::Error,
            rust_i18n::t!("app.update_check_failed", error = err).to_string(),
          ),
          cx,
        );
      }
    });
  })
  .detach();
}

fn show_update_result(release: ReleaseInfo, window: &mut Window, cx: &mut App) {
  let current = current_version().to_string();
  let latest = release.version.clone();
  let has_gpui_build = release.gpui_asset_name.is_some() && release.gpui_asset_url.is_some();
  let matching_build = has_gpui_build && versions_match(&latest, &current);
  let summary = if has_gpui_build {
    rust_i18n::t!(
      "app.update_gpui_status",
      latest = latest.clone(),
      current = current.clone(),
      matching = if matching_build {
        rust_i18n::t!("app.update_matching_yes").to_string()
      } else {
        rust_i18n::t!("app.update_matching_no").to_string()
      }
    )
    .to_string()
  } else {
    rust_i18n::t!(
      "app.update_no_gpui_build",
      latest = latest.clone(),
      current = current.clone()
    )
    .to_string()
  };
  window.push_notification(
    (
      if has_gpui_build && is_newer(&latest, &current) {
        NotificationType::Info
      } else {
        NotificationType::Success
      },
      summary.clone(),
    ),
    cx,
  );
  let can_download = has_gpui_build && is_newer(&latest, &current);
  let can_open_release = !can_download && is_newer(&latest, &current);
  window.open_dialog(cx, move |dialog, _, _| {
    let release = release.clone();
    let mut dialog = dialog
      .title(rust_i18n::t!("app.check_updates").to_string())
      .w(px(460.))
      .child(summary.clone());
    if can_download {
      dialog = dialog.footer(
        DialogFooter::new()
          .child(
            Button::new("update-later")
              .label(rust_i18n::t!("app.cancel").to_string())
              .on_click(|_, window, cx| window.close_dialog(cx)),
          )
          .child(
            Button::new("update-download")
              .primary()
              .label(rust_i18n::t!("app.download_update").to_string())
              .on_click({
                let release = release.clone();
                move |_, window, cx| {
                  window.close_dialog(cx);
                  start_download(release.clone(), window, cx);
                }
              }),
          ),
      );
    } else if can_open_release {
      dialog = dialog.footer(
        DialogFooter::new()
          .child(
            Button::new("update-later")
              .label(rust_i18n::t!("app.cancel").to_string())
              .on_click(|_, window, cx| window.close_dialog(cx)),
          )
          .child(
            Button::new("update-open-release")
              .primary()
              .label(rust_i18n::t!("app.update_open_release").to_string())
              .on_click({
                let url = release.html_url.clone();
                move |_, window, cx| {
                  window.close_dialog(cx);
                  if let Err(err) = open_url(&url) {
                    window.push_notification(
                      (
                        NotificationType::Error,
                        rust_i18n::t!("app.update_download_failed", error = err).to_string(),
                      ),
                      cx,
                    );
                  }
                }
              }),
          ),
      );
    }
    dialog
  });
}

fn start_download(release: ReleaseInfo, window: &mut Window, cx: &mut App) {
  let Some(asset_name) = release.gpui_asset_name.clone() else {
    window.push_notification(
      (
        NotificationType::Error,
        rust_i18n::t!(
          "app.update_no_gpui_build",
          latest = release.version.clone(),
          current = current_version().to_string()
        )
        .to_string(),
      ),
      cx,
    );
    return;
  };
  let Some(url) = release.gpui_asset_url.clone() else {
    return;
  };
  if let Err(err) = allowed_download_url(&url).and_then(|_| sanitize_asset_name(&asset_name).map(|_| ())) {
    window.push_notification(
      (
        NotificationType::Error,
        rust_i18n::t!("app.update_download_failed", error = err).to_string(),
      ),
      cx,
    );
    return;
  }
  window.push_notification(
    (
      NotificationType::Info,
      rust_i18n::t!("app.update_downloading").to_string(),
    ),
    cx,
  );
  let handle = window.window_handle();
  cx.spawn(async move |cx| {
    let dest = match installer_path(&asset_name) {
      Ok(path) => path,
      Err(err) => {
        let _ = handle.update(cx, |_, window, cx| {
          window.push_notification(
            (
              NotificationType::Error,
              rust_i18n::t!("app.update_download_failed", error = err).to_string(),
            ),
            cx,
          );
        });
        return;
      }
    };
    let dest_clone = dest.clone();
    let release_clone = release.clone();
    let result = cx
      .background_spawn(async move { download_and_prepare(&release_clone, &dest_clone) })
      .await;
    let _ = handle.update(cx, |_, window, cx| match result {
      Ok(DownloadOpen::Installer) => {
        if let Err(err) = open_installer(&dest) {
          window.push_notification(
            (
              NotificationType::Error,
              rust_i18n::t!("app.update_download_failed", error = err).to_string(),
            ),
            cx,
          );
          return;
        }
        window.push_notification(
          (
            NotificationType::Success,
            rust_i18n::t!("app.update_downloaded").to_string(),
          ),
          cx,
        );
      }
      Ok(DownloadOpen::Folder) => {
        let folder = dest.parent().unwrap_or(dest.as_path());
        if let Err(err) = open_path(folder) {
          window.push_notification(
            (
              NotificationType::Error,
              rust_i18n::t!("app.update_download_failed", error = err).to_string(),
            ),
            cx,
          );
          return;
        }
        window.push_notification(
          (
            NotificationType::Warning,
            rust_i18n::t!("app.update_downloaded_unverified").to_string(),
          ),
          cx,
        );
      }
      Err(err) => {
        window.push_notification(
          (
            NotificationType::Error,
            rust_i18n::t!("app.update_download_failed", error = err).to_string(),
          ),
          cx,
        );
      }
    });
  })
  .detach();
}
