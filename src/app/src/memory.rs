//! What Pebble remembers, the app side: the list commands for Settings and the prompt hook the
//! bubble and chat call. The store is its own file (memory.db), opened on first use.

use crate::log;
use std::sync::Mutex;
use teko_core::memory::{self, Item, Store};
use teko_core::settings::Settings;

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&Store) -> memory::Result<T>) -> Result<T, String> {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Store::open(&memory::default_path()).map_err(|e| {
            log(&format!("memory open failed: {e}"));
            "Teko could not open its memory.".to_string()
        })?);
    }
    f(g.as_ref().expect("opened above")).map_err(|e| {
        log(&format!("memory error: {e}"));
        "Teko could not read or save its memory.".to_string()
    })
}

/// Adds the relevant remembered lines to `system` and returns them (for the "Used N memories"
/// line). Nothing happens when memory is off, empty, or unrelated to `query`. Never fails a
/// request: a broken memory file just means no memories.
pub fn apply(s: &Settings, query: &str, system: &mut String) -> Vec<String> {
    if !s.memory_enabled {
        return Vec::new();
    }
    let Ok(items) = with(|st| st.list()) else {
        return Vec::new();
    };
    let picked = memory::pick(&items, query);
    if picked.is_empty() {
        return Vec::new();
    }
    system.push_str(&memory::prompt_block(&picked));
    let ids: Vec<i64> = picked.iter().map(|i| i.id).collect();
    let _ = with(|st| st.record_use(&ids));
    picked.iter().map(|i| i.text.clone()).collect()
}

/// Every line with its on/off switch, for the backup file (#83).
pub(crate) fn lines() -> Result<Vec<teko_core::backup::Line>, String> {
    with(|st| st.list()).map(|items| {
        items
            .into_iter()
            .map(|i| teko_core::backup::Line {
                text: i.text,
                enabled: i.enabled,
            })
            .collect()
    })
}

/// Adds imported lines, keeping their on/off switch.
pub(crate) fn add_lines(lines: &[&teko_core::backup::Line]) -> Result<(), String> {
    with(|st| {
        for l in lines {
            if let Some(item) = st.add(&l.text)? {
                if !l.enabled {
                    st.set_enabled(item.id, false)?;
                }
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn memory_list() -> Result<Vec<Item>, String> {
    with(|st| st.list())
}

/// Adds a line; returns the new list. An empty line changes nothing.
#[tauri::command]
pub fn memory_add(text: String) -> Result<Vec<Item>, String> {
    with(|st| {
        st.add(&text)?;
        st.list()
    })
}

#[tauri::command]
pub fn memory_update(id: i64, text: String) -> Result<Vec<Item>, String> {
    with(|st| {
        st.update(id, &text)?;
        st.list()
    })
}

#[tauri::command]
pub fn memory_enable(id: i64, on: bool) -> Result<Vec<Item>, String> {
    with(|st| {
        st.set_enabled(id, on)?;
        st.list()
    })
}

#[tauri::command]
pub fn memory_delete(id: i64) -> Result<Vec<Item>, String> {
    with(|st| {
        st.delete(id)?;
        st.list()
    })
}

#[tauri::command]
pub fn memory_wipe() -> Result<(), String> {
    with(|st| st.wipe_all())
}
