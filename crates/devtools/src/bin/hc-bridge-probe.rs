//! T0.3 bridge probe binary: tests Windows text capture and replace on Ctrl+Alt+F9.

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("hc-bridge-probe is only supported on Windows.");
    std::process::exit(1);
}

#[cfg(target_os = "windows")]
mod win {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::Path;
    use std::process::ExitCode;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use chrono::Local;
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use handcraft_core::bridge::{BridgeError, ReplaceOutcome, TextBridge};
    use handcraft_os::windows::WindowsTextBridge;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EnumClipboardFormats, OpenClipboard,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetClassNameW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, MSG, PM_REMOVE,
        PeekMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW, SetForegroundWindow,
        ShowWindow, TranslateMessage, WM_DESTROY, WNDCLASSW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
    };

    const LOG_PATH: &str = "docs/phase0/raw/bridge-log.csv";
    const DEFAULT_SETTLE_MS: u64 = 150;

    pub fn run() -> ExitCode {
        let settle_ms = match parse_settle_ms() {
            Ok(ms) => ms,
            Err(msg) => {
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        };

        let bridge = match WindowsTextBridge::with_paste_settle(Duration::from_millis(settle_ms)) {
            Ok(b) => b,
            Err(err) => {
                eprintln!("Failed to initialize WindowsTextBridge: {err}");
                return ExitCode::FAILURE;
            }
        };

        let manager = match GlobalHotKeyManager::new() {
            Ok(m) => m,
            Err(err) => {
                eprintln!("Failed to initialize GlobalHotKeyManager: {err}");
                return ExitCode::FAILURE;
            }
        };

        let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F9);
        if let Err(err) = manager.register(hotkey) {
            eprintln!("Failed to register Ctrl+Alt+F9: {err}");
            return ExitCode::FAILURE;
        }

        if let Err(err) = ensure_csv_header(Path::new(LOG_PATH)) {
            eprintln!("Failed to prepare CSV log at {LOG_PATH}: {err}");
            return ExitCode::FAILURE;
        }

        println!("hc-bridge-probe running (settle_ms={settle_ms}).");
        println!("Focus any text box and press Ctrl+Alt+F9. Press Ctrl+C in this console to quit.");

        let rx = GlobalHotKeyEvent::receiver();
        let mut msg = MSG::default();
        loop {
            // Drain Win32 messages so the global hotkey and test window stay responsive.
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    return ExitCode::SUCCESS;
                }
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            if let Ok(event) = rx.try_recv()
                && event.id == hotkey.id()
                && event.state == HotKeyState::Pressed
            {
                run_probe_cycle(&bridge, settle_ms);
            }

            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn parse_settle_ms() -> Result<u64, String> {
        let mut args = std::env::args().skip(1);
        let mut settle_ms = DEFAULT_SETTLE_MS;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--settle-ms" => {
                    let val = args
                        .next()
                        .ok_or_else(|| "missing value after --settle-ms".to_string())?;
                    settle_ms = val
                        .parse::<u64>()
                        .map_err(|_| format!("invalid --settle-ms value: {val}"))?;
                }
                "--help" | "-h" => {
                    return Err("Usage: hc-bridge-probe [--settle-ms N]".to_string());
                }
                other => return Err(format!("unknown argument: {other}")),
            }
        }
        Ok(settle_ms)
    }

    fn run_probe_cycle(bridge: &WindowsTextBridge, settle_ms: u64) {
        let timestamp = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let (exe_name, window_class) = foreground_exe_and_class();
        let before_formats = clipboard_format_snapshot();

        let cap_start = Instant::now();
        let capture_res = bridge.capture();
        let cap_ms = cap_start.elapsed().as_millis();

        match capture_res {
            Ok(captured) => {
                let method = format!("{:?}", captured.method);
                let upper = format!("[HC] {}", captured.text.expose().to_uppercase());

                // Step (2): show a small topmost focus-taking Win32 test window for 500 ms,
                // then hide it and run replace() while we still hold the foreground lock.
                let rep_start = Instant::now();
                let replace_res = show_topmost_test_window(Duration::from_millis(500), || {
                    if captured.read_only {
                        bridge
                            .copy_to_clipboard(&upper)
                            .map(|()| ReplaceOutcome::Replaced)
                    } else {
                        bridge.replace(&captured.target, &upper)
                    }
                });
                let rep_ms = rep_start.elapsed().as_millis();
                let after_formats = clipboard_format_snapshot();
                let restored = match (&before_formats, &after_formats) {
                    (Some(b), Some(a)) => {
                        if b == a {
                            "yes"
                        } else {
                            "no"
                        }
                    }
                    _ => "unknown",
                };

                let status = match replace_res {
                    Ok(ReplaceOutcome::Replaced) => {
                        if captured.read_only {
                            "ok_readonly_copied"
                        } else {
                            "ok"
                        }
                    }
                    Ok(ReplaceOutcome::CopiedToClipboard { reason }) => {
                        { format!("copied_fallback_{reason:?}") }.leak()
                    }
                    Err(ref err) => error_kind(err),
                };

                println!(
                    "[{timestamp}] exe={exe_name} class={window_class} method={method} status={status} cap={cap_ms}ms rep={rep_ms}ms restored={restored}"
                );
                append_csv_row(
                    Path::new(LOG_PATH),
                    &timestamp,
                    &exe_name,
                    &window_class,
                    &method,
                    status,
                    cap_ms,
                    rep_ms,
                    settle_ms,
                    restored,
                );
            }
            Err(err) => {
                let kind = error_kind(&err);
                let after_formats = clipboard_format_snapshot();
                let restored = match (&before_formats, &after_formats) {
                    (Some(b), Some(a)) if b == a => "yes",
                    (Some(_), Some(_)) => "no",
                    _ => "unknown",
                };
                println!(
                    "[{timestamp}] exe={exe_name} class={window_class} status={kind} cap={cap_ms}ms restored={restored}"
                );
                append_csv_row(
                    Path::new(LOG_PATH),
                    &timestamp,
                    &exe_name,
                    &window_class,
                    "None",
                    kind,
                    cap_ms,
                    0,
                    settle_ms,
                    restored,
                );
            }
        }
    }

    fn error_kind(err: &BridgeError) -> &'static str {
        match err {
            BridgeError::NoFocusedText => "NoFocusedText",
            BridgeError::PasswordField => "PasswordField",
            BridgeError::ElevatedTarget => "ElevatedTarget",
            BridgeError::UnsupportedTarget(_) => "UnsupportedTarget",
            BridgeError::EmptyText => "EmptyText",
            BridgeError::TooLong { .. } => "TooLong",
            BridgeError::Timeout(_) => "Timeout",
            BridgeError::Clipboard(_) => "Clipboard",
            BridgeError::Os(_) => "Os",
        }
    }

    fn foreground_exe_and_class() -> (String, String) {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return ("unknown".to_string(), "unknown".to_string());
        }

        let mut class_buf = [0u16; 256];
        let class_len = unsafe { GetClassNameW(hwnd, class_buf.as_mut_ptr(), 256) };
        let class_name = if class_len > 0 {
            String::from_utf16_lossy(&class_buf[..class_len as usize])
        } else {
            "unknown".to_string()
        };

        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        let exe_name = if pid != 0 {
            process_exe_name(pid).unwrap_or_else(|| "unknown".to_string())
        } else {
            "unknown".to_string()
        };

        (exe_name, class_name)
    }

    fn process_exe_name(pid: u32) -> Option<String> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
        };
        unsafe {
            CloseHandle(handle);
        }
        if ok == 0 || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
    }

    fn clipboard_format_snapshot() -> Option<Vec<u32>> {
        if unsafe { OpenClipboard(null_mut()) } == 0 {
            return None;
        }
        let mut formats = Vec::new();
        let mut fmt = 0u32;
        loop {
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            formats.push(fmt);
        }
        unsafe {
            CloseClipboard();
        }
        Some(formats)
    }

    fn show_topmost_test_window<T>(duration: Duration, on_before_close: impl FnOnce() -> T) -> T {
        let class_name: Vec<u16> = "HandcraftProbePopup\0".encode_utf16().collect();
        let title: Vec<u16> = "Handcraft Probe\0".encode_utf16().collect();
        let hinstance = unsafe { GetModuleHandleW(null()) };

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(probe_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                120,
                120,
                280,
                120,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };
        if hwnd.is_null() {
            return on_before_close();
        }

        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }

        let deadline = Instant::now() + duration;
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
        let result = on_before_close();

        unsafe {
            DestroyWindow(hwnd);
        }
        // Drain WM_DESTROY.
        let mut drain_msg = MSG::default();
        while unsafe { PeekMessageW(&mut drain_msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&drain_msg);
                DispatchMessageW(&drain_msg);
            }
        }
        let _ = GetMessageW;
        result
    }

    unsafe extern "system" fn probe_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_DESTROY {
            unsafe {
                PostQuitMessage(0);
            }
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn ensure_csv_header(path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if !path.exists() {
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(path)?;
            writeln!(
                file,
                "timestamp,exe_name,window_class,capture_method,status,capture_ms,replace_ms,settle_ms,clipboard_restored"
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn append_csv_row(
        path: &Path,
        timestamp: &str,
        exe_name: &str,
        window_class: &str,
        capture_method: &str,
        status: &str,
        capture_ms: u128,
        replace_ms: u128,
        settle_ms: u64,
        restored: &str,
    ) {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(
                file,
                "{},{},{},{},{},{},{},{},{}",
                csv_escape(timestamp),
                csv_escape(exe_name),
                csv_escape(window_class),
                csv_escape(capture_method),
                csv_escape(status),
                capture_ms,
                replace_ms,
                settle_ms,
                csv_escape(restored),
            );
        }
    }

    fn csv_escape(s: &str) -> String {
        if s.contains(',') || s.contains('"') {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    }
}

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "windows")]
    {
        win::run()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::ExitCode::FAILURE
    }
}
