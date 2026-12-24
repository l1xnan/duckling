# AGENTS.md — Duckling contributor / AI coding guide

This file is the source of truth for **how to change this repo**. Prefer matching existing patterns over inventing new stacks.

## Project snapshot

Duckling ships as a **Tauri 2** desktop app for browsing files/databases and running SQL. The repo also contains an experimental **gpui-kit** native shell. The two UIs coexist; each shell owns its own tree.

| Layer | Stack |
|-------|--------|
| Frontend | React 19, TypeScript, Vite 8, path alias `@/` → `src/` |
| UI | Tailwind CSS **v4**, shadcn-style components (**Base UI** / `components.json` style `base-vega`), Lucide icons |
| State | Zustand (persist) + Jotai; dual-write durable config via `@tauri-apps/plugin-store` |
| i18n | **Lingui** (`en` source, `zh-CN`) |
| Editor / grid | Monaco, VisActor VTable |
| Backend | Rust workspace: `src-tauri` (Tauri commands) + `crates/duckling-core` (shared query/session/secrets/files) + `crates/connector` (DB dialects) + `crates/cli` (shared by the `duckling` GUI/CLI/MCP binary) |
| Native shell | `crates/duckling-gpui` (`duckling-gpui`) — see [`crates/duckling-gpui/AGENTS.md`](crates/duckling-gpui/AGENTS.md) |
| Package manager | **pnpm only** (`pnpm-lock.yaml`) |

### Ownership — keep the two shells apart

| Change | Edit only |
|--------|-----------|
| Tauri / React UI, stores, Tauri commands | `src/`, `src-tauri/`, `tests/` |
| gpui-kit native UI | `crates/duckling-gpui/` |
| Shared query, secrets, files, dialects | `crates/duckling-core/`, `crates/connector/` |
| Product docs | `website/docs/{en,zh}/` — Tauri features stay on feature pages; native shell stays on `development/gpui.mdx` |

- Do not put GPUI code, locales, or assets in `src/` or `src-tauri/`.
- Do not put Tauri / React code in `crates/duckling-gpui/`.
- Do not put shell-specific app IDs, windowing, or UI state in `duckling-core`.
- Tauri data dir: `com.duckling.dev`. GPUI data dir: `com.duckling.gpui`. Keyring services are also separate.
- Tauri / shared crates build into `target/`. The native shell builds into `target-gpui/` so a running GPUI process does not lock Tauri artifacts.

## Commands (always use these)

```bash
pnpm install              # never npm/yarn for app deps
pnpm dev                  # Vite only (web preview)
pnpm tauri dev            # full desktop app
pnpm build                # frontend production build
pnpm tauri build          # installable app
pnpm tauri build --features duckdb-bundled --config src-tauri/tauri.bundled.conf.json  # compile DuckDB from source
pnpm test                 # Vitest (tests/ + co-located *.test.ts)
pnpm lint                 # tsc -- typecheck
pnpm i18n:extract         # lingui extract --clean
pnpm i18n:compile         # compile catalogs (generated .mjs is gitignored)
```

Rust:

```bash
cargo check --manifest-path src-tauri/Cargo.toml
# or from workspace root after install:
cargo test -p connector   # when changing connector
cargo test -p duckling-core # shared backend
cargo test -p duckling-cli # CLI / MCP
cargo check -p duckling-gpui --target-dir target-gpui # when changing the native shell
cargo test -p duckling-gpui --target-dir target-gpui  # native shell unit / UI tests
```

