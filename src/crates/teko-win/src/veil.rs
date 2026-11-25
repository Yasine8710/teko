//! Best-effort desktop guards. Secure attention, Win+L and other desktops remain outside our control.
//! Accessibility activation sequences and mouse escape need separate overlay/app handling.
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use teko_core::dock::Rect;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::*};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

/// Virtual-key policy. Windows may handle reserved shortcuts before this hook sees them.
pub fn blocked(vk: u32, alt: bool, ctrl: bool, win: bool, _shift: bool) -> bool {
    if (ctrl && alt && vk == 0x2e) || (win && vk == 0x4c) {
        return false;
    }
    matches!(vk, 0x5b | 0x5c)
        || win
        || (alt && matches!(vk, 0x09 | 0x1b | 0x73))
        || (ctrl && vk == 0x1b)
}

static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);
static DOWN: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];
static SWALLOWED: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Only fixed-size atomic operations and Win32 forwarding; no allocation, locks or panics.
    if code == HC_ACTION as i32 && lp.0 != 0 {
        let event = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let vk = event.vkCode as usize;
        if let (Some(down), Some(swallowed)) = (DOWN.get(vk), SWALLOWED.get(vk)) {
            let up = event.flags.contains(LLKHF_UP);
            down.store(!up, Ordering::Relaxed);
            if up {
                if swallowed.swap(false, Ordering::Relaxed) {
                    return LRESULT(1);
                }
            } else {
                let held = |a: usize, b: usize, c: usize| {
                    DOWN.get(a).is_some_and(|v| v.load(Ordering::Relaxed))
                        || DOWN.get(b).is_some_and(|v| v.load(Ordering::Relaxed))
                        || DOWN.get(c).is_some_and(|v| v.load(Ordering::Relaxed))
                };
                let swallow = blocked(
                    event.vkCode,
                    event.flags.contains(LLKHF_ALTDOWN) || held(0x12, 0xa4, 0xa5),
                    held(0x11, 0xa2, 0xa3),
                    held(0x5b, 0x5c, 0x5b),
                    held(0x10, 0xa0, 0xa1),
                );
                // Keep repeats and key-up paired even if modifiers are released first.
                if swallow || swallowed.load(Ordering::Relaxed) {
                    swallowed.store(true, Ordering::Relaxed);
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

struct Event(HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Own only while veiled. A dedicated message pump keeps the callback off the UI thread.
#[must_use = "keep the hook alive while veiled"]
pub struct KeyboardHook {
    thread: Option<JoinHandle<()>>,
    stop: Event,
}

impl KeyboardHook {
    pub fn install() -> Result<Self, String> {
        let stop =
            Event(unsafe { CreateEventW(None, true, false, None) }.map_err(|e| e.to_string())?);
        if HOOK_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("Veil keyboard hook already installed".into());
        }
        // The owner keeps this handle open until the worker has joined.
        let stop_handle = stop.0 .0 as usize;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("veil-keyboard".into())
            .spawn(move || {
                let stop_handle = HANDLE(stop_handle as *mut _);
                let mut msg = MSG::default();
                for (vk, state) in DOWN.iter().enumerate() {
                    // Generic modifier aliases would stay latched after a side-specific key-up.
                    state.store(
                        !matches!(vk, 0x10..=0x12) && unsafe { GetAsyncKeyState(vk as i32) } < 0,
                        Ordering::Relaxed,
                    );
                }
                for state in &SWALLOWED {
                    state.store(false, Ordering::Relaxed);
                }
                let hook = unsafe {
                    GetModuleHandleW(None).and_then(|m| {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(m.into()), 0)
                    })
                };
                match hook {
                    Ok(hook) => {
                        if tx.send(Ok(())).is_ok() {
                            'pump: loop {
                                let wake = unsafe {
                                    MsgWaitForMultipleObjects(
                                        Some(&[stop_handle]),
                                        false,
                                        INFINITE,
                                        QS_ALLINPUT,
                                    )
                                };
                                if wake != WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                                    break;
                                }
                                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }
                                    .as_bool()
                                {
                                    if msg.message == WM_QUIT
                                        || unsafe { WaitForSingleObject(stop_handle, 0) }
                                            == WAIT_OBJECT_0
                                    {
                                        break 'pump;
                                    }
                                    unsafe {
                                        let _ = TranslateMessage(&msg);
                                        DispatchMessageW(&msg);
                                    }
                                }
                            }
                        }
                        unsafe {
                            let _ = UnhookWindowsHookEx(hook);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.to_string()));
                    }
                }
                HOOK_ACTIVE.store(false, Ordering::Release);
            });
        let thread = match thread {
            Ok(t) => t,
            Err(e) => {
                HOOK_ACTIVE.store(false, Ordering::Release);
                return Err(e.to_string());
            }
        };
        match rx.recv() {
            Ok(Ok(())) => Ok(Self {
                thread: Some(thread),
                stop,
            }),
            result => {
                let _ = thread.join();
                Err(match result {
                    Ok(Err(e)) => e,
                    _ => "Keyboard hook thread stopped".into(),
                })
            }
        }
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        // Event signaling cannot fail from a full message queue; the handle is still ours.
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Full monitor bounds, including taskbars, in the caller's DPI coordinate space.
pub fn monitor_rects() -> windows::core::Result<Vec<Rect>> {
    unsafe extern "system" fn collect(
        _: HMONITOR,
        _: HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> windows::core::BOOL {
        let rect = unsafe { *rect };
        let out = unsafe { &mut *(data.0 as *mut Vec<Rect>) };
        // Allocation failure must not unwind through the Windows callback.
        if out.try_reserve(1).is_err() {
            return false.into();
        }
        out.push(Rect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        });
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut out as *mut Vec<Rect> as isize),
        )
        .ok()?;
    }
    Ok(out)
}

