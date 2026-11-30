//! What to do when Teko's own window thread stops answering: keep evidence, then start fresh.

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::Debug::{MiniDumpNormal, MiniDumpWriteDump};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `teko.exe --hang-dump <pid> <path>` writes a dump of `pid` and exits, before Teko starts.
pub const HELPER_FLAG: &str = "--hang-dump";

/// Writes a small memory dump of process `pid` (every thread's stack) to `path`.
/// Must run in another process: dumping yourself can deadlock on a lock a stuck thread holds.
pub fn write_dump_of(pid: u32, path: &Path) -> Result<(), String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid) }
        .map_err(|e| e.to_string())?;
    // Threads still running in the target can change memory mid-dump (ERROR_PARTIAL_COPY): retry.
    let attempt = || {
        std::fs::File::create(path)
            .map_err(|e| e.to_string())
            .and_then(|file| {
                unsafe {
                    MiniDumpWriteDump(
                        process,
                        pid,
                        HANDLE(file.as_raw_handle()),
                        MiniDumpNormal,
                        None,
                        None,
                        None,
                    )
                }
                .map_err(|e| e.to_string())
            })
    };
    let r = attempt().or_else(|_| attempt()).or_else(|_| attempt());
    unsafe {
        let _ = CloseHandle(process);
    }
    r
}

/// Entry for the helper copy: `Some(exit code)` when started with `HELPER_FLAG`, else `None`.
pub fn helper_main(args: impl IntoIterator<Item = String>) -> Option<i32> {
    let mut args = args.into_iter().skip(1);
    if args.next().as_deref() != Some(HELPER_FLAG) {
        return None;
    }
    let (Some(Ok(pid)), Some(path)) = (args.next().map(|p| p.parse::<u32>()), args.next()) else {
        return Some(2);
    };
    Some(if write_dump_of(pid, Path::new(&path)).is_ok() {
        0
    } else {
        1
    })
}

/// Dumps this process from a helper copy of `exe`, waiting at most `timeout`. `path` is only
/// replaced by a complete dump: a helper that hangs or fails leaves the previous one.
pub fn dump_via_helper(exe: &Path, path: &Path, timeout: Duration) -> Result<(), String> {
    let part = path.with_extension("dmp.part");
    let mut cmd = Command::new(exe);
    cmd.arg(HELPER_FLAG)
        .arg(std::process::id().to_string())
        .arg(&part)
        .creation_flags(CREATE_NO_WINDOW);
    keep_if_written(cmd, &part, path, timeout)
}

fn keep_if_written(
    mut cmd: Command,
    part: &Path,
    path: &Path,
    timeout: Duration,
) -> Result<(), String> {
    let _ = std::fs::remove_file(part);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(part);
            return Err(format!("no dump within {} s", timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let size = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if !status.success() || size == 0 {
        let _ = std::fs::remove_file(part);
        return Err(format!("dump helper ended with {status}, {size} bytes"));
    }
    std::fs::rename(part, path).map_err(|e| e.to_string())
}

/// Starts `exe` again in `secs` seconds, from a helper that outlives this process (the
/// single-instance check would otherwise hand the new copy to this frozen one).
pub fn relaunch_in(exe: &Path, secs: u32) -> Result<(), String> {
    let script = format!(
        "ping -n {} 127.0.0.1 >nul & start \"\" \"{}\"",
        secs + 1,
        exe.display()
    );
    std::process::Command::new("cmd")
        .args(["/C", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("teko-hang-{name}-{}.dmp", std::process::id()))
    }

    fn cmd(script: &str) -> Command {
        let mut c = Command::new("cmd");
        // raw_arg: cmd does not understand Rust's \" quoting.
        c.arg("/C").raw_arg(script).creation_flags(CREATE_NO_WINDOW);
        c
    }

    #[test]
    fn a_dump_of_another_process_is_written_and_not_empty() {
        let mut child = cmd("ping -n 20 127.0.0.1 >nul").spawn().unwrap();
        let p = temp("other");
        let r = write_dump_of(child.id(), &p);
        let _ = child.kill();
        let _ = child.wait();
        r.unwrap();
        assert!(std::fs::metadata(&p).unwrap().len() > 1_000);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn a_helper_that_hangs_is_stopped_in_time_and_the_old_dump_is_kept() {
        let (path, part) = (temp("hung"), temp("hung-part"));
        std::fs::write(&path, b"old dump").unwrap();
        let t = Instant::now();
        let r = keep_if_written(
            cmd("ping -n 30 127.0.0.1 >nul"),
            &part,
            &path,
            Duration::from_secs(1),
        );
        assert!(r.is_err());
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "the watchdog never waits forever"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"old dump");
        assert!(!part.exists());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_helper_that_writes_nothing_keeps_the_old_dump() {
        let (path, part) = (temp("empty"), temp("empty-part"));
        std::fs::write(&path, b"old dump").unwrap();
        let script = format!("type nul > \"{}\"", part.display());
        assert!(keep_if_written(cmd(&script), &part, &path, Duration::from_secs(10)).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old dump");
        assert!(!part.exists());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_written_dump_replaces_the_old_one() {
        let (path, part) = (temp("ok"), temp("ok-part"));
        std::fs::write(&path, b"old dump").unwrap();
        let script = format!("echo new> \"{}\"", part.display());
        keep_if_written(cmd(&script), &part, &path, Duration::from_secs(10)).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"new"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn only_the_helper_flag_runs_the_helper() {
        assert_eq!(helper_main(["teko.exe".into()]), None);
        assert_eq!(helper_main(["teko.exe".into(), "--other".into()]), None);
        assert_eq!(
            helper_main([
                "teko.exe".into(),
                HELPER_FLAG.into(),
                "x".into(),
                "y".into()
            ]),
            Some(2),
            "a bad pid fails without starting Teko"
        );
    }
}
