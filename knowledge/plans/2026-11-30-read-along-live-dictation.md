# Read-along card and live dictation (0.20.0)

Owner request 2026-11-30: highlight the word being read aloud so the reader can follow, and type dictated words while the person speaks, smart about self-corrections and background noise. Highlight style picked from a preview of eight: **F Hop** (a tiny mascot hops onto each word, sing-along "bouncing ball").

## Read-along
- One card window (`along`, `src/ui/along.html`, `app/src/along.rs`) beside Kumo, non-focusable, clicks pass through. It shows the selection's words; Rust sends `along://state` and `along://word`; the page asks `along_state` on load.
- Only for a selection read with Ctrl+Alt+R / Ctrl+Alt+T (`Run.card`), not for answers or Guide narration. Setting `read_along` (default on), Settings > Voice.
- Windows voices: exact word marks (`SpeechSynthesizerOptions.IncludeWordBoundaryMetadata`, cues from `TimedMetadataTracks`, `tts::speak_marked`), followed with `MediaPlaybackSession.Position` (`tts::position_ms`). Verified on this PC: "Press Esc to stop." marks 0/6/10/13.
- Provider (Gemini) voice: no word times. `teko_core::along::Streamed` maps samples played (`PcmPlayer::played`, waveOutGetPosition) to a word by its share of its piece's letters, with pauses after punctuation; a piece still arriving is assumed at least 14 chars/s long. Expect about one word of drift.
- A provider voice failing halfway hands the rest to Windows; the card keeps the full text and continues at the first word not heard.

## Live dictation
- Tap Ctrl+Alt+M to start; tap again, Esc, or 3 s of quiet (`Endpoint::dictation`) stops. Holding and letting go after 0.6 s still works (hold to talk).
- Every 0.9 s (max 2 in flight) the recording so far goes to Gemini with a live prompt (clean text, self-corrections applied, other voices and noises left out). `teko_core::along::Live`: a word is typed once two answers in a row agree on it and it is not among the 2 newest; a typed word two answers replace is erased with Backspace.
- On stop: the whole recording with the final prompt, then `Live::finish` erases from the first wrong word and types the rest, or (when erasing is unsafe) types only the words past the typed ones.
- Safety: one typing thread, in order; waits while Ctrl/Alt/Shift/Win are held (they would turn letters into shortcuts); stops for good if the foreground window changes or the field is a password; after any click or key from the person (`input::foreign_input`), never erases again.
- Quota: any live request failure pauses live words for the rest of the take; live words stop after 2 minutes (each request sends the whole recording). The last check still types everything.

## Not verified live
Real microphone (owner's is muted), real Gemini latency for live words, typing into Word/Chrome/Electron apps, the card position on two monitors and at 125-150 % scale. Rows in `tests/live-checklist.md`.
