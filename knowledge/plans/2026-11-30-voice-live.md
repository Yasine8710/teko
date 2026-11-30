# Voice command: live transcript, faster reply, higher accuracy

Status: built 2026-11-30 (owner approved the preview `results/voice-live-preview.html`, and sending the window title and Start menu names). Not committed, not live-checked with a microphone.

## Spike result (2026-11-30): Gemini Live gives no partials
`gemini-3.1-flash-live-preview`, `inputAudioTranscription: {}`, VAD 500 ms, two SAPI test WAVs streamed in real time (50 ms chunks). The transcript came back as **one piece, about 1.25 s after the audio ended**, nothing while speaking; the final at +2.0 to +2.4 s. Not good enough for words on the card, and slower than today's audio plan. Live code removed (no new dependency).

Fallback built instead, from code that was already there: while the person speaks, one `stream_resilient` transcription request at a time on the audio so far (`teko_ai::agent::words`, every `LIVE_EVERY_MS` = 700 ms of new audio). Measured with `cargo run -p teko --example live -- <wav>`:
- "Open Spotify and then turn the volume down to thirty percent" (4.7 s): words at 2.2, 3.3, 4.3, 5.3 s, each about 1.1 s behind the voice; audio plan 1.36 s after the end, `heard, open, volume`.
- "Make a folder called bakery ... preview it" (7.0 s): six updates, ~1.1 to 1.5 s behind; plan 2.6 s after the end, `heard, folder, write_file, open_folder, serve`.
- The audio plan's `heard` once came back as "30%pers": the live words and the plan's words are separate requests, and the card keeps the plan's words when they differ.

## Built
- `audio.rs`: `Recorder::start_with` hands each 50 ms tick the audio so far; `start` is unchanged for the other callers.
- `agent.rs`: live words (`agent://partial`, not kept in the replay log, only while listening or thinking); the window in front, the UI language and the Start menu app names go with the audio (`command::context_note`, at most 200 names, app list read once per run); one retry on `gemini-flash-latest` from the heard words when the plan is rejected.
- `endpoint.rs`: end of speech after 800 ms of quiet (was 1100).
- Card: words fade in one by one in the muted colour with a caret while listening (as in the preview); the plan's `heard` keeps them when they say the same, or replaces them.
- Not built: streaming the plan (steps need the whole checked plan; the live words already show what was heard), the Live socket (spike above), the local lane (no transcript before the plan is back, so it would not save time), the eval set (next).

The sections below are the plan as written before the spike.

## What the owner asked
Voice command that gets the request right nearly every time, answers faster, and shows the words on the card while the person is still speaking.

## How it works today (from the code)
`agent.rs` records 16 kHz mono 16-bit PCM (`audio.rs`), `endpoint.rs` waits for 1100 ms of quiet, `Recorder::stop` builds a WAV, `teko_ai::agent::plan` sends it base64 to `generateContent` (not streamed) with `command::SYSTEM` + `declarations()`, `mode: ANY`, temperature 0, thinking `minimal`, flash-lite first then flash on busy/quota. Only when the whole answer is back does `Plan::from_calls` run, then `command::prepare` (`control::context` + Windows Search), then the card gets `agent://plan` with `heard`. While the person speaks the card shows only the ring and "Listening". No words appear until the plan is done.

## Latency breakdown (after the person stops talking)

| Stage | Now | Where | Evidence |
|---|---|---|---|
| End of speech detected | 1100 ms quiet + up to 50 ms tick | `endpoint.rs` `END_QUIET_MS`, `TICK_MS` | code |
| Stop capture, build WAV | one capture buffer, tens of ms | `audio.rs` `Recorder::stop` joins the thread | code, not timed |
| Upload | 32 KB/s of speech, +33 % base64 (4 s = ~170 KB) | `agent.rs` `parts()` | code; network not timed |
| Gemini audio to plan | ~1 s quiet, 2 to 5 s busy | `teko-ai/src/agent.rs` header | measured 2026-11-25 |
| Whole answer before anything shows | build tasks wait for every `write_file` body (calculator: 7 calls, 3.2 s from text) | non-streamed `generateContent` | measured 2026-11-25 plan |
| Busy fallback | a second full request on the next model | `plan_with` loop | code |
| `prepare` (context, file search) | not timed; Windows Search can be slow | `command::prepare`, `control::find` | code |
| Card shows what was heard | only after all of the above | `agent://plan` | code |

