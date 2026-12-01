//! Kumo as an OLE drop target: a file or folder dragged from Explorer (or anywhere that drags
//! files) onto Kumo's window. Only file drags count; text and links are refused. Kumo answers
//! "copy", never "move", so the source never deletes its file after a drop.

use std::cell::RefCell;
use std::path::PathBuf;
use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium,
    RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

/// What a drag does over Kumo, in screen pixels.
#[derive(Debug, Clone)]
pub enum Drag {
    Enter((i32, i32)),
    Over((i32, i32)),
    Leave,
    Drop(Vec<PathBuf>, (i32, i32)),
}

type Hook = Box<dyn Fn(Drag)>;

#[implement(IDropTarget)]
struct Target {
    hook: Hook,
    files: RefCell<bool>,
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn paths(data: &IDataObject) -> Vec<PathBuf> {
    let mut out = Vec::new();
    unsafe {
        let Ok(mut medium) = data.GetData(&hdrop_format()) else {
            return out;
        };
        let drop = HDROP(medium.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..got])));
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}

fn effect(e: *mut DROPEFFECT, ok: bool) {
    if !e.is_null() {
        unsafe { *e = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        e: *mut DROPEFFECT,
    ) -> Result<()> {
        let files = data
            .as_ref()
            .is_some_and(|d| unsafe { d.QueryGetData(&hdrop_format()) }.is_ok());
        *self.files.borrow_mut() = files;
        effect(e, files);
        if files {
            (self.hook)(Drag::Enter((pt.x, pt.y)));
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let files = *self.files.borrow();
        effect(e, files);
        if files {
            (self.hook)(Drag::Over((pt.x, pt.y)));
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if std::mem::take(&mut *self.files.borrow_mut()) {
            (self.hook)(Drag::Leave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        e: *mut DROPEFFECT,
    ) -> Result<()> {
        let files = std::mem::take(&mut *self.files.borrow_mut());
        let got = data.as_ref().map(paths).unwrap_or_default();
        effect(e, files && !got.is_empty());
        if files && !got.is_empty() {
            (self.hook)(Drag::Drop(got, (pt.x, pt.y)));
        }
        Ok(())
    }
}

/// Starts (with a hook) or stops (None) taking file drags on `hwnd`. Call on the window's thread.
/// A start always registers afresh, so repeating it is safe.
pub fn accept(hwnd: HWND, hook: Option<Hook>) -> Result<()> {
    unsafe {
        let _ = RevokeDragDrop(hwnd); // not registered (or stripped): nothing to undo
        if let Some(hook) = hook {
            let _ = OleInitialize(None); // already done by Tauri on its main thread: S_FALSE
            let t: IDropTarget = Target {
                hook,
                files: RefCell::new(false),
            }
            .into();
            RegisterDragDrop(hwnd, &t)?;
        }
        Ok(())
    }
}

/// True while the window holds a drop target (Windows keeps it as a window property).
#[cfg(test)]
fn registered(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetPropW;
    !unsafe { GetPropW(hwnd, windows::core::w!("OleDropTargetInterface")) }
        .0
        .is_null()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use windows::core::HSTRING;
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};

    /// What Explorer hands over when a file is dragged: the item's own data object (CF_HDROP).
    fn shell_data(path: &std::path::Path) -> IDataObject {
        unsafe {
            let _ = OleInitialize(None);
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)
                    .unwrap();
            item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)
                .unwrap()
        }
    }

    #[test]
    fn a_dragged_file_reaches_the_hook_with_its_path_and_copy_never_move() {
        let f = std::env::temp_dir().join(format!("teko-drop-{}.txt", std::process::id()));
        std::fs::write(&f, "x").unwrap();
        let data = shell_data(&f);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let t: IDropTarget = Target {
            hook: Box::new(move |d| s2.lock().unwrap().push(d)),
            files: RefCell::new(false),
        }
        .into();
        let pt = POINTL { x: 10, y: 20 };
        let mut e = DROPEFFECT(0);
        unsafe {
            t.DragEnter(&data, MODIFIERKEYS_FLAGS(0), pt, &mut e)
                .unwrap();
            assert_eq!(e, DROPEFFECT_COPY);
            t.DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 11, y: 21 }, &mut e)
                .unwrap();
            t.Drop(&data, MODIFIERKEYS_FLAGS(0), pt, &mut e).unwrap();
            assert_eq!(e, DROPEFFECT_COPY);
        }
        let got = seen.lock().unwrap();
        assert!(matches!(got[0], Drag::Enter((10, 20))));
        assert!(matches!(got[1], Drag::Over((11, 21))));
        match &got[2] {
            Drag::Drop(p, (10, 20)) => assert_eq!(p, &vec![f.clone()]),
            other => panic!("expected a drop, got {other:?}"),
        }
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn accept_registers_afresh_and_revokes() {
        let w = crate::PebbleWindow::new().unwrap();
        assert!(accept(w.hwnd(), Some(Box::new(|_| {}))).is_ok());
        assert!(registered(w.hwnd()));
        assert!(
            accept(w.hwnd(), Some(Box::new(|_| {}))).is_ok(),
            "a second start registers afresh"
        );
        assert!(registered(w.hwnd()));
        assert!(accept(w.hwnd(), None).is_ok());
        assert!(!registered(w.hwnd()));
        assert!(accept(w.hwnd(), None).is_ok());
    }
}
