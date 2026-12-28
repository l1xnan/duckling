# duckling-gpui — native Duckling shell

This crate is the experimental gpui-kit desktop shell (`duckling-gpui`). It is a parallel UI, not a replacement for the Tauri app.

## Own this tree

- UI, settings, persistence, and i18n for the native shell live here: `src/`, `locales/ui.yml`.
- App identity lives in `src/identity.rs`: data dir `com.duckling.gpui`, keyring service `app.duckling.gpui.connections`.
- Call shared backend through `duckling-core` and `connector`. Do not import `src-tauri` or the React `src/` tree.

## Do not touch unless the task is shared backend work

- Tauri / React: `src/`, `src-tauri/`, `tests/`, Lingui catalogs.
- Shared crates: `crates/duckling-core/`, `crates/connector/` — change these only when both shells need the same backend behavior.

## Commands

```bash
cargo run -p duckling-gpui --target-dir target-gpui
cargo run -p duckling-gpui --target-dir target-gpui -- path/to/data.duckdb
cargo run -p duckling-gpui --target-dir target-gpui -- mcp
cargo check -p duckling-gpui --target-dir target-gpui
cargo test -p duckling-gpui --target-dir target-gpui
```

Build the native shell into `target-gpui/` so it does not share `target/` with the Tauri app.

UI tests use `gpui-kit` `test-support` from `[dev-dependencies]`. Drive a debug build without moving the system pointer:

```bash
GPUI_KIT_DRIVER=stdin cargo run -p duckling-gpui --features driver --target-dir target-gpui
```

Send one driver command per line (`windows`, `find id:welcome-sql`, `click id:welcome-sql`, `screenshot out.png`). Prefer `cargo test` for behavior that must stay correct.

User-facing native docs: `website/docs/{en,zh}/development/gpui.mdx`.

## Packaging

Installers are built with `cargo-packager` 0.11.8 and `Packager.toml`. Product version comes from the repo `package.json`; run `packaging/sync-version.sh` before packaging. Stage the DuckDB runtime with `packaging/stage-runtime.sh`, then write checksums with `packaging/checksums.sh`.

`cargo build --target <triple>` writes the binary to `target-gpui/<triple>/release`. A host build without `--target` writes to `target-gpui/release`. cargo-packager 0.11.8 ignores `--binaries-dir` and reads `binariesDir` from `Packager.toml`; `stage-runtime.sh` rewrites that field to `PACKAGER_BINARIES_DIR` (default `target-gpui/release`).

Windows icon and version metadata are still embedded by `build.rs` and `packaging/windows/duckling-gpui.rc`.

`src/update.rs` matches these cargo-packager 0.11.8 asset names:

- `Duckling GPUI_<version>_aarch64.dmg` / `Duckling GPUI_<version>_x64.dmg`
- `duckling-gpui_<version>_x64-setup.exe`
- `duckling-gpui_<version>_x86_64.AppImage` / `duckling-gpui_<version>_amd64.deb`
- `SHA256SUMS.txt` and `<asset>.sha256`

CI: `.github/workflows/gpui-release.yml` (`workflow_dispatch` or `gpui-v*` tags). Do not reuse Tauri `v*` tags.
