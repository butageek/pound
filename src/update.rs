//! In-app update checks (see AGENTS.md "In-app updates").
//!
//! The version check is one native WinHTTP GET against the GitHub API
//! (`winhttp.dll`, no PowerShell spawn, no HTTP/zip crate). "Update &
//! restart" still runs the official `tools/install.ps1` (the documented
//! one-liner) with `-Relaunch` — the same battle-tested path a manual
//! upgrade takes. A check that cannot reach the network just never shows
//! a notice; an installer that fails keeps the old version running and
//! shows why (the banner).

#[cfg(windows)] // Path is used only by the Windows installer spawn below
use std::path::Path;
#[cfg(windows)] // InstallerSlot is shared with the view's event loop (read_installer_output)
use std::sync::Arc;
use std::sync::Mutex;

/// An answer to the shell's close prompt ("unsaved changes").
#[derive(Debug, PartialEq, Eq)]
pub enum ClosePromptAnswer {
    /// "Save" (save-and-exit): the host saved first; `saved` says
    /// whether that succeeded.
    Save { saved: bool },
    /// "Don't save" (exit): discard the buffer and close.
    Discard,
}

/// What the host should do after the close prompt is answered.
#[derive(Debug, PartialEq, Eq)]
pub enum ExitPlan {
    /// Exit in-process: a plain close — no installer, no relaunch.
    Exit,
    /// Keep the app open: the save behind "Save" failed (the banner
    /// shows why); nothing is confirmed anymore.
    KeepOpen,
    /// Spawn the installer: this close came from the update toast. The
    /// installer closes us at its replace step and relaunches,
    /// re-opening the document via `-OpenPath`.
    RunInstaller,
}

/// Resolve a close-prompt answer into what the host should do. Only the
/// update flow (`update_pending`, armed by the toast's Update button,
/// cleared by Cancel) may run the installer — a plain window close
/// (the X button) must just save or discard and exit. The caller
/// treats the flag as one-shot.
pub fn plan_exit(answer: ClosePromptAnswer, update_pending: bool) -> ExitPlan {
    match answer {
        ClosePromptAnswer::Save { saved: false } => ExitPlan::KeepOpen,
        ClosePromptAnswer::Save { saved: true } | ClosePromptAnswer::Discard => {
            if update_pending {
                ExitPlan::RunInstaller
            } else {
                ExitPlan::Exit
            }
        }
    }
}

