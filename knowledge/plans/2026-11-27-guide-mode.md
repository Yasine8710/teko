# Guide: Show me, or Do it for me

Status: built 2026-11-27 (owner approved the animated preview). Not yet live-checked with real mouse clicks.

## What the owner asked
After the person says what they want, Teko offers a choice, with a good animation: watch (Teko does every step) or interact (the person clicks each step, as before). The choice can be set once in Settings, or asked each time.

## How it works
- Setting `guide_mode`: `ask` (default), `click` or `teko`. Settings > Voice > "How Guide runs": Ask each time / I click / Teko clicks.
- `ask`: the overlay dims the screen, Pebble flies above the middle, two cards deal out from it: Show me (1) and Do it for me (2). Click a card or press 1 or 2; Esc cancels; 90 s without a choice stops. "Always do this" saves the pick as the setting. The overlay takes clicks only while the choice is up, then goes back to click-through.
- `teko`: each step is drawn as before (curve, ring, tip) with a "Teko clicks" badge whose bar fills during a short read pause (1.4 s + 35 ms per character, at most 4 s). Then the ring taps and Teko presses the control through UI Automation (`uia::press_at`: the element at the control's centre or one of its 3 parents, only when its name starts with the control's name; Invoke, Toggle, Select or Expand). The mouse never moves. A click by the person during the pause counts too.
- Handed back with a "Your turn" badge (the person clicks): text boxes (Teko never types), risky names (`command::risky_name`: Send, Delete, Pay, Install, Reset...), any window whose title looks like a bank, payment or sign-in page (`command::protected_title`), and any control Teko could not press.
- Steps without a control behave as before (read, then next).

## Not done
- Choosing the mode by voice ("do it for me" in the request).
- Switching mode in the middle of a guide.
