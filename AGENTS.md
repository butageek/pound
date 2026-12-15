# AGENTS.md — Pound playbook

Environment, build, release and debugging notes for humans *and* AI coding
agents. (Companion repo to [linkport](https://github.com/butageek/linkport);
same conventions.)

## What this is

Pound is a lightweight file viewer for Windows written in Rust (tao +
wry + pulldown-cmark). It started as a markdown reader — `.md` files
render by default with the raw source side by side (Ctrl+U), and the
source pane is a live editor: typing re-renders the preview and `Ctrl+S`
saves back to disk. Beyond markdown, `.csv`/`.tsv` files render as a
sortable, column-resizable table (no source pane — data, not prose),
`.toml`/`.yaml`/`.json` files open in a single editor pane with syntax colors
painted behind the text, and any other text file opens straight into
the editor (a text file is its own source). Architecture is strict MVP
(Model–View–Presenter) — keep it that way:

| Layer | File | Rule |
|---|---|---|
| Model | `src/model.rs` | state only, no UI types; hosts `render_source`, the one render dispatch loads/edits/the worker share |
| Rendering input | `src/markdown.rs` | pulldown-cmark → sanitized HTML, unit-tested headlessly |
| Rendering input | `src/csv.rs` | delimited text → sanitized, sortable HTML table (delimiter sniffing, numeric-aware sort, 10k-row render cap), unit-tested headlessly |
| Rendering input | `src/code.rs` | toml/yaml/json source → sanitized, syntax-highlighted HTML block (hand-rolled TOML tokenizer — syntect ships none; YAML/JSON via syntect), unit-tested headlessly |
| Rendering input | `src/export.rs` | markdown source → standalone HTML export (self-contained page: embedded CSS, `poundimg://` srcs rewritten to relative paths), unit-tested headlessly |
| Presenter | `src/presenter.rs` | intents/use-cases; owns the Model behind a **private field** — the view mutates only via intents (`open_externally`, `refuse_link`, `fail`, …) and reads only via accessors (`html()`, `is_dirty()`, `revision()`, …), never `model.*` directly; no GUI types |
| JS bridge | `src/ipc.rs` | the shell→host wire protocol (`ipc::Message`, `parse`) + host→shell string encoding (`json_str`); headless-tested |
| View | `src/view.rs` | WebView2 shell (tao + wry): window + event loop, ipc dispatch, background render worker (loads + debounced re-renders off the UI thread); embeds the shell document (`src/shell.html` via `include_str!`) |
| Windows glue | `src/register.rs` | HKCU registry: app-list registration + markdown/table/text associations (`ASSOCIATIONS` table) |

## Environment

- Development happens on Linux/WSL; the shipped binary is Windows. The GUI
  (tao/wry) is `[target.'cfg(windows)'.dependencies]`-gated, so Linux
  hosts run `cargo test` only and cannot open the GUI.
- Windows type-checking needs the target: `rustup target add x86_64-pc-windows-msvc`
  (a plain `cargo check --target` needs no linker; the icon is only embedded
  in real builds, and `build.rs` skips resources when the host has no
  `llvm-rc`/`windres`). WebView2 ships with Windows 10/11.
- The native file picker and update check import `comdlg32.dll`,
  `winhttp.dll` and `user32.dll` — all Windows system DLLs, listed in
  `scripts/check_dll_imports.py`'s `SYSTEM_DLLS` — so the
  zero-non-system-DLL release guarantee still holds.
- **Release builds use MSVC** (CI builds on `windows-latest`; locally needs
  VS Build Tools). NEVER build releases with windows-gnu/mingw: mingw cannot
  link Microsoft's static WebView2Loader lib, so the exe imports
  `WebView2Loader.dll` dynamically and dies at startup with
  STATUS_DLL_NOT_FOUND (0xC0000135) on user machines — an early release
  shipped exactly this way, which is why the release runner is MSVC.
- The logo & icon set — `assets/pound.ico` (16–256), `assets/pound.png`,
  and the SVG/PNG assets under `assets/logo/` — is regenerated with
  `python3 tools/gen_icon.py` (stdlib only; supersampled anti-aliasing).
  Design: "the four-color hash" — the pound sign as a grid, one accent
  color per stroke: one app, many kinds of content.
  It prints an ASCII preview so geometry can be checked from a terminal.

## Rendering notes

- The markdown pane is an **embedded WebView2** (`wry`) — the same class of
  browser engine VSCode's preview uses. Markdown → HTML (pulldown-cmark) →
  CSS; we deliberately do NOT hand-roll text layout (the egui era taught us
  baselines, code chips and tables are an endless whack-a-mole).
- Guiding principle: "the file's bytes are the truth; rendering is a
  layer; when rendering fails, fall back to source, never eat content."
- **`model::FileType` is the one source of truth** for rendering, pane
  layout and `type_label`: `Markdown` (`.md`/`.markdown`) renders the
  preview + editable source side by side; `Csv` (`.csv`/`.tsv`) renders
  a table-only view; `Code` (`.toml`, `.yaml`/`.yml`, `.json` — the
  payload is the syntect token) renders a **single editor pane
  highlighted in place** (`code.rs`; `data-mode="code"`):
  the source textarea's text
  is transparent and an identically-metriced `#source-highlight` pre
  behind it paints the host's colored spans — native caret/undo, one
  pane, no Source toggle; typing mirrors the plain buffer into the
  overlay immediately, then the debounced render round-trip repaints
  the colors; everything else is `Plain` and renders **nothing**
  (`html` stays empty, edits never re-render) — the view shows the
  **editable source pane alone**, a text file being its own source: no
  second pane, no Source toggle, full editor right-click menu, inert
  scroll sync. The shell picks the layout from the mode string pushed
  with the document (`body[data-mode="markdown|plain|csv|code"]` CSS;
  `presenter::view_mode`). The extension→`Code` token mapping lives
  once, in `code::language_for` — `FileType::from_path` delegates to
  it (a second copy once sat inline in `from_path` and left
  `language_for` production-dead, flagged by every non-test Windows
  check as "never used" while its test kept it green).
- **CSV files (`csv.rs`)**: the delimiter is sniffed from the first
  line (`,` `;` tab `|`, outside quotes), the first row is the header,
  and cells are escaped + ammonia-sanitized (file content never
  executes; ammonia's default allowlist already covers the table set —
  only the `class` attrs are added). The view is the table alone:
  read-only, no source pane, Save and Source hidden. **Sorting** stays
  in the unidirectional flow — a header click posts
  `csv-sort\n<column>`, `Model::sort_csv` re-renders the stored grid
  under the new sort (same column toggles direction) and the usual
  preview push delivers it; numeric columns (every non-empty value
  parses) sort numerically through `f64::total_cmp` — never
  `partial_cmp().unwrap_or(Equal)`: Rust parses `NaN` as a number, NaN
  equals everything under partial_cmp, and `sort_by` panics on a
  comparator that is not a total order (it runs on the UI thread inside
  WebView2's callback, i.e. a process abort; `compare_cells` is
  property-tested for antisymmetry/transitivity because std's panic is
  only best-effort detected). The sort orders a permutation of row
  indices, not a clone of the grid — only `MAX_ROWS` rows ever render.
  **Column widths** are pure
  layout and live in the shell: each column opens at a content-fit
  default (the widest cell, canvas-measured in the table's fonts,
  clamped to 40–400 px; leftover pane width goes to uncapped columns
  so narrow files fill the pane). Dragging a header's edge resizes
  only that column (same bounds): every column carries its own px
  width and the table is exactly their sum — no percentage shares
  couple them. The widths + scroll survive the sort's re-render
  (`csvColWidths`, re-applied in `setupCsvTable` and pinned before the
  scroll is restored — an unpinned table fits the pane and would clamp
  the sideways position away); tables wider than the pane scroll
  horizontally with a sticky header. Table CSS is scoped per file type
  (`body[data-mode=…]`): markdown's `display:block`/`max-width`
  scrolling rule once leaked into the csv table and made the engine
  rescale every column — modes must not inherit each other's table
  box models. Files beyond 10,000 data
  rows render the cap plus a visible note; the status bar counts
  rows/columns (the file's true shape), never characters. Binary files
  (PDFs, .docx, ...) fail with an actionable message instead of Rust's
  UTF-8 error.
- **Syntax highlighting** happens at render time through one dispatch,
  `code::highlight`: fenced blocks with a language syntect knows are
  highlighted into classed spans (`<span class="storage type …">`,
  `highlight_codeblocks`
  + syntect's `ClassedHTMLGenerator`, `ClassStyle::Spaced`); the colors
  live in the shell CSS (`--syn-*` vars per palette) so no colors are
  baked into the HTML and every palette themes code. Unknown languages,
  plain fences and indented blocks replay pulldown's plain escaped
  events (ammonia keeps sanitizing: `span`/`code` may carry only
  `class`). The fence info string's first token is the language
  (```rust,ignore → rust). syntect is built with `regex-fancy` (pure
  Rust, no oniguruma) and without the default themes dump.
- **Pathologically long lines soft-wrap** (`body.src-wrap`, flipped by
  the shell's `syncSourceWrap`, cap 4000 chars): a minified JSON is one
  multi-megabyte line, and unwrapped it lays out a line-box millions of
  pixels wide that WebView2's compositor can never raster — no frame
  ever presents, and the window keeps showing the stale empty shell
  while the DOM is actually full (content-push, geometry and JS all
  fine, which is what made it look like "no content"; found by CDP on
  the live window). The pane (and markdown preview's fenced blocks)
  wrap instead: same bytes, paintable rows. Highlighting declines per
  line at `markdown::MAX_HIGHLIGHT_LINE` (16k) — syntect goes
  superlinear on long lines and a 2 MB minified file would highlight
  into ~340k spans — so such files render as the plain escaped block.
  Related syntect trap, cost minified files their colors since the
  JSON editor shipped: `ClassedHTMLGenerator::finalize` appends
  `</span>`s for scopes open at EOF AFTER the last newline, so a bare
  `strip_suffix('\n')` declines the whole highlight; close the spans
  around the trim (minified_json_one_line_still_highlights).
- **Rendering happens on a background worker** (`view.rs`: a job
  channel + tao user events; `model::render_source` is the one render
  dispatch). Opening a file (startup arg, drag-drop, a link's new
  window), the on-disk auto-reload, and every debounced edit re-render
  all run off the UI thread — a multi-hundred-ms syntect/ammonia render
  must never freeze the window or the caret. The UI thread keeps the
  state halves: `Model::edit_buffer` stores the buffer and marks it
  dirty immediately (so title/status/save act on the newest text),
  `Model::apply_render` takes the html when the worker answers (a
  generation counter bumps on every open; results from an older
  generation are dropped, so a slow load can never replace a newer
  document or clobber edits — `Model::adopt_reload` refuses to apply
  over a buffer that changed while it was in flight). Startup builds
  the window + webview first and loads the file in the background:
  `body.loading` (injected by `shell_html`, dropped by the first
  `pound.setContent`) hides the welcome screen and the provisional
  window title names the file while it loads. The worker also warms
  syntect's `SyntaxSet` at spawn (~40ms once per process, paid by
  nobody).
- **Pushes are tiered** — `setContent` (whole document, rewrites the
  textarea) only for real document loads; `setRendered` (rendered pane
  + status) for edit renders and CSV sorts; `setStatus` (status bar +
  banner only) for banner-only changes (dismissed error, save ack,
  refused link, failed updater spawn) — a full `setContent` would
  re-send megabytes of html and rewrite the textarea, which once parked
  the caret when an error banner was dismissed mid-edit.
- Rust → JS: `push_document` evaluates `pound.setContent(html, source,
  title, path, status)` + `pound.setError(msg)` — strings JSON-escaped by
  `json_str` (quoting only; XSS is handled by ammonia). The wire protocol
  itself — parsing the shell's ipc messages and encoding the host's
  replies — lives in `src/ipc.rs` (`ipc::Message`), unit-tested headlessly. `status` feeds the
  bottom status bar (path + file type + char/line counts — rows/columns
  for tables; `model.rs` strips
  the `\\?\` verbatim prefix `canonicalize` adds, so users see `C:\…`).
- JS → Rust: in-page controls navigate to `pound://dismiss-error` (error
  banner), intercepted by the navigation handler which calls presenter
  intents. **Open** (the hamburger menu's Open item, `Ctrl+O`
  or `Cmd+O`) posts `open-file`: the host shows the native Windows picker
  (`GetOpenFileNameW` from `comdlg32.dll`) filtered to Pound's supported
  types plus All Files, starting in the current document's directory, and
  loads the choice on the render worker through the same `request_open`
  path as a drop. A dirty buffer is confirmed first with a native
  `MessageBoxW` ("discard unsaved changes?"), so the destructive replace
  never happens silently; the shell flushes a pending debounced edit
  before posting, so that check sees the newest text. There is
  deliberately no Reload UI: on-disk edits auto-reload, and files
  otherwise arrive by the picker, double-click, drag-and-drop or CLI.
- Links never navigate the reader (VSCode-style): the shell intercepts
  clicks in `#content` and posts `link\n<raw href>` over ipc — the raw
  href, because the browser resolves hrefs against `about:blank` and
  mangles them before any navigation handler could see them
  (`about:blank/rel.md` is a *different* blank document). The host
  routes by `presenter::link_action`: web/mailto → external browser;
  file targets (`file:` URLs, absolute or relative paths, resolved
  against the document's directory by `Presenter::link_target` with
  percent-decoding) → a **new Pound window** (`current_exe` spawn),
  which reports a missing file in its own error banner; anchors scroll
  in-page (headings carry slug ids — see the ammonia note). Any other
  scheme (`ftp:`, `about:`, `data:`…) is *not* a file:
  `presenter::scheme_of` (drive letters excluded — `C:\x` is a path)
  makes `link_target` return `None`, and the view refuses with the
  banner instead of opening a window on a garbage path. The navigation
  handler remains as a safety net: only the initial load and
  same-document `about:blank#…` anchors stay; everything else is
  refused. ammonia allows the `file:` scheme on hrefs for this path.
- The render worker wraps each job in `catch_unwind` — a panicking
  render must not kill the thread, whose death would strand every later
  open and edit silently (the senders' errors are ignored by design):
  an `Opened` failure becomes the usual `Err`, a `Render` panic becomes
  `RenderEvent::Failed` (the preview keeps its last paint, the banner
  says so).
- Drag & drop only reaches the host when a wry `with_drag_drop_handler`
  is registered — that's what makes wry set `AllowExternalDrop(false)`;
  without it the WebView2 page silently swallows drops (tao's
  `DroppedFile` never fires, the webview covers the whole client area).
  The handler picks a winner via `presenter.pick_dropped` (markdown,
  then CSV, then a highlighted config file, else the last path) and loads it on the render worker
  (`request_open`; `presenter.open_dropped` is the synchronous twin
  for tests); the previous document stays on screen until the new one
  lands. The return value is ignored on Windows.
- Startup handshake: `evaluate_script` right after `build` races
  WebView2's `NavigateToString` commit — a warm-started second instance
  regularly loses (the script runs in the still-blank document where
  `pound` is undefined; wry ignores the exception), which showed up as
  "opened a file into a new window, no content". The shell posts
  `window.ipc.postMessage('ready')` when its scripts parsed and the view
  re-pushes the document. `window.ipc` is injected only when
  `with_ipc_handler` is registered, so it's a no-op in plain browsers and
  the preview recipe below keeps working. **The race can eat BOTH
  directions** (observed with runtime 154: eager push lost AND 'ready'
  posts never delivered — an empty welcome window over a loaded
  document, correct title, dead ipc; intermittent, so it looked like a
  code regression for an evening). Belt and suspenders: the shell
  re-posts 'ready' at +250ms/+1s/+2.5s (idempotent host-side), and the
  view keeps a `ready_seen` flag with a watchdog that re-pushes the
  document every 500ms (after a 700ms grace, max 20 tries) until the
  handshake lands — quiet while the initial file's background load is
  still in flight (`loading`): there is nothing to re-push until it
  settles. Debug such states via
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`
  + CDP (`/json/list` → WebSocket → `Runtime.evaluate`) — the window
  title shows whether the *document* loaded (Rust side) while the DOM
  shows whether the *push* landed.
- Local images: `markdown.rs` rewrites relative srcs to percent-encoded
  `poundimg://<abs path>`; the view serves them from disk via a custom
  protocol. Unknown/missing files keep their src (broken-image marker).
- Scroll sync (VSCode-style): `markdown.rs` wraps every top-level block
  in a `<div data-line-start data-line-end>` (byte ranges from pulldown's
  offset iter, binary-searched to 1-based line numbers). The shell maps
  each pane's scroll position to the matching line/block of the other,
  interpolating within a block; programmatic sets stamp a short per-pane
  echo-suppression window so the panes never ping-pong. `data-` survives
  ammonia via a generic attribute prefix (inert — scripts are stripped),
  and only direct children of `#content` count as sync anchors, so a
  file's raw HTML can't forge them.
- Editing (the source pane is a `<textarea>`): typing is debounced 250ms
  in the shell, then posted as `edit\n<buffer>` over `window.ipc`; the
  model stores the buffer at once (see the render-worker note above)
  and the worker re-renders (Rust owns rendering + ammonia) — the
  result returns as a user event and the view answers with
  `pound.setRendered(html, status, edited)` — which NEVER rewrites
  the textarea, so caret/selection/undo/scroll survive every keystroke.
  Full `pound.setContent(...)` (textarea rewrite + caret parked at top)
  runs only for real document loads. `save` posts over the same channel;
  `model.save` preserves the file's CRLF/LF style (the DOM normalizes the
  buffer to LF). **The debounce must be flushed before anything that
  acts on the buffer**: the shell's `flushEdit` posts a pending `edit`
  first from Save (`Ctrl+S`, the button), Export, Open, the close
  prompt's answers and Update, which then post on the same FIFO
  channel — Ctrl+S once wrote the file *without the last keystrokes*
  and the late edit re-dirtied it. The clean→dirty transition posts on
  the leading edge too, so a window closed within the 250 ms window
  still gets the prompt (the host's dirty check would otherwise still
  say clean). The close prompt's Enter is per-button: Tab to *Don't
  save* + Enter does exactly that; only a bare Enter takes the default,
  Save.
- **Export HTML** (markdown only): the hamburger menu's Export HTML item
  (`Ctrl+E`) posts `export-html`; `Model::export_html` renders the
  *live buffer* (unsaved edits included — an export is what you see)
  through `export::standalone_html` and writes it next to the source
  (`notes.md` → `notes.html`; re-export overwrites). The page is
  self-contained: the same ammonia-sanitized, syntax-highlighted HTML
  as the preview, an embedded stylesheet (Solarized Light / One Dark
  switched by `prefers-color-scheme` — the app's palettes, no assets,
  no scripts), and local `poundimg://` image srcs rewritten back to
  paths *relative to the document's directory* (percent-encoded, `/`
  kept) so the export keeps its images wherever it moves — the
  renderer's own `markdown::percent_decode` powers the rewrite. Success
  reports twice — a bottom-right toast (`pound.setExported`, like the
  update toast) announcing the file with an **Open** button (ipc
  `open-export\n<path>` — the host opens it through the same external
  path as web links; auto-hides after 6s, and a new document retires
  it), and the status bar (`exported to notes.html`) via
  `Model::notice`, cleared by open/edit/save. The success push is
  status-only (`push_status` → `pound.setStatus`) — re-sending the
  HTML would re-parse the document and re-fire every poundimg request
  for no visible change. Failures take the usual error banner.
  Plain/CSV documents hide the menu item
  (`body:not([data-mode="markdown"]) #app-menu #export` CSS); with no
  document at all (the welcome screen, `body.no-doc` — ships in the
  markup so nothing flashes, dropped by `setContent` when a path
  arrives) Save/Source hide from the bar and the Export item from the
  menu, and Ctrl+U no-ops.
- Disk-conflict policy: unsaved edits pause auto-reload. The status bar
  shows `edited`, plus `changed on disk` when the file was modified
  externally (saving resolves it, last writer wins); a same-content mtime
  touch never reloads. The window title prefixes `*` while unsaved. A
  reload that *fails* (binary file, sharing violation while another
  program writes) records the mtime it acted on (`failed_mtime`): the
  poll skips that state instead of retrying every 800 ms — the banner
  used to re-appear right after each Dismiss, for as long as the file
  stayed unreadable. `Document::load` stats before it reads, so a write
  landing in between carries a newer mtime than the recorded one.
- Themes: a **Settings** page (opened from the top-left hamburger menu) with the
  Zed-style model:
  the mode (Auto / Light / Dark) plus a palette per mode — light:
  Solarized or Catppuccin Latte; dark: One Dark or Catppuccin Mocha.
  Changes apply live and persist immediately
  (`HKCU\Software\Pound`: `Theme`, `LightPalette`, `DarkPalette` —
  `theme.rs` + `register::load_settings`/`save_setting`; garbage falls
  back per-field). All three are injected into the shell as
  `window.poundSettings` before first paint (`shell_html`), so the app
  never flashes the wrong theme. The head script resolves Auto via
  `matchMedia` and the page themes via `<html data-theme="<palette>">`
  + `color-scheme` (scrollbars/controls follow); a `matchMedia` listener
  follows live system changes while on Auto. Select changes apply
  locally and post `setting\n<name> <value>` (name: theme/light/dark) —
  the host only validates and persists (no push round-trip).
- No white flash on dark themes: the window (Win32 erase brush) AND the
  WebView2 surface (`DefaultBackgroundColor`) are both created in the
  resolved palette's `--bg` (`Theme::resolved_background` in `theme.rs`,
  with Auto resolved Rust-side via `register::system_prefers_dark` —
  the AppsUseLightTheme registry value). The values are pinned to the
  CSS by test; the shell still corrects Auto live via `matchMedia`.
  A settings-page theme/palette change sets the `theme_changed` flag;
  the event loop then live-updates both surfaces
  (`window.set_background_color` + `webview.set_background_color`), so
  closing never flashes the theme the app STARTED in.
- Fonts: the Settings page's **Font** group picks one typeface for
  every reading/editing surface (rendered prose, source pane, code)
  from the installed system families, enumerated once via GDI
  (`fonts.rs`, injected as the flat `window.poundFonts` array). The
  shell only sets the `--reader-choice`/`--mono-choice` variables; the
  fallback stacks live once in `:root`, which composes them into
  `--reader-font`/`--mono-font`. The **Size** row is a slider (10–28 px,
  0.5 steps; the range lives in `theme.rs` `MIN`/`MAX_FONT_SIZE`,
  default 15.5) setting one px size for both panes (`--font-size`). The
  typeface persists as `Font` (`""` = default; an absent value falls
  back to v0.10.0's `ReaderFont`/`MonoFont`), the size as `FontSize`;
  a typeface that is no longer installed falls back to the default —
  dropped at load by the view, refused at save by the ipc handler. A
  size outside the slider's range is refused too — a 0 size once hid
  every glyph (v0.11.0), so the shell also ignores non-positive sizes.
- Window size: remembered across launches — stashed on every resize
  except while maximized, written to `WindowWidth`/`WindowHeight`
  (physical px) once resizing goes quiet (~500ms debounce; a registry
  write per Resized event was continuous I/O during live drags) and
  flushed at exit (`LoopDestroyed`), restored at startup when sane
  (minimums mirror the builder's), default 1120×760 logical otherwise
  (`register::window_size` + the `Resized` handler in `view.rs`).
- Closing with unsaved changes: `CloseRequested` shows the shell's
  dialog via `pound.setClosePrompt(true)` instead of exiting. Its buttons
  post `save-and-exit` (the host saves first and only exits when the
  buffer is clean — a failed save keeps the app open with the banner) or
  `exit`; Cancel posts `cancel-exit` to clear a pending update. Both
  answers resolve through `update::plan_exit`: only the
  update flow (the toast's Update button armed the pending flag) may
  run the installer on the way out; a plain close just saves or
  discards and exits — an unconditional `begin_update` here once
  turned every close into a reinstall + relaunch. The ipc handlers
  set an `exit` flag (they run inside WebView2 message dispatch
  and cannot touch `ControlFlow`) which `MainEventsCleared` honors.
- Right-click: WebView2's default context menu (Chromium's Copy / Print /
  empty "More tools" submenu) is disabled via
  `with_default_context_menus(false)`. In the source editor the shell's
  menu offers Cut / Copy / Paste / Select All (Cut/Copy disabled without
  a selection); in the rendered pane it offers Copy (with a selection)
  and Select All. Both Select All paths — the menu item and
  `Ctrl+A`/`Cmd+A` outside the editor — are scoped to the visible pane
  only (`selectAllVisible`: `#content` in markdown/CSV, the textarea in
  plain/code), never the topbar/status chrome, which also opts out via
  `user-select: none`; native select-all inside `#source` and form
  controls is untouched.
  Cut/insert go through `execCommand` so they stay on the editor's
  native undo stack and fire the normal input→edit round-trip. Paste is
  host-mediated — WebView2 cannot read the clipboard from JS without a
  permission prompt — via `clipboard-read` ipc and a Win32
  `CF_UNICODETEXT` read (`clipboard.rs`), answered with
  `pound.setClipboardText`, which inserts at the caret like typing.
- **ammonia sanitizes all HTML** — markdown files can embed raw HTML and
  file content must never execute (scripts/handlers/styling stripped).
  `poundimg`/`data` URL schemes must be in ammonia's allowlist or image
  srcs silently vanish. Two attribute values are filtered
  (`attribute_filter`): `input type` must be `checkbox` (a file must not
  render a file picker or a fake text box), and `id` — allowed on
  headings only — must be slug-shaped, because **headings carry anchor
  ids**: `slug_headings` gives every heading a GitHub-style slug of its
  text (`What's new?` → `whats-new`, repeats `-1`, `-2`); pulldown emits
  no ids, so without it `[Intro](#intro)` had nothing to scroll to (the
  shell's anchor path was dead). The shell caches its `update` toast
  element at load for the same reason: a document heading that slugs to
  `update` sits earlier in the tree and would win `getElementById`.
  `shell_html` splices `json_str` output inside a `<script>` element, so
  it rewrites `</` as `<\/` there (same string to JS, inert to the
  HTML parser) — a `</script>` in a font name must not end the element.
- Shell HTML/CSS/JS lives in `src/shell.html`, embedded via `include_str!`
  (`SHELL_HTML` in `view.rs`) — a real file, so editors and formatters
  treat it as HTML. To preview/verify it in a browser: `cargo test
  dump_rendered_sample -- --ignored`, then compose `/tmp/pound-preview.html`
  from the shell file + the dumped content (see git history for the recipe)
  and open it with agent-browser. Exported pages can be checked directly:
  `cargo test dump_exported_sample -- --ignored` writes
  `/tmp/pound-export-sample.html`.


## Commands

```bash
cargo test                                      # unit tests (headless)
cargo fmt --all && cargo clippy --all-targets   # keep CI green
cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings  # lint Windows code (CI runs this)
./scripts/package.sh                            # build dist/pound-<ver>-win64.zip (MSVC host)
powershell -ExecutionPolicy Bypass -File tools/install.ps1 -SetDefault  # on Windows
```

## Release process

1. Bump `version` in `Cargo.toml` (package.sh derives the zip name from it —
   keep the git tag identical).
2. Commit, then tag and push:
   ```bash
   git tag v0.X.Y && git push origin main --tags
   ```
3. `.github/workflows/release.yml` runs the tests, builds the zip on a
   windows-latest MSVC runner via `scripts/package.sh` (CRT and
   WebView2Loader statically linked; an import-table check refuses to ship
   exes needing non-system DLLs) and publishes a GitHub Release with notes
   generated from the commits since the previous tag. Users install with the
   one-liner in the README (the installer fetches `pound-*-win64.zip` from
   the latest release via the GitHub API).
4. Rewrite the release notes user-facing — the auto-generated commit list
   is only a placeholder:
   ```bash
   gh release edit vX.Y.Z --notes-file <file>
   ```
   House style (see v0.1.0/v0.1.1/v0.2.0): `# vX.Y.Z` header, one-line
   summary, `**Bold lead** — description` bullets covering user-visible
   changes only, wrapped ~76 columns. Editing later is safe — release.yml
   sets notes at creation time and never touches an existing body.

Everyday pushes to main are preservation-only (no CI). Pull requests and
manual dispatch run `.github/workflows/ci.yml` (fmt, clippy, tests,
Windows-target clippy).

## In-app updates

- On start the view spawns a thread that asks the GitHub API for the latest
  release tag natively over WinHTTP (`src/update.rs`'s `native_http`
  module: `WinHttpOpen`/`WinHttpConnect`/… on `winhttp.dll`, 10 s
  timeouts, a 1 MiB body cap; silent on failure). There is no PowerShell
  spawn and no HTTP-client crate; `parse_tag_name` is a small
  root-object JSON scan (headless-tested) so no JSON dependency either.
  The view shows a bottom-right toast when the tag is newer. `is_newer`
  refuses anything unparseable (incl. prerelease suffixes) so it can
  never nag about a bogus version.
- The toast's **Update** posts `update` over ipc. In-place
  upgrade is possible exactly because the official installer already is
  one: the app spawns `tools/install.ps1 -Relaunch -OpenPath <file>`
  (CREATE_NO_WINDOW, stdout piped) and STAYS ALIVE showing progress — the
  installer's own Write-Step lines stream into the toast, and its
  graceful close closes the app at the replace step (a failed spawn
  falls back to a plain close/exit; with unsaved edits the close prompt
  runs first — Save or Don't save proceed to the installer, Cancel posts
  `cancel-exit` and clears the pending update). `-OpenPath` reopens the
  previously open file after the relaunch.
- GOTCHA: the installer is a silent PowerShell spawn (the startup check
  is not — it uses WinHTTP in-process); a failed upgrade leaves the old
  version running — the view acts on
  `run.finished` **and** `run.success`: a failure (download, zip,
  register — anything before the replace step) keeps the app open,
  unlocks the editor (`pound.setUpdateFailed`), clears the run so
  CloseRequested prompts again, and puts the installer's first stderr
  line in the banner (stderr is piped and drained on its own thread — a
  full pipe would deadlock the child). Acting on `finished` alone once
  closed the app on every failed update. While updating, the editor is
  locked and CloseRequested exits without prompting (the buffer was
  already saved or discarded).
- GOTCHA (RefCell borrows, edition 2021 `if let`): in
  `if let Some(x) = cell.borrow().f() { … }` the `Ref` temporary lives
  through the whole body, so a `borrow_mut()` on an inner error path
  panics (`BorrowMutError`) — the new-window spawn's failure path did
  exactly that, turning a banner into a process abort. Bind the
  borrow's result on its own line first (the `Link`/`Refuse` arm in
  `view.rs` shows the shape).
- GOTCHA (PS 5.1): `irm … | iex` cannot run a script with a `param()`
  block, so the README's short form needs PowerShell 7 and carries the
  5.1 file form as a fallback (the maintainer runs `pwsh`). The in-app
  spawn keeps the file form regardless: `update::installer_script`
  spawns `powershell.exe` (5.1 — the one shell every Windows machine
  has), never `pwsh`, and `-Relaunch`/`-OpenPath` need the file form
  anyway (`iex` takes no parameters). Do not "simplify" it to the pipe.

## Windows integration notes (context for `register.rs`)

- Everything is HKCU-only: ProgIds `Pound.md`, `Pound.table` and
  `Pound.text`, and for every extension in `register.rs`'s
  `ASSOCIATIONS` table (markdown, data tables, and a curated
  plain-text set — `.txt`, `.log`, `.ini` … `.toml`; `.json` registers
  there too but renders highlighted — the association ProgId and the
  render dispatch are independent) an
  `OpenWithProgids` entry, an `Explorer\FileExts\<ext>\OpenWithProgids`
  entry,
  `RegisteredApplications` + `Software\Pound\Capabilities` (this is
  what puts us in the system app list and the per-extension "Open with"
  lists), then `SHChangeNotify`.
- `--default` sets the per-user `.md` class default (only `.md`: a flag
  that also claimed the data or text formats would decide a preference
  the user never expressed). Explorer's `UserChoice`
  is hash-protected by Windows — no third-party app may set it silently;
  if the "choose an app" dialog still appears, the user picks Pound once
  with "Always". Platform restriction, not a bug.
- `tools/install.ps1` (README one-liner `irm … | iex` for PowerShell 7, the
  5.1 file form in a collapsed block below it) copies the exe to
  `%LOCALAPPDATA%\Pound`, adds a Start-menu
  shortcut + user PATH, and calls `pound register`. The same command
  upgrades: it asks a running Pound to close first (Windows locks a
  running exe) and re-registers idempotently. It **refuses to continue
  if Pound stays open** after the 5 s grace period — that Pound is
  almost certainly showing the unsaved-changes prompt, and the old
  `Stop-Process -Force` silently discarded the user's edits;
  `-Force` opts into terminating. The in-app updater never needs it (it
  saves or discards first). Download zips and extraction dirs are
  removed once the exe is in place.
- GOTCHA (PATH): the installer and uninstaller read and write the user
  PATH through `Microsoft.Win32.Registry` with
  `DoNotExpandEnvironmentNames` / the existing `RegistryValueKind`
  (`Get-UserPath`/`Set-UserPath`, which also broadcast
  `WM_SETTINGCHANGE`). The `[Environment]::Get/SetEnvironmentVariable`
  pair they replaced returns the *expanded* value and writes `REG_SZ`,
  silently downgrading a `REG_EXPAND_SZ` PATH and freezing every
  `%VAR%` entry in it (the setx pitfall).
- `tools/uninstall.ps1` deletes only Pound's own files from the install
  dir (`pound.exe` + helper DLLs) and removes the folder itself only
  when nothing else is left — `Remove-Item -Recurse` on a user-chosen
  `-InstallDir` (say `C:\Tools`) would have wiped it. `pound unregister`
  also removes `HKCU\Software\Pound`, i.e. the theme/font/size settings.
- The binary is built with the GUI subsystem (`windows_subsystem = "windows"`);
  CLI subcommands attach to the parent console for output (unless stdout is
  already a console/pipe/file, so redirection keeps working).
- GOTCHA: PowerShell's call operator does NOT wait for GUI-subsystem
  binaries and leaves `$LASTEXITCODE` unset. Launch pound from scripts with
  `Start-Process -Wait -PassThru` (see tools/install.ps1 for the pattern,
  including output capture for diagnostics).
- GOTCHA: profiles with dots in the username can get 8.3 short-form env
  dirs (`C:\Users\HENDRY~1.CHO\...` in TEMP/LOCALAPPDATA), which trip
  Remove-Item in Windows PowerShell 5.1 with a *terminating* error that
  `-ErrorAction SilentlyContinue` cannot suppress. Canonicalize via
  `Resolve-Path`/`GetFolderPath`, use `-LiteralPath`, and guard cleanup
  with try/catch.

## Debugging

- `pound --help` / `pound --version` print to the console (AttachConsole).
- Windows-only test trap: `Path::canonicalize` returns `\\?\`-prefixed
  verbatim paths on Windows but plain paths on Linux, so comparisons
  against raw `canonicalize()` output pass locally and fail on Windows
  CI. Compare with `model::strip_verbatim_prefix(...)` instead (this cost
  the first v0.2.0 tag its release run). The same trap one layer over:
  any path the app hands back derives from the document's
  *canonicalized* path (long form), while `std::env::temp_dir()` can be
  8.3 short (`RUNNER~1`) on Windows runners — never `assert_eq!` the
  two; derive expectations from `model.document…path` (this variant
  cost the v0.17.0 and v0.17.1 tags their first runs).
- The GUI runs on Windows only; on Linux, non-Windows hosts print a notice.
  Verify the shell/rendering in any browser via the `dump_rendered_sample`
  recipe in Rendering notes.
- Debug builds open WebView2 devtools automatically (`with_devtools` in
  `view.rs`) — right-click → Inspect in the app.
- Registry state to inspect when file association misbehaves:
  `HKCU\Software\Classes\.md`, `HKCU\Software\Classes\Pound.md`,
  `HKCU\Software\RegisteredApplications`,
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.md`.