/// Compare two versions ("v0.4.1" or "0.4.1"). Anything unparseable
/// (garbage, prerelease suffixes) counts as "not newer" so it can never
/// nag the user into a bogus update.
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(version: &str) -> Option<(u64, u64, u64)> {
        let numbers: Vec<&str> = version.trim().trim_start_matches('v').split('.').collect();
        if numbers.len() != 3 {
            return None;
        }
        Some((
            numbers[0].parse().ok()?,
            numbers[1].parse().ok()?,
            numbers[2].parse().ok()?,
        ))
    }
    match (parts(latest), parts(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

#[cfg(windows)]
pub const REPO: &str = "butageek/pound";

/// The release JSON is a few KB; refuse anything absurd rather than grow
/// the body unbounded on a hostile or hung response.
#[cfg(windows)]
const MAX_RELEASE_BODY: usize = 1 << 20;

/// The latest release tag ("v0.4.1"), or `None` offline/rate-limited.
#[cfg(windows)]
pub fn latest_release_tag() -> Option<String> {
    let body = native_http::https_get(
        "api.github.com",
        &format!("/repos/{REPO}/releases/latest"),
        "Accept: application/vnd.github+json\r\n",
        MAX_RELEASE_BODY,
    )?;
    let json = String::from_utf8(body).ok()?;
    parse_tag_name(&json)
        .map(|tag| tag.trim().to_owned())
        .filter(|tag| !tag.is_empty())
}

/// Extract the root object's `"tag_name"` string from the GitHub release
/// JSON. Hand-rolled so the binary needs no JSON crate; it understands
/// object keys and string escapes, and a key only counts at the root
/// object's depth (a nested `tag_name` must not win).
fn parse_tag_name(json: &str) -> Option<String> {
    let bytes = json.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                let (text, next) = json_string(json, i)?;
                i = next;
                let mut colon = next;
                while colon < bytes.len() && bytes[colon].is_ascii_whitespace() {
                    colon += 1;
                }
                if depth == 1 && text == "tag_name" && bytes.get(colon) == Some(&b':') {
                    let mut value = colon + 1;
                    while value < bytes.len() && bytes[value].is_ascii_whitespace() {
                        value += 1;
                    }
                    if bytes.get(value) != Some(&b'"') {
                        return None;
                    }
                    return json_string(json, value).map(|(tag, _)| tag);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// Decode the JSON string starting at `start` (which must be a quote),
/// returning it and the index just past the closing quote.
fn json_string(json: &str, start: usize) -> Option<(String, usize)> {
    let bytes = json.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut out = Vec::new();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return String::from_utf8(out).ok().map(|text| (text, i + 1)),
            b'\\' => {
                i += 1;
                match *bytes.get(i)? {
                    b'"' => out.push(b'"'),
                    b'\\' => out.push(b'\\'),
                    b'/' => out.push(b'/'),
                    b'b' => out.push(0x08),
                    b'f' => out.push(0x0c),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'u' => {
                        let hex = json.get(i + 1..i + 5)?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        // Release tags are ASCII; reject surrogates rather
                        // than silently mangling a version string.
                        let ch = char::from_u32(code)?;
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        i += 4;
                    }
                    _ => return None,
                }
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    None
}

/// Minimal HTTPS GET on WinHTTP (`winhttp.dll`, a Windows system DLL).
/// Keeping it in-house preserves the zero-extra-dependency and
/// zero-non-system-DLL story; the read is bounded by `max_body`.
#[cfg(windows)]
mod native_http {
    use std::ffi::c_void;
    use std::ptr;

    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE,
    };

    /// Own an HINTERNET and close it on every return path.
    struct Handle(*mut c_void);

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: opened by WinHTTP below, closed exactly once.
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn https_get(host: &str, path: &str, headers: &str, max_body: usize) -> Option<Vec<u8>> {
        const TIMEOUT_MS: i32 = 10_000;

        let agent = wide("pound");
        // SAFETY: every pointer stays alive through its call (WinHTTP
        // copies the strings it needs) and the returned handles are
        // wrapped in Handle for unconditional cleanup.
        let session = Handle(unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        });
        if session.0.is_null() {
            return None;
        }
        unsafe {
            WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS);
        }

        let host = wide(host);
        let connection = Handle(unsafe { WinHttpConnect(session.0, host.as_ptr(), 443, 0) });
        if connection.0.is_null() {
            return None;
        }

        let verb = wide("GET");
        let object = wide(path);
        let request = Handle(unsafe {
            WinHttpOpenRequest(
                connection.0,
                verb.as_ptr(),
                object.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        });
        if request.0.is_null() {
            return None;
        }

        let headers = wide(headers);
        // u32::MAX (the Win32 (DWORD)-1 convention): the header block is
        // NUL-terminated, so WinHTTP measures it itself.
        let sent = unsafe {
            WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, ptr::null(), 0, 0, 0)
        };
        if sent == 0 || unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
            return None;
        }

        let mut status = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let status_ok = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                std::ptr::addr_of_mut!(status).cast(),
                &mut status_len,
                ptr::null_mut(),
            )
        };
        if status_ok == 0 || status != 200 {
            return None;
        }

        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut read = 0u32;
            let read_ok = unsafe {
                WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    &mut read,
                )
            };
            if read_ok == 0 {
                return None;
            }
            if read == 0 {
                break; // end of body
            }
            if body.len() + read as usize > max_body {
                return None;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
        Some(body)
    }
}