After non-trivial TS changes: run **`pnpm lint`** and relevant **`pnpm test`**.  
After user-visible string changes: **`pnpm i18n:extract`**, fill **zh-CN**, then **`pnpm i18n:compile`**.  
After user-facing feature changes: **update the docs** in the same task (see [Documentation](#documentation--keep-in-sync-with-features)).

## Package management

- Use **pnpm** for all frontend dependencies and scripts.
- Do not introduce `package-lock.json` / `yarn.lock` for the app.
- Prefer existing deps (`radash`, `es-toolkit`, `nanoid`, `zod`, `sonner`) before adding new ones.
- UI primitives: **do not edit** `@/components/ui/*` (upstream shadcn/Base UI). App-specific styling and behavior go in `@/components/custom/ui/*` (and `src/styles.css` for global slot overrides). Do not reintroduce Radix if Base UI already covers the case.

## TypeScript / React conventions

- Path alias: `@/...` (see `vite.config.ts`).
- Prefer functional components and existing store hooks (`useTabsStore`, `useSettingStore`, workspace atoms, etc.).
- **Do not add comments** unless the user asks or the logic is non-obvious and has no better name.
- Match local style: imports, naming, file placement.
- Toasts: `sonner` (`toast.success` / `toast.error`).
- Hotkeys: register in `src/hotkeys/registry.ts` and wire via `useAppHotkey` / Monaco actions as existing code does.

### Layout / flex (common pitfall)

Nested flex + scroll/canvas areas need **`min-h-0 min-w-0 overflow-hidden`** on the chain so children can shrink.  
Result grids (VTable) and split panes are sensitive to missing containment and **subpixel** width; see `tableSizeAntiJitter` on ListTable options when touching tables.

## Tailwind CSS v4

This project uses **Tailwind v4** via `@tailwindcss/vite` and CSS-first config in `src/app/globals.css`.

**Do:**

- Use `@import 'tailwindcss'`, `@theme { ... }`, `@plugin`, `@custom-variant` as in `globals.css`.
- Prefer utility classes already used in the codebase (`size-*`, `min-h-0`, `bg-background`, `text-muted-foreground`, `ring-foreground/10`, etc.).
- Use design tokens / CSS variables from `@theme` and existing shadcn tokens.
- Compose classes with `cn()` from `@/lib/utils`.

**Do not:**

- Add or revive a classic **`tailwind.config.js` / v3-style** config as the source of truth.
- Use deprecated v3-only patterns when a v4 equivalent exists (e.g. avoid inventing new `@tailwind base/components/utilities` pipelines).
- Hard-code one-off colors that ignore theme tokens unless matching nearby code.

## Internationalization (Lingui) — mandatory for UI text

User-visible English strings must go through Lingui.

| Context | API |
|---------|-----|
| JSX text | `<Trans>...</Trans>` from `@lingui/react/macro` |
| Attributes / non-JSX | `const { t } = useLingui()` then `t\`...\`` |
| Module-level labels | `msg\`...\`` from `@lingui/core/macro` + `_(msg)` at render |

Rules:

1. Import macros from **`@lingui/react/macro`** / **`@lingui/core/macro`** (not bare `@lingui/react` for `Trans`/`t`).
2. After adding/changing copy: `pnpm i18n:extract`, translate empty `msgstr` in `src/locales/zh-CN/messages.po`, then `pnpm i18n:compile`.
3. **Commit `.po` files only.** Compiled `src/locales/**/*.mjs` are gitignored.
4. Source locale is **en**; always fill **zh-CN** for new messages (do not leave `msgstr ""` for shipped UI).
5. Prefer clear message text; avoid complex expressions inside macros (extract placeholders cleanly).

## Testing

- Framework: **Vitest** (`pnpm test`). Config lives in `vite.config.ts` (`globals: true`, `environment: 'node'`).
- Place unit tests under **`tests/`** (preferred for stores/libs) or co-located `*.test.ts` when matching existing patterns (`src/ast`, etc.).
- Mock `localStorage` / Tauri `invoke` like existing tests (`tests/tabsStore.test.ts`, `tests/scratchSql.test.ts`).
- When changing behavior in stores, SQL helpers, migration, or IPC wrappers: **add or update tests**.
- Do not rely only on manual checks for pure logic.

## Persistence & secrets (do not regress)

Durable app data lives under the Tauri **app data dir** (Windows: `%APPDATA%\com.duckling.dev\`).

| Data | Mechanism |
|------|-----------|
| Settings | `settings.json` via `tauriFileStorage` |
| Connections (no secrets) | `connections.json` |
| SSH profiles (no secrets) | `ssh-profiles.json` |
| Tabs / layout | `tabs.json` |
| SQL editor scroll / cursor | `editor-view-state.json` |
| Folders, bookmarks, runs, favorites | `workspace.json` |
| Scratch SQL | `scratch/{id}.sql` |
| Secrets | OS keyring + vault under app data — **never** put passwords in connections JSON or logs |

- Prefer **`createTauriFileStorage`** dual-write (file + localStorage backup) for new durable zustand state.
- Scratch SQL: disk is source of truth; debounce writes; flush on unmount.
- Folder SQL files: **explicit Save** (not auto-write) unless product requirements change.
- Never commit secrets, tokens, or real connection passwords.

## Frontend structure (where to put code)

```
src/
  api.ts              # Tauri invoke wrappers
  components/         # UI (ui/ = primitives, custom/, editor/, tables/, views/)
  pages/              # Feature screens (editor, sidebar, settings)
  stores/             # Zustand / Jotai / tauri storage adapters
  lib/                # Pure helpers (sql, scratch, history, …)
  hotkeys/            # Registry + bindings
  locales/            # Lingui catalogs (.po)
src-tauri/src/cmd/    # Tauri commands (thin wrappers over duckling-core)
crates/duckling-core/ # Shared backend: query/session, secrets, files, SQL templates
crates/connector/     # Rust DB connectors
crates/cli/           # CLI/MCP implementation used by `duckling`
crates/duckling-gpui/ # Experimental gpui-kit native shell
tests/                # Vitest suite
```

- New Tauri commands: implement shared logic in `duckling-core` when it is not Tauri-specific, wrap it in `src-tauri`, register in `main.rs`, and expose thin wrappers in `src/api.ts`.
- Keep IPC DTOs serializable and free of secrets unless going through `secret_store`.
- `src-tauri` keeps window, updater, `cli_path`, diagnostics, and `#[tauri::command]` wrappers. Query, session, secrets, scratch, and SQL templates live in `duckling-core`.
- Native UI work stays in `crates/duckling-gpui/`. Shared backend work stays in `crates/duckling-core/` or `crates/connector/`.

## Rust conventions

- Workspace members: `src-tauri`, `crates/connector`, `crates/duckling-core`, `crates/cli`, `crates/duckling-gpui`.
- Prefer small, tested pure functions in `connector` for dialect SQL/behavior.
- `duckling-core` owns connection sessions, editor `schema` wrapping, Path-based secrets/scratch, and SQL templates.
- Keep `src-tauri` as a thin Tauri wrapper. Keep `duckling-gpui` as a thin native wrapper. Put reusable backend logic in `duckling-core`.
- Log with existing `log` macros; do not print secrets.
- Sanitize filenames/ids before writing under app data (see scratch / vault helpers).

## Documentation — keep in sync with features

User-facing product docs live in **`website/`** (Rspress v2). Content is mirrored:

| Locale | Path |
|--------|------|
| English (default) | `website/docs/en/` |
| Chinese | `website/docs/zh/` |

**Any user-facing feature add, change, or removal must update the docs in the same task** — not as a follow-up. Ship **en and zh together**. Do not leave one locale stale.

Typical places:

- Feature pages: `website/docs/{en,zh}/features/` (sidebar, SQL editor, data browsing, …)
- Guides: `website/docs/{en,zh}/guide/` (installation, data sources, …)
- Site conventions: [`website/AGENTS.md`](website/AGENTS.md)

Also update `README.md` / `README.zh.md` when the change belongs in the repo overview (shortcuts, connectors, major capabilities).

Rules:

1. Match existing page structure; add a new page (and `_meta.json` / `_nav.json` in **both** locales) only when no current page covers it.
2. Every new page needs `title` and `description` frontmatter in that locale’s language.
3. Verify with **`pnpm docs:build`** when adding/renaming pages or nav entries. Do not commit `website/doc_build/`.

## Git & commits

- Conventional commits: `feat|fix|chore|refactor|test|docs|style(scope): summary`.
- One logical change per commit when possible.
- Do not commit unless the user asks (except when the user explicitly requests commits).
- Do not force-push `main` or rewrite shared history.

## What not to do

- Do not use **npm/yarn** for this app’s dependency tree.
- Do not ship UI strings without Lingui + zh-CN.
- Do not store secrets in plain connection profiles or localStorage-only blobs.
- Do not “fix” layout by removing `min-h-0` / `overflow-hidden` without understanding flex + VTable.
- Do not add large dependencies for one-liners already covered by `radash` / `es-toolkit` / stdlib.
- Do not commit generated Lingui `.mjs` or `target/` / `dist/` / `.env`.
- Do not ship a user-facing feature or behavior change without updating **both** `website/docs/en/` and `website/docs/zh/`.
- Do not mix Tauri and gpui-kit UI changes in the same files. Cross-shell work goes through `duckling-core` / `connector` only.
- Do not commit `dist-gpui/`, native screenshots, or packaged `duckling-gpui` binaries.

## Quick checklist before finishing a task

- [ ] `pnpm lint` clean for touched TS (ignore pre-existing unrelated errors if any)
- [ ] Tests added/updated and `pnpm test` for affected files
- [ ] UI strings: extract + zh-CN + compile
- [ ] Persistence path chosen correctly (app data vs session-only)
- [ ] Tailwind utilities match v4 / existing tokens
- [ ] User-facing change: docs updated in **en** and **zh** (`website/docs/`)
- [ ] No secrets in logs or committed files
