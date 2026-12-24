use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use serde::Deserialize;

const RELEASES_URL: &str = "https://api.github.com/repos/l1xnan/Duckling/releases/latest";
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
  "github.com",
  "objects.githubusercontent.com",
  "release-assets.githubusercontent.com",
];

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
  pub version: String,
  pub gpui_asset_name: Option<String>,
  pub gpui_asset_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
  tag_name: String,
  assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
  name: String,
  browser_download_url: String,
}

pub fn current_version() -> &'static str {
  env!("CARGO_PKG_VERSION")
}

pub fn normalize_version(value: &str) -> String {
  value.trim().trim_start_matches('v').trim_start_matches('V').to_string()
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
  if lower.ends_with(".sig") || lower == "latest.json" {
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

pub fn pick_gpui_asset(assets: &[(String, String)]) -> Option<(String, String)> {
  assets
    .iter()
    .find(|(name, _)| is_gpui_asset_name(name) && name.to_ascii_lowercase().ends_with("x64-setup.exe"))
    .or_else(|| assets.iter().find(|(name, _)| is_gpui_asset_name(name)))
    .cloned()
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

pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
  let client = reqwest::blocking::Client::builder()
    .user_agent("duckling-gpui")
    .timeout(Duration::from_secs(20))
    .build()
    .map_err(|err| err.to_string())?;
  let release: GithubRelease = client
    .get(RELEASES_URL)
    .send()
    .and_then(|resp| resp.error_for_status())
    .map_err(|err| err.to_string())?
    .json()
    .map_err(|err| err.to_string())?;
  let assets: Vec<(String, String)> = release
    .assets
    .into_iter()
    .map(|asset| (asset.name, asset.browser_download_url))
    .collect();
  let gpui_asset = pick_gpui_asset(&assets);
  if let Some((_, url)) = &gpui_asset {
    allowed_download_url(url)?;
  }
  Ok(ReleaseInfo {
    version: normalize_version(&release.tag_name),
    gpui_asset_name: gpui_asset.as_ref().map(|item| item.0.clone()),
    gpui_asset_url: gpui_asset.map(|item| item.1),
  })
}

pub fn download_asset(url: &str, dest: &Path) -> Result<(), String> {
  allowed_download_url(url)?;
  if let Some(parent) = dest.parent() {
    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
  }
  let client = reqwest::blocking::Client::builder()
    .user_agent("duckling-gpui")
    .timeout(Duration::from_secs(300))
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
    .map_err(|err| err.to_string())?;
  let bytes = client
    .get(url)
    .send()
    .and_then(|resp| resp.error_for_status())
    .map_err(|err| err.to_string())?
    .bytes()
    .map_err(|err| err.to_string())?;
  fs::write(dest, bytes).map_err(|err| err.to_string())
}

pub fn installer_path(asset_name: &str) -> Result<PathBuf, String> {
  let name = sanitize_asset_name(asset_name)?;
  Ok(std::env::temp_dir().join("duckling-gpui-updates").join(name))
}

pub fn open_installer(path: &Path) -> Result<(), String> {
  #[cfg(windows)]
  {
    std::process::Command::new("cmd")
      .args(["/C", "start", "", &path.to_string_lossy()])
      .spawn()
      .map_err(|err| err.to_string())?;
    Ok(())
  }
  #[cfg(not(windows))]
  {
    let _ = path;
    Err("opening the installer is supported on Windows".into())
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
    let result = cx
      .background_spawn(async move { download_asset(&url, &dest_clone) })
      .await;
    let _ = handle.update(cx, |_, window, cx| match result {
      Ok(()) => {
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
