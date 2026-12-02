# Ask: do it for me, show me where (2026-12-01)

Owner request: in the Teko menu, Ask takes jobs. "Do this for me": Teko takes control and does it. "Show me where X is": Teko points at it with a good animation. Owner picked option 3 "Kumo flies" from a 5-option motion preview (artifact https://claude.ai/artifact/VtZJA5jtYwPHAzb5A3GWBv).

## Routing
- `bubble::run_action`: an Ask with nothing selected (mode `ask`, source `selection`, first question, a known window) whose text `teko_core::command::is_job` says is a job closes the bubble and calls `agent::from_text(text, hwnd)`. Everything else is answered in the bubble as before; with a selection Ask is always about the text.
- `is_job`: phrases ("for me", "show me", "where is", "how do I" and FR/ES/DE/AR) anywhere, or a command verb first ("open", "export", "turn"...; "please" + verb). A question ending in "?" without such a phrase is a question. Ambiguous writing verbs (make, create) are left out so "make a list of names" is still answered. Shortcut, noted in code.
- `agent::from_text`: same Run, card, plan and steps as the voice command, from the typed words (`plan_and_run(.., typed)` skips audio and plans with `Input::Text`, any provider).

## Guide from the planner
- `guide` function gets `by`: `show` (point, the person clicks) or `teko` (Teko presses the safe controls). `Step::Guide { goal, teko }`; `teko` skips the choice screen with `Mode::Teko` (`guide::begin(.., Some(mode))`). SYSTEM: by=teko when a job inside a program needs several clicks and no simpler function does it.

## Kumo flies (overlay)
- No drawn line or comet any more: Kumo (its own window, `pebble::fly` arc + squash) lands beside the control; the control's ring lights up 420 ms later (`lit` grow-in, then pulse); then Kumo looks at the control (`pebble::look`, main thread).
- Do it for me: `guide://show` carries `frame` (the window's UIA root rectangle); the overlay draws a breathing frame with "Teko is doing it · Esc to stop"; `guide://tap` adds a ripple from the control's middle. Frame goes at the end card.

## Takeover (2026-12-02): Teko drives the real pointer
Owner request: Ask "do X" (for example "do the lab 1") takes the real pointer and does the task, with lines and sounds, no waiting, professional. Owner picked 3 looks from a 5-option motion preview (https://claude.ai/artifact/1YnWreee9eNGfLeanCkGqM): Comet (default), Route map, Halo; setting `guide_style`, Settings > Voice.
- Do it for me no longer presses through UIA. `guide::drive` glides the pointer (`teko_core::glide`: eased arc, 240-620 ms, same curve drawn by `ui/lib/drive.js` from one `guide://move`), clicks (`teko_win::pointer`), types (click, Ctrl+End or Ctrl+A when `clear`, chunks with key ticks), scrolls (wheel).
- One look per screen: `SYSTEM_DO` + `parse_do` give up to 8 steps with `do` click/type/scroll; Teko looks again only after a step that changes the screen (`guide::looks_again`). A picture of that one window (PNG, 1280 px edge) goes with each look so the AI can read the page. The window is read ahead while the planner runs (`guide::prefetch` from `agent::from_text`).
- Safety (`guide::allowed`): send/submit/pay/delete names get a "press it?" card (overlay takes clicks only then; Enter yes, Esc no); bank and sign-in windows stay the person's; typing only into Edit/ComboBox; elevated windows refused. Moving the mouse (more than 3 px from where Teko put it) or Esc lets go.
- Removed: 0.9 s pause before each press, 1.2 s settle when the mode is already known, 0.5 s between rounds, the countdown bar.
- Sounds (make_sfx.py): take_on, whoosh (Comet move), glass (Comet click), pencil (Route move, clicks climb step_1..6), crisp (Halo click), key (typing), your_turn (card), all_done.
- Not chosen: Gemini/Claude native computer-use tools (provider-specific, pixel-guessed clicks); Teko's own protocol works with every provider and clicks exact UIA rectangles.
