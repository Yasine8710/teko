# Kumo drop: your own ring actions (0.24.0)

Owner request 2026-12-02. Previews: Settings seats https://claude.ai/artifact/KHu3LHSJtDFczRtjtxs9Vj (v2), AI result https://claude.ai/artifact/RjfSBZw7ZPkcE5QA9AjLY9 (owner picked option 3: small chat, then Open in Chat).

## Owner decisions
- Settings > Kumo "Actions in the ring" is redone as 6 seats in ring order. Click a seat to edit it (rename, move earlier/later or drag, remove); click the first free seat to add a built-in or a new action of your own. No gaps; 6 is a hard limit (the corner layout test covers 6), so nothing can overflow the ring.
- Built-ins can be renamed (with "Original name" back). Shred's undo window and Tidy up's folder live in their seat editors; the separate undo row is gone.
- Your own action types: **Ask AI** (name + prompt) and **Open with a program** (name + Start menu name, alias or full path). Removing your own action deletes it.
- Ask AI result: the chat window opens small beside Kumo with the file attached and the prompt sent; when the answer ends an offer "Want to dig deeper? Open in Chat" slides up. Open in Chat (or the expand button) grows that same window into the normal chat, animated.

## Settings (saved keys stay, new keys default empty)
- `pebble_drop_actions`: ring order, built-in ids or `own1`..`own6`.
- `pebble_drop_own`: `[{id, name, kind: "ai"|"open", prompt, program}]`.
- `pebble_drop_names`: built-in id -> name ("" or missing = the translated name).
- `pebble_drop_tidy_to`: one folder for Tidy up ("" = by file type).
- `teko_core::drop::tidy_ring` cleans all of it on load and save (unknown ids, repeats, more than 6, own actions not in the ring, long names).

## How Ask AI runs
- `drop_run("ownN")` builds chat attachments in Rust: image (png/jpg/gif/webp base64; other images by OCR), PDF (base64), Office (text), text files, a folder (file list plus the text of up to 10 small text files). Then `chat::ask_small` opens the chat window at 400x520 above Kumo (inside the work area) and emits `chat://ask`.
- The chat page in `small` mode: no history, model or input tools; the expand button; the offer after the first answer. `chat_grow` animates the window to the normal centred 760x700 over 320 ms (SetWindowPos per frame, one call moves and sizes) while CSS grows the header, buttons and input.
- Alt+Q or the tray on a small window opens it full size (same thread).

## Open with a program
- `teko_win::control::open_with(program, paths)`: alias, Start menu shortcut, App Paths, or an existing full path; ShellExecute with the paths quoted as arguments (no shell, no `%` expansion). A missing program is the drop error `no_program`.

## 0.25.0 (owner, 2026-12-02)
- Fix: the small chat opened in the middle of the screen. `ask_small` runs on a worker thread and Kumo's window lives in a main-thread `thread_local`, so `pebble::rect()` gave None. Now `pebble::rect_off_main` asks the main thread (the pattern `cheatsheet.rs` already used). Live before the fix: small chat at (760,246) with Kumo at (1828,940).
- **Ask anything** (`chat`, `drop::ALWAYS`): a built-in that is always in the ring (rename and move, never remove; `tidy_ring` puts it first, and in a full ring saved before it the last built-in makes room, never an own action). Dropping on it opens the small chat with the files and no prompt; the input asks "What should Kumo do with it?". It takes any file: what the chat cannot read goes as a list of paths, kinds and sizes. Default ring: Ask anything, Shred, Tidy up, Zip, Extract text.

## Later (owner, not started)
- See 2026-12-01-kumo-drop.md Scope: "Ask about it" drop target.