/// Build the PowerShell that runs the official installer. `open_path` is
/// reopened by the relaunched Pound; embedded quotes are doubled per
/// PowerShell escaping rules.
#[cfg(windows)]
fn installer_script(open_path: Option<&Path>) -> String {
    let open = open_path
        .map(|path| {
            let escaped = path.display().to_string().replace('"', "\"\"");
            format!(" -OpenPath \"{escaped}\"")
        })
        .unwrap_or_default();
    // Download-then-invoke so the script can take parameters
    // (`irm … | iex` cannot pass parameters).
    format!(
        "irm https://raw.githubusercontent.com/{REPO}/main/tools/install.ps1 \
         -OutFile \"$env:TEMP\\pound-update.ps1\"; \
         & \"$env:TEMP\\pound-update.ps1\" -Relaunch{open}"
    )
}

/// Live state of a running installer, streamed to the shell's toast
/// (owned by the Windows view's event loop).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Default)]
pub struct InstallerRun {
    /// The installer's own progress lines (Write-Step output).
    pub lines: Vec<String>,
    /// Its stderr (PowerShell error text) — why a failed run failed.
    pub errors: Vec<String>,
    pub finished: bool,
    pub success: bool,
}

/// Where the view keeps the running [`InstallerRun`], if any (the
/// worker thread fills it; the event loop drains it for the toast).
#[cfg_attr(not(windows), allow(dead_code))]
pub type InstallerSlot = Mutex<Option<InstallerRun>>;

/// Spawn the official installer with piped output so the caller can show
/// its progress (`run::read_installer_output` streams the lines). The
/// installer closes this running Pound itself (graceful, then force)
/// before replacing the exe, so the caller stays alive and shows progress
/// until then. `open_path` is reopened by the relaunched Pound.
#[cfg(windows)]
pub fn spawn_installer(open_path: Option<&Path>) -> std::io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &installer_script(open_path),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        // Piped too: PowerShell's error text is the only account of *why*
        // an installer failed (a download 404, a thrown step), and the
        // banner on a failed update quotes it.
        .stderr(Stdio::piped())
        .spawn()
}