Best case today: about 2.2 s from the last word to the first visible step. Busy service: 3.5 to 6.5 s. Build tasks: add the full file write time.

Target: words on the card about 0.3 s behind the voice; final transcript the moment speech ends; first step on the card within 1.2 s of the last word for simple commands, 0 s extra for local ones (volume, mute, open app).

## Plan: two tracks

### Track A: no new protocol (small diffs, ship first)
1. **Stream the plan.** Switch `plan_with` to `streamGenerateContent?alt=sse` (the SSE parser already exists in `wire.rs`). `heard` is always the first call, so emit it as `agent://heard` the moment it arrives, and append each step as its `functionCall` part lands. Build tasks stop looking frozen. `Plan::from_calls` still checks the full list before anything runs: no safety change.
2. **Shorter end wait.** `END_QUIET_MS` 1100 to 800. Saves 300 ms. Keep `MIN_SPEECH_MS`. The shortcut press already ends listening at once. Update the `a_sentence_followed_by_a_pause...` test range. Risk: slow speakers cut off; Track B makes this smarter.
3. **Warm the connection while listening.** `client()` is a shared `OnceLock` pool, so one cheap request at `start()` (models list) puts a live TLS connection in the pool before the plan request. Saves the handshake (typically 100 to 300 ms; to measure).
4. **Context before the call, not after.** Run `control::context(target)` during listening (it is computed after the plan today) and send it with the audio as one text part: program name, window title, UI language. Helps `press`, `type_text` and "close this". Window titles go to Gemini: owner must agree (no screenshot, but a title can hold a file or mail subject). Never logged.
5. **App vocabulary.** Send the Start menu shortcut names (`control::start_menu_shortcuts`, private today: make it `pub`, cache once per session, cap 200 names) so the AI spells "open Kumo", "open Brook", brand names and non-English app names the way `match_score` will find them.
6. **One self-correction.** If `Plan::from_calls` rejects the calls, or `heard` is empty, ask once more with `Input::Text(heard)` + the rejection reason on `gemini-flash-latest` (text plans take 0.5 to 0.7 s). Today the person just sees "I didn't understand that".

### Track B: live transcript (Gemini Live API)
Source: Live API capabilities guide and WebSockets reference, https://ai.google.dev/gemini-api/docs/live-api/capabilities and https://ai.google.dev/api/live (read 2026-11-30).
- Input format is raw 16-bit PCM, 16 kHz, little-endian (`audio/pcm;rate=16000`): exactly what `Recorder` already captures. No resampler.
- `input_audio_transcription` in the setup returns `server_content.input_transcription.text` messages. The guide does not promise word-by-word partials while speaking: **verify in the spike before building UI on it**.
- Server VAD: `realtimeInputConfig.automaticActivityDetection.silenceDurationMs`, default about 800 ms; tunable down.
- Models listed: Gemini 3.1 Flash Live Preview (thinking defaults to `minimal`), Gemini 2.5 Flash Live Preview, Gemini 3.8 Live. Native audio models answer only in `AUDIO` modality; tool calls still come as `toolCall` messages.
- Audio-only sessions last up to 15 min: one session per command is fine.

