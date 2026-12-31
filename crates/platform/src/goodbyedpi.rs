//! Control the Windows `GoodbyeDPI` service (and silently stop `WinDivert` when possible).
use crate::util::system;
use std::os::windows::process::CommandExt;
use std::process::{Command, Output, Stdio};
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{WaitForSingleObject, CREATE_NO_WINDOW};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const SERVICE: &str = "GoodbyeDPI";
const DRIVER: &str = "WinDivert";

fn sc(args: &[&str]) -> Option<Output> {
    Command::new(system("sc.exe")).args(args).creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::null()).output().ok()
}

/// Whether the `GoodbyeDPI` service is currently in the `RUNNING` state.
pub fn is_running() -> bool {
    let Some(out) = sc(&["query", SERVICE]) else { return false };
    String::from_utf8_lossy(&out.stdout).contains("RUNNING")
}

fn run_elevated(file: &str, args: &str) -> bool {
    let file_h = HSTRING::from(file);
    let args_h = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file_h.as_ptr()),
        lpParameters: PCWSTR(args_h.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_err() {
            return false;
        }
        if !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, 10_000);
            let _ = CloseHandle(info.hProcess);
        }
    }
    true
}

fn wait_for(expected: bool) -> bool {
    let mut state = is_running();
    for _ in 0..8 {
        if state == expected {
            return state;
        }
        std::thread::sleep(Duration::from_millis(200));
        state = is_running();
    }
    state
}

/// Start or stop `GoodbyeDPI`. Falls back to UAC only if `GoodbyeDPI` itself denies access.
/// When stopping without UAC, attempts to stop `WinDivert` silently without prompting.
pub fn set(on: bool) -> bool {
    if on {
        let out = sc(&["start", SERVICE]);
        if out.as_ref().and_then(|o| o.status.code()) == Some(5) {
            run_elevated(&system("sc.exe"), "start GoodbyeDPI");
        }
        wait_for(true)
    } else {
        let out = sc(&["stop", SERVICE]);
        if out.as_ref().and_then(|o| o.status.code()) == Some(5) {
            run_elevated(&system("cmd.exe"), "/c sc stop GoodbyeDPI & sc stop WinDivert");
        } else {
            let _ = wait_for(false);
            let _ = sc(&["stop", DRIVER]);
        }
        wait_for(false)
    }
}