/// Stream the installer's progress lines into `run` until it exits, then
/// record the outcome. stdout feeds the toast; stderr is drained on its
/// own thread (a full pipe would deadlock the child) and kept for the
/// failure message. The run lands as `finished`, `success` saying whether
/// the installer exited 0 — a failure means it never reached the replace
/// step, so this Pound is still the one running.
#[cfg(windows)]
pub fn read_installer_output(mut child: std::process::Child, run: Arc<InstallerSlot>) {
    use std::io::BufRead;

    let stderr = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            std::io::BufReader::new(stderr)
                .lines()
                .map_while(Result::ok)
                .filter(|line| !line.trim().is_empty())
                .collect::<Vec<String>>()
        })
    });
    if let Some(stdout) = child.stdout.take() {
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
        {
            if let Some(state) = run.lock().unwrap().as_mut() {
                state.lines.push(line);
            }
        }
    }
    let success = child.wait().map(|status| status.success()).unwrap_or(false);
    let errors = stderr
        .and_then(|thread| thread.join().ok())
        .unwrap_or_default();
    if let Some(state) = run.lock().unwrap().as_mut() {
        state.finished = true;
        state.success = success;
        state.errors = errors;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_are_detected() {
        assert!(is_newer("v0.5.0", "0.4.9"));
        assert!(is_newer("0.4.2", "v0.4.1"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(is_newer("0.10.0", "v0.9.0")); // numeric, not lexicographic
    }

    #[test]
    fn same_older_and_garbage_are_not_newer() {
        assert!(!is_newer("v0.4.0", "0.4.0"));
        assert!(!is_newer("v0.3.9", "0.4.0"));
        assert!(!is_newer("garbage", "0.4.0"));
        assert!(!is_newer("v0.5.0-beta", "0.4.0")); // prerelease: never nag
        assert!(!is_newer("", "0.4.0"));
    }

    #[test]
    fn plain_closes_exit_without_the_installer() {
        assert_eq!(plan_exit(ClosePromptAnswer::Discard, false), ExitPlan::Exit);
        assert_eq!(
            plan_exit(ClosePromptAnswer::Save { saved: true }, false),
            ExitPlan::Exit
        );
    }

    #[test]
    fn a_failed_save_keeps_the_app_open() {
        assert_eq!(
            plan_exit(ClosePromptAnswer::Save { saved: false }, false),
            ExitPlan::KeepOpen
        );
        // Even with an update pending: the buffer is still unsaved, and
        // the user has not confirmed discarding anything.
        assert_eq!(
            plan_exit(ClosePromptAnswer::Save { saved: false }, true),
            ExitPlan::KeepOpen
        );
    }

    #[test]
    fn only_the_update_flow_runs_the_installer() {
        assert_eq!(
            plan_exit(ClosePromptAnswer::Discard, true),
            ExitPlan::RunInstaller
        );
        assert_eq!(
            plan_exit(ClosePromptAnswer::Save { saved: true }, true),
            ExitPlan::RunInstaller
        );
    }

    #[cfg(windows)]
    #[test]
    fn installer_script_carries_the_open_path() {
        let script = installer_script(Some(Path::new("C:\\dir with space\\a.md")));
        assert!(script.contains("-Relaunch"));
        assert!(script.contains("-OpenPath \"C:\\dir with space\\a.md\""));

        assert!(installer_script(None).contains("-Relaunch"));
        assert!(!installer_script(None).contains("-OpenPath"));

        // Embedded quotes are doubled (PowerShell escaping).
        let quoted = installer_script(Some(Path::new("we\"ird.md")));
        assert!(quoted.contains("-OpenPath \"we\"\"ird.md\""));
    }

    #[test]
    fn release_json_yields_the_root_tag_name() {
        let json = r#"{
            "url": "https://api.github.com/repos/butageek/pound/releases/123",
            "assets": [{"name": "pound-0.22.0-win64.zip"}],
            "tag_name": "v0.22.1",
            "body": "mentions \"tag_name\" in prose"
        }"#;
        assert_eq!(parse_tag_name(json).as_deref(), Some("v0.22.1"));
    }

    #[test]
    fn nested_tag_names_do_not_win() {
        let json = r#"{"author":{"tag_name":"decoy"},"tag_name":"v0.24.0"}"#;
        assert_eq!(parse_tag_name(json).as_deref(), Some("v0.24.0"));
        // A nested tag_name with no root one is not the release tag.
        assert_eq!(parse_tag_name(r#"{"author":{"tag_name":"v9.9.9"}}"#), None);
        assert_eq!(parse_tag_name(r#"[{"tag_name":"v9.9.9"}]"#), None);
    }

    #[test]
    fn tag_name_escapes_and_malformed_json() {
        // Basic JSON escapes decode; GitHub tags are plain ASCII, so the
        // parser only needs the common cases (this guards the scanner).
        assert_eq!(
            parse_tag_name(r#"{"tag_name":"v0.2\u002e1"}"#).as_deref(),
            Some("v0.2.1")
        );
        assert_eq!(
            parse_tag_name(r#"{"tag_name":"v1.0.0\n"}"#).as_deref(),
            Some("v1.0.0\n")
        );
        // Wrong value type, missing value, truncated input, garbage.
        assert_eq!(parse_tag_name(r#"{"tag_name":12}"#), None);
        assert_eq!(parse_tag_name(r#"{"tag_name":}"#), None);
        assert_eq!(parse_tag_name(r#"{"tag_name":"v1.0.0"#), None);
        assert_eq!(parse_tag_name("not json"), None);
        assert_eq!(parse_tag_name(""), None);
    }

    #[test]
    fn installer_scripts_have_no_utf8_bom() {
        // `irm ... | iex` in PowerShell 7 chokes on a BOM; commit 3e3456c
        // fixed one that had slipped into install.ps1, so pin it here.
        for (name, bytes) in [
            ("install.ps1", &include_bytes!("../tools/install.ps1")[..]),
            (
                "uninstall.ps1",
                &include_bytes!("../tools/uninstall.ps1")[..],
            ),
        ] {
            assert!(
                !bytes.starts_with(b"\xef\xbb\xbf"),
                "{name} must not start with a UTF-8 BOM"
            );
        }
    }
}
