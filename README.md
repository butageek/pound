<p align="center">
  <img src="assets/logo/pound-icon.svg" width="112" alt="Pound logo">
</p>

# Pound

[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078d6)
![Language](https://img.shields.io/badge/built%20with-Rust-dea584)

**Repo:** [github.com/butageek/pound](https://github.com/butageek/pound) · Issues and PRs welcome.

**Pound** is a lightweight **file viewer for Windows** written in Rust.
Drop a file, see it properly: markdown renders with a live-editable
source pane beside it, `.csv`/`.tsv` become sortable tables, `.toml` /
`.yaml` / `.json` open in a syntax-highlighted editor, and any other
text file opens straight into the editor.

> Working MVP: Windows 10/11. Development happens on Linux/WSL; see
> [AGENTS.md](AGENTS.md) for the environment, build and release playbook
> (written for humans *and* AI coding agents).

## Install (Windows, no admin rights)

Open PowerShell 7 (`pwsh`) and paste — it downloads the latest release
build from GitHub, copies it to `%LOCALAPPDATA%\Pound`, adds a Start
Menu shortcut and your user `PATH`, and registers Pound with Windows so
markdown, data, config and plain-text files (`.md`, `.csv`, `.tsv`,
`.toml`, `.yaml`, `.json`, `.txt`, `.log`, `.ini` and friends) can open
with it:

```powershell
irm https://raw.githubusercontent.com/butageek/pound/main/tools/install.ps1 | iex
```

Then right-click any of those files → **Open with** → **Pound** (tick
*Always*).

**Upgrades use the exact same command** — it detects an existing install,
asks a running Pound to close, replaces the exe, re-registers, and prints
the new version. If Pound stays open (it is showing the unsaved-changes
prompt), the installer stops and tells you instead of discarding your
edits; save or discard them and run it again (`-Force` terminates it).

To make Pound the default `.md` handler in the same step (`iex` takes no
parameters, so download the script and run it as a file):

```powershell
irm https://raw.githubusercontent.com/butageek/pound/main/tools/install.ps1 -OutFile install.ps1
powershell -ExecutionPolicy Bypass -File .\install.ps1 -SetDefault
```

Prefer a manual install from the [releases page](https://github.com/butageek/pound/releases)?
Grab `pound-<version>-win64.zip` and follow the bundled `QUICK-START.txt`.

Uninstall (removes the app, its registration and your Pound settings —
theme, font, size):

```powershell
irm https://raw.githubusercontent.com/butageek/pound/main/tools/uninstall.ps1 | iex
```

<details>
<summary>Still on Windows PowerShell 5.1 (the built-in <code>powershell.exe</code>)?</summary>

`iex` cannot run a script that declares parameters there, so download it
and run it as a file instead. Install:

```powershell
powershell -c "irm https://raw.githubusercontent.com/butageek/pound/main/tools/install.ps1 -OutFile $env:TEMP\pound-install.ps1; powershell -ExecutionPolicy Bypass -File $env:TEMP\pound-install.ps1"
```

Uninstall:

```powershell
powershell -c "irm https://raw.githubusercontent.com/butageek/pound/main/tools/uninstall.ps1 -OutFile $env:TEMP\pound-uninstall.ps1; powershell -ExecutionPolicy Bypass -File $env:TEMP\pound-uninstall.ps1"
```

</details>

## Features

- **Browser-grade rendering**: the markdown pane is an embedded WebView2
  — the same class of engine VSCode's preview uses — with eye-comfort
  palettes from the editor world (Solarized Light, Catppuccin Latte,
  One Dark, Catppuccin Mocha) and native Segoe UI / Consolas typography.
- **Never blocks** — every render (opens, reloads, live-edit
  re-renders) runs on a background thread: the window appears
  immediately even for huge files, and typing, scrolling and resizing
  stay smooth while a large document re-renders.
- **Settings page** — theme mode (Auto follows the system, Light, Dark),
  a light and a dark palette of your choice, and one typeface + size for
  every reading and editing surface — applied live and remembered across
  starts.
- Opens files from **Open** (`Ctrl+O`), double-click, drag-and-drop, or
  the command line (`pound file.md`): `.md`/`.markdown` render,
  `.csv`/`.tsv` open as tables, `.toml`/`.yaml`/`.json` open highlighted,
  any other text file opens in the editor. The Open picker lists Pound's
  supported types first (plus All Files) and asks before discarding
  unsaved edits.
- **Rendered view by default**, with a **Source toggle** that opens a
  side-by-side panel showing the raw markdown. Shortcut: `Ctrl+U`.
- **Synced scrolling** — in split view, scrolling either pane scrolls the
  other to the matching position (VSCode-style).
- **Live editing** — the source pane is an editor: typing updates the
  rendered preview instantly (debounced), `Ctrl+S` or the **Save** button
  writes the file back to disk. The title bar and status bar mark
  unsaved edits, and edits are never clobbered by on-disk changes.
- **Export HTML** — `Ctrl+E` or **Export HTML** in the top-left hamburger menu writes the
  document as a standalone web page (`notes.md` → `notes.html` right
  next to it): the same rendering, sanitized and syntax-highlighted,
  wrapped in a self-contained page with its own stylesheet (light and
  dark, following the reader's system preference) and working relative
  image links. Exports what you see — unsaved edits included.
- **CSV/TSV tables** — the delimiter is detected per file (comma,
  semicolon, tab or pipe, so European Excel exports work out of the
  box). Columns open at content-fit widths and resize individually, a
  header click sorts (numerically for number columns, empty cells
  sink), and the header stays visible while you scroll. Huge exports
  render the first 10,000 rows with a note of the true count.
- **Plain text just opens** — a text file is its own source: `.txt`,
  `.log`, whatever, it opens straight into the editor. Pound registers
  for the common text types (`.txt`, `.log`, `.ini` and friends, plus
  the config types below) so it sits in their "Open with" lists —
  nothing is claimed as a default; you pick.
- **TOML, YAML and JSON open in a highlighted editor** — one pane,
  colors in place: the same editor as plain text (native caret, undo,
  Ctrl+S) with syntax colors painted behind the text, updating as you
  type and following your theme. (`.toml`, `.yaml`, `.yml`, `.json`)
  Minified monsters open too: a file whose longest line runs past a few
  thousand characters soft-wraps (and skips colors) instead of blanking
  the pane — a single multi-megabyte line is one continent-wide text
  row no renderer will ever paint.
- **Status bar**: full path of the open file plus its type — character
  and line counts for text, rows and columns for tables.
- Full CommonMark via pulldown-cmark: tables, task lists, strikethrough,
  inline HTML (sanitized), local images (served via a custom `poundimg://`
  protocol), links open in your browser, in-page `#anchor` links jump to
  their heading (GitHub-style ids), code blocks have copy buttons.
- Auto-reloads when the file changes on disk — keeping your reading
  position.
- **Self-updates** — checks GitHub on start and offers **Update**, which
  runs the official installer in place with a live progress readout
  (replaces the exe, keeps your registration), relaunches, and reopens
  the file you had open. If the installer fails, Pound stays open on the
  current version and the banner says why. The status bar always shows
  the running version.
- Installs per-user — **no admin rights required**.
- Registers in the Windows app list (`RegisteredApplications` + ProgId) so
  other apps and the "Open with" / "Default apps" dialogs can find it.

## Architecture — MVP (Model–View–Presenter)

| Layer | File | Responsibility |
|---|---|---|
| Model | `src/model.rs` | App state: open document (source, rendered HTML, CSV grid + sort), errors, unsaved/disk-conflict flags, reload revision; hosts `render_source`, the one render dispatch. No UI types. |
| Rendering input | `src/markdown.rs` | pulldown-cmark → HTML; rewrites local images to `poundimg://`; sanitizes with ammonia. Unit-tested headlessly. |
| Rendering input | `src/csv.rs` | delimited text → sanitized, sortable HTML table; delimiter sniffing, numeric-aware sorts. Unit-tested headlessly. |
| Rendering input | `src/code.rs` | toml/yaml/json source → sanitized, syntax-highlighted block (hand-rolled TOML tokenizer; YAML/JSON via syntect); owns the extension→token mapping (`language_for`). Unit-tested headlessly. |
| Rendering input | `src/export.rs` | markdown source → standalone HTML export (self-contained page, relative image paths). Unit-tested headlessly. |
| Presenter | `src/presenter.rs` | User intents: open/toggle, drag-and-drop routing, link opening. Owns the Model. |
| JS bridge | `src/ipc.rs` | The shell↔host wire protocol (`ipc::Message`), headless-tested. |
| View | `src/view.rs` | WebView2 shell (tao + wry): top bar, rendered pane, source pane, status bar; owns the background render worker. Displays the model, forwards intents. |
| Windows glue | `src/register.rs` | Registry integration (`register` / `unregister` subcommands). |

```
 double-click file ─┐
 drag & drop ──────┤        ┌─────────────────┐  intents   ┌────────────┐ state ┌───────┐
 CLI argument ─────┼─────► │  View           │ ─────────► │ Presenter  │ ────► │ Model │
 Ctrl+U toggle ────┘       │  (WebView2/wry) │ ◄───────── │            │ ◄───  │       │
                            └─────────────────┘  HTML push └────────────┘       └───────┘
```

Rendering happens in a real browser engine (WebView2) — the same
approach that gives VSCode's preview its quality — markdown is turned
into HTML+CSS instead of being hand-laid-out by the GUI toolkit.

## Using it

- Double-click a file (once Pound is the handler), or run
  `pound file.md`, or drag a file onto the window.
- Markdown renders immediately; `.csv`/`.tsv` open as a table — click a
  header to sort, drag a header edge to resize that column; `.toml` /
  `.yaml` / `.json` open highlighted in the editor; any other text file
  opens straight in the editor.
- Click **Source** (top right) or press `Ctrl+U` to toggle the side-by-side
  raw markdown panel. In split view, scrolling either pane scrolls the
  other to the matching position.
- Press `Ctrl+O` (or pick **Open** from the top-left hamburger menu) to pick another file
  without leaving Pound; any unsaved edits are confirmed before they are
  discarded.
- Edit the markdown in the source pane — the preview updates as you type;
  press `Ctrl+S` (or click **Save**) to write the file. `Tab` indents.
- `Ctrl+E` (**Export HTML**) writes the open markdown file as a
  self-contained web page next to it — the confirmation toast has an
  **Open** button to view the result.
- Code blocks have a **Copy** button; links open in your default browser.
- Saving the file in another editor updates the view automatically.

## Windows registration details

`pound register [--default]` writes **HKCU-only** keys (no admin):

- `HKCU\Software\Classes\Pound.md`, `Pound.table` and `Pound.text` —
  ProgIds with `shell\open\command` `"pound.exe" "%1"`, so the app
  appears in *Open with* / *Default apps*.
- `OpenWithProgids` entries for every extension in `register.rs`'s
  `ASSOCIATIONS` table (markdown, tables, and the common text types;
  plus their `Explorer\FileExts` counterparts).
- `HKCU\Software\RegisteredApplications` + `Software\Pound\Capabilities`
  (name, description, the file associations) — this is what puts Pound in
  the **system app list** other apps enumerate.
- With `--default`, it also sets the per-user `.md` class default and
  notifies the shell (`SHChangeNotify`).

> **Note on defaults:** modern Windows protects Explorer's per-file
> `UserChoice` with a hash, so no third-party app can silently become the
> double-click default. After `--default`, most launch paths work
> immediately; if Explorer still shows the "How do you want to open this
> file?" dialog, pick Pound once with *Always*, or confirm via
> `start ms-settings:defaultapps`. This is a platform restriction, not a
> bug in Pound.

## Development

Requirements: rustup stable. Non-Windows hosts run the unit tests only;
building the GUI (and release zips) needs a Windows machine or CI with the
MSVC toolchain (`x86_64-pc-windows-msvc`).

```bash
cargo test                                         # unit tests (headless)
cargo fmt --all && cargo clippy --all-targets      # keep CI green
cargo check --target x86_64-pc-windows-msvc        # type-check Windows code from any OS
./scripts/package.sh                               # build dist/pound-<ver>-win64.zip (MSVC host)
python3 tools/gen_icon.py                          # regenerate the logo & icon set (stdlib only)
```

On a Windows machine you can also build and install natively:

```powershell
git clone https://github.com/butageek/pound && cd pound
cargo build --release
powershell -ExecutionPolicy Bypass -File tools\install.ps1 -BinaryPath .\target\release\pound.exe -SetDefault
```

### CI & releases

Everyday pushes to `main` are preservation-only (no CI), matching this
repo family's convention. Pull requests and manual dispatch run
[CI](.github/workflows/ci.yml) (fmt, clippy, tests, Windows-target clippy).
Pushing a version tag runs [Release](.github/workflows/release.yml):

```bash
# bump version in Cargo.toml, commit, then:
git tag v0.X.Y && git push origin main --tags
```

It builds `pound.exe` on a `windows-latest` MSVC runner (statically
linked CRT and WebView2Loader — an import-table check refuses to ship any
exe depending on non-system DLLs), packages the release zip (with
`QUICK-START.txt` + `LICENSE`) and publishes a GitHub Release with notes
generated from the commits since the previous tag — which is exactly what
the install one-liner downloads.

## Logo & icons

The mark is the pound sign — the project's namesake — drawn as a
four-color grid: one app, many kinds of content. Everything is generated
by `tools/gen_icon.py` (stdlib only, deterministic):

- `assets/pound.ico` — multi-size Windows application icon (16–256)
- `assets/pound.png` — window icon used at runtime
- `assets/logo/pound-icon.svg` + PNGs (512/256/128/64/32) — for reuse in
  other applications and docs
- `assets/logo/pound-mark.svg` — transparent mark; strokes use
  `currentColor`, so it adapts to the host page's text color

## Roadmap

Pound reads and edits what it opens today — markdown, CSV/TSV,
TOML/YAML and plain text. Ideas for what's next:

- [ ] More file types beyond those (issues with your pet format welcome)
- [x] Syntax highlighting in the source pane (TOML/YAML/JSON files, and
      ```toml fences in markdown)
- [ ] Table of contents sidebar; footnotes; remote images
- [ ] winget manifest once the release has some real-world use

## License

MIT — see [LICENSE](LICENSE).
