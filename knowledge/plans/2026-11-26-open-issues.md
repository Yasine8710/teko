# Open issues, one by one (2026-11-26)

Owner said: do them all one by one and close them. Order is cheapest and least risky first. UI pieces get ONE preview round (owner rule: preview before implementing, no questions about design).

| Order | Issue | Work | Needs the owner |
|---|---|---|---|
| 1 | #16 UI languages | fr, ar, es, de string files for every key in en.json, RTL check in every window, UI tests per language | read a few Arabic/French screens |
| 2 | #50 read-aloud while streaming | speak finished sentences while the answer streams | none |
| 3 | #35 voice polish | phrase detector (5 languages) for "make this shorter", Esc order (voice first), mic level meter | meter look (preview) |
| 4 | #40 Pebble reacts | one state machine in teko-pebble, unit tests for every transition, budget test | none |
| 5 | #41 dictation | second shortcut, record, transcribe, clean up, paste in place, password-field refusal | live check |
| 6 | #42 screen-aware ask | region + OCR + "what will be sent" confirm, no send without a click | confirm card look (preview) |
| 7 | #43 memory | SQLite snippets, relevance match, Settings > Memory list, "used 2 memories" line | list look (preview) |
| 8 | #31 Actions tab | edit, hide, reset built-ins, custom actions, per-action model | tab look (preview) |
| 9 | #36 History and About tabs, tutorial replay | tabs, replay from Settings and tray | tabs look (preview) |
| 10 | #37 themes | Light, Dark, System tokens, screenshot every window in both | theme look (preview) |
| 11 | #25 trademark | web search report for "Teko" in software classes, written into the issue | legal advice is not included |
| 12 | #23 updater | Tauri updater, signed manifest, public releases repo | OK to create a PUBLIC repo, signing key kept local |
| end | #24, #28 | #24 is the owner's own sign-off of every checklist row; #28 closes when its children close | all of it |

Rules for each issue: tests first for logic, `scripts/check.ps1` green (3 desktop-focus tests in teko-win are known to fail when the test window cannot take the foreground), one commit per issue, version bump, close the issue with a comment saying what was verified and what was not. Live checks that need real input on the owner's desktop go into `tests/live-checklist.md`, not into a claim.
