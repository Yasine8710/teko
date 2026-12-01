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
