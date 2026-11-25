//! What to do when Teko's own window thread stops answering: keep evidence, then start fresh.

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::Debug::{MiniDumpNormal, MiniDumpWriteDump};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Writes a small memory dump of this process (every thread's stack) to `path`.
pub fn write_dump(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    unsafe {
        MiniDumpWriteDump(
            GetCurrentProcess(),
            GetCurrentProcessId(),
            HANDLE(file.as_raw_handle()),
            MiniDumpNormal,
            None,
            None,
            None,
        )
    }
    .map_err(|e| e.to_string())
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

    #[test]
    fn a_dump_of_this_test_process_is_written_and_not_empty() {
        let p = std::env::temp_dir().join(format!("teko-test-{}.dmp", std::process::id()));
        // Other test threads are busy while the dump is taken: Windows may report a partial copy.
        let ok = (0..5).any(|_| write_dump(&p).is_ok());
        assert!(ok);
        assert!(std::fs::metadata(&p).unwrap().len() > 10_000);
        let _ = std::fs::remove_file(p);
    }
}