/// Call from the overlay's timer; never steals activation from its code-entry control.
///
/// # Safety
/// `window` must be a live overlay HWND owned by the caller.
pub unsafe fn reassert_topmost(window: HWND) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
}

const POLICY_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
const POLICY_VALUE: &str = "DisableTaskMgr";
const JOURNAL: &str = "TekoVeilRestore";

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

// Registry operations and the mutex must stay on the acquiring thread.
struct PolicyAccess {
    key: Key,
    mutex: HANDLE,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for PolicyAccess {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.mutex);
            let _ = CloseHandle(self.mutex);
        }
    }
}

fn check(status: WIN32_ERROR) -> Result<(), String> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("Veil registry error {}", status.0))
    }
}

impl PolicyAccess {
    fn open(path: &str) -> Result<Self, String> {
        let name = HSTRING::from(format!(
            "Global\\TekoVeilPolicy-{}",
            path.replace('\\', "_")
        ));
        let mutex = unsafe { CreateMutexW(None, true, &name) }.map_err(|e| e.to_string())?;
        // Refuse existing owners, including recursive acquisition on this thread.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = CloseHandle(mutex);
            }
            return Err("Veil policy is already owned".into());
        }
        let mut key = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        };
        if let Err(e) = check(status) {
            unsafe {
                let _ = ReleaseMutex(mutex);
                let _ = CloseHandle(mutex);
            }
            return Err(e);
        }
        Ok(Self {
            key: Key(key),
            mutex,
            _thread: std::marker::PhantomData,
        })
    }

    fn read(&self, name: &str) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>, String> {
        let name = HSTRING::from(name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0;
        let status = unsafe {
            RegQueryValueExW(
                self.key.0,
                &name,
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(status)?;
        if size > 65536 {
            return Err("Veil policy value too large".into());
        }
        let mut data = vec![0; size as usize];
        check(unsafe {
            RegQueryValueExW(
                self.key.0,
                &name,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        })?;
        data.truncate(size as usize);
        Ok(Some((kind, data)))
    }

    fn write(&self, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<(), String> {
        check(unsafe { RegSetValueExW(self.key.0, &HSTRING::from(name), None, kind, Some(data)) })
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let status = unsafe { RegDeleteValueW(self.key.0, &HSTRING::from(name)) };
        if status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            check(status)
        }
    }

    fn flush(&self) -> Result<(), String> {
        check(unsafe { RegFlushKey(self.key.0) })
    }

    fn restore(&self) -> Result<bool, String> {
        let Some((kind, data)) = self.read(JOURNAL)? else {
            return Ok(false);
        };
        if kind != REG_BINARY || data.len() < 5 || data[0] > 1 || (data[0] == 0 && data.len() != 5)
        {
            return Err("Invalid Veil restore journal; preserved for recovery".into());
        }
        if data[0] == 0 {
            self.delete(POLICY_VALUE)?;
        } else {
            let kind = REG_VALUE_TYPE(u32::from_le_bytes([data[1], data[2], data[3], data[4]]));
            self.write(POLICY_VALUE, kind, &data[5..])?;
        }
        self.flush()?;
        self.delete(JOURNAL)?;
        self.flush()?;
        Ok(true)
    }
}

/// Restores the exact previous value (including absence). Drop failures leave a durable journal.
/// Call `restore_on_startup` before enabling Veil; this is not a running crash watchdog.
#[must_use = "keep the policy guard alive while veiled"]
pub struct TaskManagerPolicy {
    access: PolicyAccess,
}

impl TaskManagerPolicy {
    pub fn enable() -> Result<Self, String> {
        Self::enable_at(POLICY_KEY)
    }

    fn enable_at(path: &str) -> Result<Self, String> {
        let access = PolicyAccess::open(path)?;
        if access.read(JOURNAL)?.is_some() {
            return Err("Restore the previous Veil policy before enabling".into());
        }
        let mut journal = vec![0; 5];
        if let Some((kind, data)) = access.read(POLICY_VALUE)? {
            if data.len() > 65531 {
                return Err("Veil policy value too large to journal".into());
            }
            journal[0] = 1;
            journal[1..5].copy_from_slice(&kind.0.to_le_bytes());
            journal.extend_from_slice(&data);
        }
        access.write(JOURNAL, REG_BINARY, &journal)?;
        // Persist original state before disabling anything, even across process crashes.
        access.flush()?;
        let guard = Self { access };
        guard
            .access
            .write(POLICY_VALUE, REG_DWORD, &1u32.to_le_bytes())?;
        Ok(guard)
    }

    pub fn restore(&mut self) -> Result<(), String> {
        self.access.restore().map(|_| ())
    }

    pub fn restore_on_startup() -> Result<bool, String> {
        Self::restore_at(POLICY_KEY)
    }

    fn restore_at(path: &str) -> Result<bool, String> {
        PolicyAccess::open(path)?.restore()
    }
}

impl Drop for TaskManagerPolicy {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_policy() {
        for vk in [0x09, 0x1b, 0x73] {
            assert!(blocked(vk, true, false, false, false));
        }
        assert!(blocked(0x1b, false, true, false, false));
        assert!(blocked(0x1b, false, true, false, true));
        for vk in [0x5b, 0x5c] {
            assert!(blocked(vk, false, false, false, false));
        }
        for vk in [0x09, 0x44, 0x25, 0x27] {
            assert!(blocked(vk, false, true, true, false));
        }
        assert!(!blocked(0x4c, false, false, true, false));
        assert!(!blocked(0x2e, true, true, false, false));
        for vk in [0x41, 0x30, 0x0d, 0x08, 0x09, 0x10] {
            assert!(!blocked(vk, false, false, false, false));
            assert!(!blocked(vk, false, false, false, true));
        }
        assert!(!blocked(u32::MAX, false, false, false, false));
    }

    struct Scratch(String);
    impl Scratch {
        fn new(tag: &str) -> Self {
            Self(format!(
                r"Software\TekoTest\veil-{tag}-{}",
                std::process::id()
            ))
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str()));
            }
        }
    }

    #[test]
    fn registry_restores_absence_and_exact_values() {
        let path = Scratch::new("restore");
        for old in [
            None,
            Some((REG_DWORD, 0u32.to_le_bytes().to_vec())),
            Some((REG_DWORD, 1u32.to_le_bytes().to_vec())),
            Some((REG_BINARY, vec![3, 7, 0, 9, 4])),
        ] {
            {
                let access = PolicyAccess::open(&path.0).unwrap();
                if let Some((kind, data)) = &old {
                    access.write(POLICY_VALUE, *kind, data).unwrap();
                } else {
                    access.delete(POLICY_VALUE).unwrap();
                }
            }
            {
                let guard = TaskManagerPolicy::enable_at(&path.0).unwrap();
                assert_eq!(
                    guard.access.read(POLICY_VALUE).unwrap(),
                    Some((REG_DWORD, 1u32.to_le_bytes().to_vec()))
                );
            }
            let access = PolicyAccess::open(&path.0).unwrap();
            assert_eq!(access.read(POLICY_VALUE).unwrap(), old);
            assert_eq!(access.read(JOURNAL).unwrap(), None);
        }
    }

    #[test]
    fn startup_replays_journal_and_is_idempotent() {
        let path = Scratch::new("crash");
        let guard = TaskManagerPolicy::enable_at(&path.0).unwrap();
        // Close handles without running the policy destructor, simulating a dead process.
        let guard = std::mem::ManuallyDrop::new(guard);
        let access = unsafe { std::ptr::read(&guard.access) };
        drop(access);
        assert!(TaskManagerPolicy::restore_at(&path.0).unwrap());
        assert!(!TaskManagerPolicy::restore_at(&path.0).unwrap());
        assert_eq!(
            PolicyAccess::open(&path.0)
                .unwrap()
                .read(POLICY_VALUE)
                .unwrap(),
            None
        );
    }

    #[test]
    fn active_policy_rejects_second_owner_and_startup_restore() {
        let path = Scratch::new("exclusive");
        let guard = TaskManagerPolicy::enable_at(&path.0).unwrap();
        assert!(TaskManagerPolicy::enable_at(&path.0).is_err());
        assert!(TaskManagerPolicy::restore_at(&path.0).is_err());
        assert_eq!(
            guard.access.read(POLICY_VALUE).unwrap(),
            Some((REG_DWORD, 1u32.to_le_bytes().to_vec()))
        );
        drop(guard);
        assert!(!TaskManagerPolicy::restore_at(&path.0).unwrap());
    }

    #[test]
    fn pending_or_corrupt_journal_is_never_overwritten() {
        let path = Scratch::new("corrupt");
        {
            let access = PolicyAccess::open(&path.0).unwrap();
            access.write(JOURNAL, REG_BINARY, &[9]).unwrap();
            access
                .write(POLICY_VALUE, REG_DWORD, &42u32.to_le_bytes())
                .unwrap();
        }
        assert!(TaskManagerPolicy::enable_at(&path.0).is_err());
        assert!(TaskManagerPolicy::restore_at(&path.0).is_err());
        let access = PolicyAccess::open(&path.0).unwrap();
        assert_eq!(
            access.read(POLICY_VALUE).unwrap(),
            Some((REG_DWORD, 42u32.to_le_bytes().to_vec()))
        );
    }
}