Design (hybrid, keeps the tested plan path):
1. At the shortcut, open the WebSocket during Pebble's fly-in (setup: model, `input_audio_transcription: {}`, no tools, VAD on). New dep: `tokio-tungstenite` (not in `Cargo.lock` today; tokio 1.54 is). It lives in `teko-ai` beside `agent.rs`.
2. `Recorder` gets a chunk callback next to `on_level` (same capture thread, ~50 ms PCM slices). Each slice goes to the socket as `realtimeInput.audio`. The WAV is still kept.
3. Each `input_transcription` updates `.said` live via a new event `agent://partial {text}` (muted style with a caret); on end of turn it turns into `agent://heard {text}` (full colour).
4. End of turn = server VAD or our `Endpoint`, whichever first (the shortcut still ends it at once).
5. Plan from the final transcript with the existing `Input::Text` path (0.5 to 0.7 s measured), plus Track A context and vocabulary.
6. **Local lane first.** Before any AI call, a small local grammar on the final transcript (planned in `2026-11-25-voice-command.md` lane 1, never built): volume N, louder/quieter, mute/unmute, play/pause/next, open <app in Start menu>, lock, minimise/maximise/snap, timer N minutes. Deterministic: right every time when the transcript is right, about 0 ms. Lives in `teko-core::command` as `Plan::local(text) -> Option<Plan>` with tests in all five UI languages.
7. Fallback: socket fails or no transcript by end of speech -> today's audio plan with the kept WAV. Nothing gets worse than now.

Expected after the last word: VAD 500 to 800 ms (or 0 with the shortcut) + text plan 0.6 s = ~1.2 to 1.4 s, words already on the card. Local commands: ~0.6 s (VAD only).

Not chosen: Windows `SpeechRecognizer` hypotheses (on-device events, but dictation needs the "Online speech recognition" privacy toggle and is weaker on French/Arabic); keep it only as a display fallback if Live partials prove too coarse.

## Accuracy: how to get close to 100 % and prove it
"Near 100 %" means nothing without a test set. Today there is none for audio.
1. **Eval set.** `tests/voice/cases.json`: 60 requests (simple, two-part, build, guide, refuse, files) x the five UI languages, each with expected call names and key args. Audio: the owner's recordings where possible, the rest from Teko's own Gemini voices (`teko-ai` voices) at two speeds plus room noise mixed in.
2. **Runner.** Extend `app/examples/plan.rs` with `--wav <file>` and `--cases <json>`: prints per case pass/fail, latency, and the totals. No key in logs.
3. **Score.** Pass = same call names in order + key args equal (volume number, open target after `match_score`, files action). Report: exact-plan rate, wrong-action rate (must be 0 for `Ask` risk steps), p50/p95 latency per lane.
4. **Compare on the set, then pick:** (a) audio only (today), (b) Live transcript -> text plan, (c) Live transcript + the WAV in one request (the model fixes transcript slips; ~+0.3 s). Choose by score, not by guess. The forum reports Live transcription sometimes switching language: run the French and Arabic cases first.
5. **Bar to ship:** at least 97 % exact plans overall, 100 % on local-lane commands, 0 wrong risky actions, p50 under 1.5 s after speech ends.

Cheap accuracy wins that need no eval to justify: context part (A4), vocabulary (A5), self-correction (A6), local lane (B6). The approval step for risky actions stays as is.

## UI changes (agent.html/css/js)
- `.said` gets two states: `.live` (interim, muted colour, blinking caret, words fade in) and final (current style). New listeners: `agent://partial`, `agent://heard`. `reset()` clears both.
- Steps fade in as they stream (the `.step.in` stagger already exists).
- No new UI strings (the transcript is the person's own words), so no i18n changes. Reduced motion: no caret blink, no word fade.
- Log audit: never log partial or final text.

## Order of work
1. Eval set + runner (measure today's numbers first).
2. Track A 1 to 6, one commit each, measured against the set.
3. Spike: Live socket, print transcription message timing for 10 recordings. Go/no-go on word-level partials.
4. Track B, then the local lane, UI events, UI test in `tests/ui/test_agent.py` (fake `agent://partial` events), live-checklist rows.

## Open questions for the owner
- OK to send the window title and the Start menu app names to Gemini with each command?
- OK to add `tokio-tungstenite` and a Live preview model (preview models can change or be withdrawn)?
- Live checks need an unmuted microphone (AGENTS.md: the owner's mic is muted in Windows).
