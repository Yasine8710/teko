# Faster provider voice, and a livelier Pebble

Status: waiting for owner approval. Pebble preview: see the artifact linked in the chat.

## A. Remove the wait before the provider voice speaks
Where the time goes (Ctrl+Alt+R on a selection): capture, then the provider makes the first clip, then play. Gemini's speech takes about 3 s plus 12 ms per character, so the first piece (up to 110 characters) takes 4 to 5 s. Everything else is small. These numbers come from Orbit's notes, not from a measurement of Teko yet.

Options, biggest win first:
1. **Stream the audio.** Both providers can send audio while it is still being made (Gemini `stream: true`, 24 kHz chunks; OpenAI `pcm` chunked). Teko plays the first chunk as soon as it arrives instead of waiting for the whole clip. Needs a small live audio player (WASAPI/waveOut) because the media player cannot play a half-arrived file. Expected first sound: about 1 s (to be measured).
2. **Lighter voice model first.** Google lists `gemini-3.8-flash-lite-tts`; try it before the full model.
3. **Smaller first piece** (about 50 characters) and fetch pieces two and three in parallel instead of one after the other.
4. **Cover the quiet.** Pebble shows "thinking" and a soft sound at once, so the wait is never silent.
5. **For read answers aloud:** start fetching the voice as soon as the answer's first sentence has streamed, not after the whole answer.
6. Not recommended: speak the first sentence with a Windows voice, then switch. The voice change is jarring. I can add it as a switch if you want it.

Step 0 is a measurement: a small tool that times first-sound for today's method and each option, using your saved Gemini key for about 8 short calls (a few cents at most, tiny text). Without it I would be guessing which option pays.

## A. Result (measured 2026-11-24 with the owner's Gemini key; texts were neutral sample sentences)
| Method | First sound |
|---|---|
| Before: whole clip, full model, 110 characters | 4.3 to 4.8 s |
| Whole clip, lighter model | 3.7 to 4.0 s |
| **Streaming, lighter model (built)** | **2.1 to 2.3 s** (7 s of sound ready in 4.3 s, so no gaps) |
Gemini starts about 2 s after a request whatever the length: that is the floor. The full model rate-limited (HTTP 429) after a few calls in a minute, so Teko uses the lighter model first, the full one as backup, few big pieces (about 300, then 600 characters), and the Windows voice for whatever was not heard if both are limited.
Built: streaming client (Gemini and OpenAI), live wave-out player, pitch-keeping speed control (WSOLA), Pebble thinking plus a soft sound while waiting.

## B. A livelier Pebble in its corner
Preview shows three levels (Calm = today, Lively, Playful). Lively: float and sway, blink every 2 to 5 s (sometimes double), eyes that wander, small head tilts, notices the pointer, a curious tilt or peek every 10 s. Playful adds hops, wiggles, yawns, dozing off.

Spec rule 5 says "no looping idle animations" (Atoll's Pip cost about 4% CPU). Keep its purpose, not its wording: a measured CPU budget.
- Float, sway, tilt, lean move the finished picture (a window move), no redraw.
- Faces are pre-drawn once and swapped (blink, 9 eye positions, happy, shut).
- Motion runs in short bursts with rests between; whole thing pauses when a full-screen app, game, video call share, lock screen or being away hides Pebble.
- Budget: idle motion under 0.5% CPU on your PC, measured with the real app (Calm stays at 0).
- Setting: Settings > Pebble > Liveliness (Calm, Lively, Playful). Windows "animations off" forces Calm.
- spec.md rule 5 becomes: "Idle motion must stay under 0.5% CPU (measured), and pause whenever Pebble cannot be seen."

## Steps (each ends green: scripts/check.ps1)
1. Measure first-sound times (needs your OK for the Gemini calls). Pick the options that pay.
2. Voice: implement the chosen options, mock-server tests (chunks arrive in pieces, cancel, fallback to Windows), then a real timing again.
3. Pebble: liveliness setting; scheduler (pure, in teko-core, tested: blink spacing, no two gestures at once, pauses); pre-drawn face cache; window moves; pause conditions. Tests.
4. Measure CPU with the real Pebble for each level; adjust until under budget. Report the numbers.
5. Build 0.6.0, install only on your word.

## Things you should know
- I cannot see or hear it: Pebble's motion and voice delay are judged by you; I judge numbers (redraws per second, CPU, first-sound time).
- If the measurement shows streaming does not help enough, the honest answer may be "about 2 s is the floor". I will say so.
