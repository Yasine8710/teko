# Teko live checklist

Run by the owner on their PC. Tick only after seeing it work. v1.0.0 ships only when every row is ticked.

## M0
- [x] Install Teko_0.1.0_x64-setup.exe: no errors (a SmartScreen "More info > Run anyway" warning is expected).
- [x] Pebble appears bottom-right, above the taskbar, crisp (not blurry) at 125% scale.
- [x] Tray icon visible and recognisable at tray size.
- [x] Tray > Pebble position: each of the 4 corners moves Pebble correctly.
- [x] Tray > Show Pebble off hides it; on shows it again.
- [x] Clicking Pebble does not take focus from the app you are typing in.
- [x] Pebble stays above a fullscreen video (YouTube fullscreen in Edge) and above a maximised window.
- [x] Quit, start again: corner and visibility are remembered.
- [x] Launching Teko a second time does not create a second Pebble or tray icon.
- [x] Task Manager after 1 min idle: Teko under 60 MB and about 0% CPU.
- [x] Change display scale or resolution (or toggle taskbar auto-hide): Pebble re-docks to the right spot and size by itself.

## Settings, providers, onboarding (#15 #12 #10)
- [ ] First start of a new build (settings file without "onboarded"): the welcome window opens once. After Finish it never returns, even after changing something in Settings.
- [ ] Onboarding: language buttons relabel at once (Arabic flips to right-to-left); "Get a free key" opens Google AI Studio; a wrong key shows the reason and stays; a right key moves on.
- [ ] Onboarding: "Test microphone" passes on this PC; with the mic blocked in Windows it shows "Open Windows settings" and the link opens the microphone page. No console window flashes.
- [ ] Onboarding practice: Fix shows a word diff, Rewrite and Ask answer; nothing is typed or pasted into any other window.
- [ ] Tray > Settings opens the window; a second click focuses it instead of opening another.
- [ ] Settings > General: click the shortcut box, press Ctrl+Alt+K: the new shortcut works and the old one stops. Try one another app owns: a plain message, the old one keeps working.
- [ ] Tray and Settings agree: hide Pebble in the tray while Settings is open, then change the corner in Settings: Pebble stays hidden, the tray check marks match.
- [ ] Settings > AI: a wrong key is refused with a reason and is not saved; a right key saves; "Test key" says it works; the model list shows real models; Ollama hides the key field.
- [ ] Settings > Check my PC: all 7 rows finish. Capture is a screen-read test only (it does not send Ctrl+C). The speaker row only counts installed Windows voices. "Internet" tests github.com until the releases repo exists (#23).
- [ ] Settings > Privacy > Delete key removes the key (Credential Manager) and the AI tab says "No key yet".

## Chat (#14)
- [ ] Tray > Open chat opens the window; a second click focuses it. Send a message: the answer streams word by word, then the chat shows in the left list with a title from your first line.
- [ ] Stop halts a long answer and keeps what arrived. A second message in the same chat remembers the first.
- [ ] Quit Teko and start it again: the chats are still there. Search finds a word from an old message and highlights it.
- [ ] Rename, delete one chat, and "Delete all history" (two clicks) work. Settings > Privacy > Delete history does the same.
- [ ] Paste an image (Ctrl+V), drop a .txt file and a PNG on the window: chips appear and the answer uses them. A .exe is refused with a plain message.
- [ ] Screenshot button: the chat hides for a moment, the picture is attached, nothing is sent until you press Send.
- [ ] Model picker: the list shows real models; picking one for a chat sticks after a restart. Switching provider in Settings does not send an old model to the new provider.
- [ ] Select text in any app, ask or Fix, then "Continue in chat": the chat opens on a new thread with your request and Teko's answer.
- [ ] With no key saved, sending shows "Teko needs your AI key" with an Add key button that opens Settings.

## Hold-to-talk (#17)
- [ ] Settings > Voice lists your microphones; pick one and it is remembered after a restart. A microphone you unplugged falls back to the Windows default.
- [ ] With Gemini and a key: hold the shortcut, say a question, let go. Pebble listens, the bubble says "Listening to what you said…", then answers the question it heard.
- [ ] A very short hold says "That was too short". Holding in silence says "Teko did not hear anything".
- [ ] With another provider selected, holding says "Voice needs Gemini". With the microphone blocked in Windows or unplugged, the bubble says so in plain words.
- [ ] Esc while it is transcribing closes the bubble and nothing answers later.

## Crash reports (#22)
- [ ] Settings > Privacy > "Offer to send crash reports" is off on a new install. Turn it on and restart.
- [ ] After a crash (ask the developer for a build with a test crash), the next start shows "Teko closed unexpectedly" with the report. It has no chat text, key or your user name (the home folder reads %USERPROFILE%).
- [ ] "Send report" opens a GitHub issue page with the text filled in and sends nothing by itself. (Needs the public teko-releases repo from #23.) "No thanks" deletes the report.
- [ ] With the setting off, a crash leaves no file in %APPDATA%\Teko\crashes.

## Actions (#30)
- [ ] Select a single word: the first chips are Synonyms, Examples, Translate, Explain. Select a sentence: Fix, Rewrite, Translate, Explain. Select a paragraph: Summarize first. Select code or a link: Explain first.
- [ ] "More" opens the other four actions. Their letter keys work only while More is open (typing a question that starts with S, I, X or Y never fires an action). These chips and letters belong to the card you reach through Ask in the menu.
- [ ] Summarize, Examples and Synonyms show an answer with Copy but never offer Replace. Simplify shows a word diff and Ctrl+Alt+V replaces (Tab does too).

## Choice menu and Orbit's keys
Compare with Orbit side by side where you can: the keys must feel the same.
- [ ] Default shortcut is Ctrl+Alt+Space; an install that still had Ctrl+Shift+Space moved to it once. Settings > shortcuts shows it. Ctrl+Alt+C, V, D and S are refused as shortcuts ("used in the answer box").
- [ ] Select a sentence, press Ctrl+Alt+Space: Pebble flies in, the menu blooms around it, Fix is highlighted. Enter runs Fix. Do it again: 3 runs Translate, the arrows move (and wrap), Esc closes. Digits 0 and letters do nothing in the menu.
- [ ] Leave the menu untouched for 10 seconds: it closes by itself and Pebble goes home.
- [ ] Menu style in Settings > Pebble: Ring, Arc, Dial. Each opens at the selection, never off the screen. Try near each screen edge and the corner where Pebble rests. Arc opens to the left when there is no room on the right.
- [ ] Ring: the pointer sitting near Pebble does not change the highlight until you move it; moving toward a choice highlights it; click picks.
- [ ] Dial: scroll wheel and arrows turn it, the highlighted choice sits above Pebble with its name, digits pick directly.
- [ ] The 9th choice onwards (your own actions, then Ask) have no number: reach them with the arrows. Ask opens the card with the box focused and nothing run.
- [ ] After a pick the card grows out beside Pebble. With Windows animations off the menu fades instead.
- [ ] Answer box: Ctrl+Alt+V replaces, Ctrl+Alt+C copies, Ctrl+Alt+D dismisses, Esc closes. With no API key the notice offers Add key and Ctrl+Alt+S opens Settings.
- [ ] Typed question: Ctrl+Enter sends (Enter does too).
- [ ] On an AZERTY keyboard (or with AltGr), the Ctrl+Alt chords and the digit keys still work. Menu clicks outside the choices do not reach the app underneath (the window is only as big as the menu).

## Provider voice and sound effects
- [ ] Settings > Voice: "Voice used for reading aloud" starts on "My AI provider (Gemini)" and says the text is sent to Gemini. Pick a voice, press Preview: you hear a Gemini voice (first sound within a few seconds). Switch to "Windows voices": Preview is a Windows voice and the help says nothing leaves the PC.
- [ ] Select a few sentences, Ctrl+Alt+R: it reads in the provider voice, Esc stops it at once. Read a long paragraph: no gap between the pieces.
- [ ] Turn the internet off (or use a wrong key) and read aloud: it reads with the Windows voice and, with the bubble open, says why.
- [ ] Provider set to Claude or Ollama: Voice says it has no voices yet and Windows is used. With OpenAI: the OpenAI voice works (OpenAI ends this service on 2027-01-06).
- [ ] Settings > Pebble > Sound effects: on by default. "Play a sound" plays at the slider's volume. Off: nothing plays anywhere. Listen for each: Pebble flying in, menu opening, moving, picking, answer arriving, Replace, Copy, an error, closing, hold-to-talk start and stop, read-aloud start and stop, screen area captured, chat send and reply. Say which sound you dislike or cannot hear.
- [ ] The sounds never click, never play twice for one action, and stay quiet when the switch is off.

## Pebble's life (personalities, moves, effects)
- [x] Settings > Pebble: Pebble's personality is Playful by default. In the corner Pebble floats gently, blinks every few seconds (sometimes twice), looks around and tilts its head, and does a small move every ten seconds or so.
- [x] Move the pointer near Pebble: its eyes follow and it tilts toward you. Click it: it reacts (giggle, hop, wink or wiggle). Click it five times fast: it gets dizzy. Leave the pointer away for 15 seconds then come back: it waves.
- [x] Settings > Pebble > Show me: press each move, face, hobby and "When Teko does something" button. All 37 play; hearts, notes, sparkles, a bubble, a butterfly, sweat, zz and the rest appear above Pebble and disappear. Nothing is left on screen afterwards, and clicks pass through the effects to the app underneath.
- [x] Switch personality: Calm (blinks only, as before), Lively, Curious (follows the pointer anywhere), Sleepy, Showtime. Open "Switch each behaviour on or off" and untick one: the personality becomes "Your own" and that behaviour stops.
- [x] Teko reactions: an answer arrives (hearts and a hop), an error (sad shiver), thinking (eyes circle), hold-to-talk (big eyes, leans), reading aloud (notes, sways), Copy (nod), screen area (wink).
- [x] Time of day (uses the PC clock): late evening and night give heavy eyelids and more yawns; the first morning start gives a stretch.
- [x] Pebble pauses: start a full-screen video or game, lock the PC (Win+L), turn on battery saver, or leave the PC alone for 10 minutes: Pebble stops moving and costs nothing. It resumes by itself.
- [x] Windows Settings > Accessibility > Visual effects > Animation effects off: Pebble behaves as Calm.
- [x] CPU: open Task Manager > Details, find teko.exe, leave the PC alone for a minute in each personality: Calm stays 0, Playful about 0.4% or less (one core = 100%). Tell me the numbers you see. Pebble should also not make fans spin up.

## Rewrite tone and Translate target (#32)
- [ ] Settings > General > Rewrite tone: Formal, Casual and Shorter visibly change a Rewrite result (Natural is the old behaviour).
- [ ] Settings > General > Translate to: search "deu" finds German, "francais" finds French, an Arabic or Tunisian Arabic target writes right to left in the bubble. "Same as my language" goes back to the UI language.
- [ ] In the bubble, the caret next to Translate opens the language list; Enter translates once into that language and does not change the saved setting. Esc closes only the list.

## Follow-up, Copy, long answers, auto-close (#33)
- [ ] After any answer, type a question and press Enter: the answer replaces the old one and knows the earlier exchange (ask "and shorter?" after a Rewrite). Esc first empties what you typed, the next Esc closes.
- [ ] Ctrl+Alt+C copies the answer. A long answer shows its first lines with "Show full answer" and "Show less".
- [ ] Settings > General > Close the bubble by itself: set 5 seconds, ask something, leave it alone: it closes. Typing or moving the pointer over it keeps it open.
- [ ] "Continue in chat" after a follow-up opens a chat with the whole exchange, not just the last answer.

## Hardening (#39)
- [ ] FIRST: every window still works under the new content security policy: the bubble answers, Settings opens and saves, the chat streams, onboarding runs. (The policy was tested on the pages in a browser, not yet inside the real app: if a window is blank or its buttons do nothing, this is the suspect; the policy is in src/app/tauri.conf.json.)
- [ ] A link or script cannot take a window away from Teko's own pages. Windows never show a permission prompt (microphone, camera, location).
- [ ] After a long session, %APPDATA%\Teko\teko.log contains no text you selected, asked or said, no key, and no screenshot data.
- [ ] A developer key in GEMINI_API_KEY (or ANTHROPIC_API_KEY, OPENAI_API_KEY) works when nothing is saved in Windows, and is never written to settings.json.

## Start with Windows and second launch (#38)
- [ ] Settings > General > Start with Windows: turn it on, sign out and in: Teko is in the tray and the shortcut works. Turn it off in Task Manager > Startup: the box in Settings shows off next time.
- [ ] Starting Teko a second time opens Settings in the running one (or focuses the welcome window) and never creates a second tray icon.

## Shortcuts and read aloud (#34 #18)

- [ ] All four shortcuts work from another app; main tap and hold still behave as before.
- [ ] Chat opens with Alt+Q and a saved lone F-key.
- [ ] Reserved, duplicate and bare letter/digit shortcuts show plain errors.
- [ ] Another app owning a replacement leaves every previous shortcut working.
- [ ] Rebinding several shortcuts rolls back if a later registration fails.
- [ ] Read selection, then press its shortcut again or Esc in the source app: speech stops.
- [ ] Esc during capture, translation or synthesis prevents late speech.
- [ ] Translate-and-read uses the UI language; missing voices fall back automatically.
- [ ] Voice, speed (0.5-2) and read-answers preference survive restart; Preview uses them.
- [ ] Pebble uses its happy mood while speaking and returns when speech ends or stops.
- [ ] Finished short answers are read entirely; long answers stop near 800 characters.
- [ ] First Esc in the bubble stops speech; second Esc closes it. Holding Esc never closes it.
- [ ] A cancelled or superseded answer never starts speaking later.
- [ ] Missing voices and playback failures show plain notices.

## Screen tools (#19)
- [ ] Tap the shortcut with nothing selected: the Ask bubble shows "Alt+S Screen". Click it or press Alt+S: every monitor dims and a crosshair appears. Drag over some text: the bubble returns with that text quoted and the usual actions (Explain, Translate...).
- [ ] On two monitors with different scaling (for example 100% and 150%): drag on each one; the picked area matches what you dragged, also on a monitor left of or above the main one.
- [ ] Esc or a right click cancels the picker on every monitor. A tiny click lets you drag again.
- [ ] The picked text has no Replace button. "Ask about the picture" shows a small thumbnail first and sends the picture only when you press it; ask it about something that is not text (a chart, a photo).
- [ ] An area with no text says so and still offers the picture. Windows OCR missing a language says how to add it.
- [ ] Nothing about the picture is written to teko.log or the chat history.

## Voice command (Ctrl+Alt+G)
- [x] Press, say "set volume to 30": listen chime, ring follows voice, card shows heard line, step ticks, done chime, volume 30. Undo restores it.
- [x] Say nothing 7 s: "I didn't hear anything".
- [x] "Delete setup files in Downloads": ONE card names the exact files; Enter moves them to Recycle Bin; Esc changes nothing.
- [x] "Open Spotify and mute": both run from one plan; unmute via Undo.
- [x] Esc mid-run stops the rest; what was done stays (Undo offered).
- [x] On a bank / password window: refused with a reason, nothing runs.
- [x] "Click Save" in Notepad: presses it via UI Automation, no screenshot; missing name lists what it sees.
- [x] Timer: "timer 10 seconds" chimes + notification after 10 s.
- [x] Non-Gemini provider: plain notice. Command switch off in Settings: notice.
- [x] Measure press-to-done for 3 simple commands (target: 1-3 s after you stop talking).
- [ ] "Create a folder called calculator, open it in VS Code, make a calculator in HTML, CSS and JS, and open it in a local website": every step ticks (folder on the Desktop, 3 files, VS Code opens the folder, browser opens http://127.0.0.1:port/index.html) and the calculator works.
- [ ] Same command again: the folder is reused and it stops at the first file with "already exists ... I don't overwrite your files."
- [ ] "Open Notepad and type hello": hello lands in the new Notepad, not in the window that was in front.
- [ ] Esc while Pebble is still listening, 10 times in a row: the card says Stopped and Teko never freezes.
- [ ] Live words: say "open Spotify and then turn the volume down to thirty percent" slowly. Muted words with a caret appear on the card while you speak (about a second behind), the caret goes when you stop, the plan's words replace them if they differ.
- [ ] End of speech: a normal pause between words does not end it; it ends about 0.8 s after you stop.
- [ ] Say an app name that is hard to hear (e.g. "open Brook" or a non-English app name): the right app opens (the Start menu names go with the audio).
- [ ] French: "ouvre le bloc-notes et écris bonjour": live words in French, both steps run.

## Finder (Ctrl+Alt+F, or Finder in the ring)
- [ ] Press Ctrl+Alt+F: Pebble-pill grows at the top of the screen, input is focused, sound plays.
- [ ] Type a word from a file name: results appear within a blink, "N ms" shown.
- [ ] Type a sentence ("invoice from the phone company in March"): after a short pause the AI turns it into filters; results and "ms to understand" appear.
- [ ] Enter opens the file, Ctrl+Enter shows it in its folder, Ctrl+C copies its path, Esc and clicking elsewhere close it.
- [ ] Right after a fresh start the list says it is still looking, then fills in (about 1 s).
- [ ] Ring menu (Ctrl+Alt+Space) shows Finder before Ask, with or without a selection; choosing it opens Finder.
- [ ] A file in OneDrive and one in Desktop are both found; a file in AppData is not.

## Mascots (Settings > Pebble > Mascot)
- [ ] Pick Sprout, Nova, Mochi in turn: Pebble's window changes at once, no restart, position and size stay.
- [ ] Each one on a bright and a dark wallpaper: no see-through body (Mochi is solid dark with a chalk outline).
- [ ] Call it with the hotkey: it flies to the cursor, squashes on landing, eyes look at the cursor (Nova looks one pixel step at a time).
- [ ] Ask, wait for an answer, break a request (Oops), idle until it sleeps: every mood has its own face and extra.
- [ ] Settings > Pebble > Show me: every move plays for all four (hearts, stars, dizzy, wink).
- [ ] Restart Teko: the pick is kept. Quit and edit settings.json to "pebble_mascot":"zzz": Pebble shows, no crash.

## Brook downloads (#53, Ctrl+Alt+J, Settings > Brook)
- [x] Real 34 MB file in the installed app (2026-11-25): 8 parts, pause, resume, SHA-256 equal, badge shows Done.
- [ ] Press Ctrl+Alt+J: the card opens with the link field focused. Paste a link, Enter: the download starts. Press the shortcut again: the card closes and, with nothing downloading, the badge hides.
- [ ] Select a link in any app and open the ring: "Download" is there; picking it starts the download and closes the bubble.
- [ ] Settings > Brook > offer copied links ON, copy a link to a .zip: the badge nudges and asks "Download this file?"; Download starts it, No thanks removes it.
- [ ] Badge sits in the bottom corner away from Pebble (move Pebble to the other side, start a download: it follows).
- [ ] Pause, then quit Teko mid-download, start it again, paste the same link: it resumes and the final file opens.
- [ ] Download folder and speed limit in Settings > Brook are used by the next download.
- [x] (CDP 2026-11-28, thinkbroadband 1 GB, 16 parts) Prism engine (2026-11-27): a big file (500 MB or more) shows several parts in the card and finishes; the file opens.
- [x] (CDP 2026-11-28) Prism engine: pause, wait, resume: it continues where it stopped (the percent does not drop to 0).
- [x] (CDP 2026-11-28, resumed at 8.1 % after a restart) Prism engine: pause (or quit mid-download), quit Teko, start it again, paste the same link: it continues from the saved point; `<name>.brook` is gone after Done.
- [x] (CDP 2026-11-28, Node 22.11.0 msi) Prism engine: hash check: the finished file's SHA-256 (`Get-FileHash`) equals the hash the site publishes.
- [x] (CDP 2026-11-28, GitHub archive zip) Prism engine: a server without range support (no `Accept-Ranges`): one part, the card says "This server sends one stream only", the file finishes.
- [x] (CDP 2026-11-28) Prism engine: Settings > About lists "Brook downloads powered by Prism (MIT)".

## Read answers while they stream (#50)
- [ ] Settings > Voice > Read answers aloud ON. Select a long text, press Rewrite or Explain: the voice starts after the first sentences, while the answer is still appearing, and continues without a long gap or a repeat.
- [ ] Press Esc while it speaks: the voice stops and the rest is not spoken afterwards.
- [ ] A short answer (one sentence): it is spoken once, from the start, not twice.

## Voice polish (#35)
- [ ] Hold the shortcut and speak: rings of sound waves pulse beside Pebble while there is sound, and stop in silence.
- [ ] Select text in Notepad or Word, hold the shortcut and say "fix this text": the bubble opens with the selection quoted and runs Fix. Try "make this shorter" (runs an Ask about it) and, in French, "traduis ce texte".
- [ ] Say "what is the capital of France" with text selected: a plain question, the selection is not used.
- [ ] In an app where Teko cannot read the selection (some Electron apps): the sentence is answered as a plain question, nothing breaks.
- [ ] Release the shortcut, then press Esc while "Listening to what you said…" shows: the wait ends and the bubble stays; a second Esc closes it.

## Pebble reacts (#40)
- [ ] Ask something: Pebble thinks, then looks happy when the answer lands and settles to idle a few seconds after the bubble closes. Break a request (no internet): Oops, then settles.
- [ ] Hold the shortcut: Pebble listens, waves pulse with your voice; release: it thinks.
- [ ] Leave Teko and Pebble alone for 10 minutes with the bubble closed: Pebble falls asleep (sleeping face). Press the shortcut: it wakes at once and the bubble opens.
- [ ] Read aloud: Pebble reacts when the voice starts, back to idle when it ends.
- [ ] Settings > Pebble > Show Pebble off: no sleeping or reactions appear anywhere.

## Dictation (#41)
- [ ] Click into Notepad, hold Ctrl+Alt+M, say "um so this is a test", let go: "So this is a test." is typed at the cursor. The clipboard you had before is back after.
- [ ] Same in Word, Chrome (a text box), VS Code and a chat app. In a French and an Arabic sentence too.
- [ ] Click a password field (a login page), hold the shortcut: a notice says Teko does not type there and nothing is recorded or typed.
- [ ] Hold the shortcut over an app running as administrator: a notice says Teko cannot type there.
- [ ] Settings > General > Dictation off: the shortcut shows "Dictation is off". Change the shortcut: the new keys work, the old ones do not.
- [ ] A very short tap (under half a second): nothing is typed, no error.

## Screen-aware ask by voice (#42)
- [ ] Hold the shortcut and say "what is on my screen" (also "explain this error", or in French "qu'est-ce qu'il y a sur mon écran"): the area picker opens. Drag over an error dialog: the bubble shows the thumbnail and its text, and nothing is sent until you press "Ask about the picture" or pick an action.
- [ ] Say "how do I turn off my screen": a normal answer, no picker.

## Memory (#43)
- [ ] Settings > Memory: add "I sign emails Best, Yassine". Select a sentence anywhere, press Rewrite or ask "write an email to Sara": the answer is signed that way and a "Used 1 memory" line under it opens to show which line.
- [ ] Ask something unrelated ("what is the capital of France"): no "Used" line appears.
- [ ] Pause a memory (switch off) and ask again: it is not used. Edit it, delete it: the list updates.
- [ ] Chat window: a related message shows a "Used 1 memory: ..." note above the answer.
- [ ] Forget all (click twice): the list is empty. Settings > Memory > Use memory off: no memory is ever added to a prompt.
- [ ] Quality: does the word match find the right lines? A line must share a word of 4+ letters with the request ("emails" finds "email"); tell me which real requests it missed.

## Actions tab (#31)
- [ ] Settings > Actions: hide Summarize, select text: the bubble has no Summarize chip. Switch it back on: it returns.
- [ ] Edit Rewrite (new name and prompt): the chip shows the new name and the answer follows the new prompt. "Reset to default" restores both.
- [ ] Add a custom action "Reply" with prompt "Write a polite reply in {language}.": it appears in the bubble (key 1) and runs. Delete it: the others renumber.
- [ ] Give one action another provider or model: it uses that one, the others keep the AI tab's choice.

## History and About tabs (#36)
- [ ] Settings > History: your chats are listed newest first. Search finds a word inside a chat. Open shows it in the chat window. Delete removes one. "Delete history" (two clicks) empties the list.
- [ ] Settings > About: the version matches the installer. "Start practice" opens the welcome window; it works only on its sample text. Tray > Replay tutorial does the same.

## Themes (#37)
- [ ] Settings > General > Theme: Dark makes Settings, the bubble, chat, Brook badge, Finder, Onboarding and the area picker dark at once, without restarting. Light makes them light again.
- [ ] Follow Windows: switch Windows between light and dark mode (Settings > Personalization > Colors): open Teko windows change by themselves.
- [ ] Read every window in Dark: nothing white-on-white or black-on-black, text is easy to read, the pearl Pebble looks fine on the dark card.
- [ ] Native frame: the title bar of Settings and chat follows the theme (known limit: a window opened after you change the theme may keep the Windows title bar colour).

## Screen tools fix and chat toggle (2026-11-26)
- [ ] Tap the shortcut with nothing selected, click Screen (or Alt+S): the screen dims at once and you can drag. (It used to hang: the picker windows were built on the main thread.) Do the same from the ring: Screenshot and Screen text.
- [ ] Alt+Q opens the chat; Alt+Q again (chat in front) hides it. If the chat is open behind another window, Alt+Q raises it.

## Guide: show me how (0.12.0)
- [ ] Unmute the mic. Open Windows Settings. Press Ctrl+Alt+G and say "show me how to change the wallpaper". A curve is drawn from your cursor to a control, a ring pulses on it, a tip card says what to click, and Pebble sits beside it.
- [ ] Click the ringed control yourself: the next step appears (Teko looks at the new screen each time). Teko never clicks or types for you.
- [ ] Esc stops the guide at any step. Do nothing for 90 s: it says it stopped waiting.
- [ ] Ask for a tutorial: "teach me how to use Excel pivot tables". It points at controls in the window in front; if the program is not open, it should say what to open first.
- [ ] Settings > Voice > Show me how: off, then ask "how do I ...": Teko says Guide is off. On with "Read Guide steps aloud": each step is also spoken.
- [ ] Two monitors: the overlay appears on the screen where the control is, lined up with it. At 125%/150% scale the ring still sits on the control.
- [ ] Password fields are never pointed at and never sent. The log (%APPDATA%\Teko\teko.log) has no goal text or control names.
- [ ] Reduced motion (Windows: animation effects off): the line appears at once, the ring does not pulse.
- [ ] Known live check done in dev (2026-11-26, no voice): from Settings, goal "switch Teko to the dark theme" ringed the Dark button.

## Guide: Show me, or Do it for me (2026-11-27)
- [ ] Ask "show me how to change the wallpaper": the screen dims, Pebble flies above the middle, two cards slide out. Click "Show me": it runs as before, you click each step.
- [ ] Ctrl+Alt+Space > Ask with nothing selected, type "show me around this site" or "teach me how to make a pivot table in Excel" (0.54.1): Teko opens the app or site if needed, then the guide tour runs (glides, tour stops with text beside each part) in your Show me or Do it for me mode; it does not just answer in the bubble.
- [ ] Ask again and click "Do it for me": each step shows a "Teko clicks" badge with a filling bar, then the ring taps and the control is pressed. Your mouse does not move.
- [ ] The cards answer real mouse clicks (the overlay never takes focus). Keys 1 and 2 pick too; Esc cancels.
- [ ] In "Do it for me", a text box, a Send/Delete/Pay button, or a bank or sign-in window gets a green "Your turn" badge and waits for your click.
- [ ] Turn on "Always do this" before picking: next time there is no question. Settings > Voice > How Guide runs shows the saved choice; "Ask each time" brings the question back.

## Highlight and ask (0.13.0, issue #54)
- [ ] Press Ctrl+Alt+P: the screen dims a little, the cursor disappears and Pebble follows your mouse. Hold the left button and move: a glowing trail follows Pebble. Let go: the marked area opens in the bubble with its text and picture.
- [ ] Say what you want right after letting go (Gemini + mic on): "Listening..." shows, then the answer is about the marked area. Say nothing for 6 s: the bubble just stays with its normal actions (Explain, Translate, ...), pick one.
- [ ] Esc or right click cancels. A short click without moving takes nothing.
- [ ] Settings > General > Highlight with a mouse button: choose Side button: Back (or Forward). Press that button anywhere: the same highlight mode starts. Other mouse buttons and normal clicking are untouched. Choose Off: the side button works as usual again (Back in a browser).
- [ ] The chosen side button does nothing else while it is on, also after closing Settings and after waking the PC from sleep. Quit Teko: the button works again at once.
- [ ] Two monitors and 125%/150% scale: the trail lines up with the pointer and the picture is the marked area, not another one.
- [ ] Without a Gemini key the bubble opens with the actions only (no listening, no error).

## Highlight and ask, take two (0.14.0)
- [ ] Ctrl+Alt+A (your shortcut): the screen dims, your normal arrow stays with a small pearl dot beside it. Pebble stays in its corner (it is no longer the cursor).
- [ ] Paint over something and let go: Pebble comes to where you let go and your menu (ring, arc or dial, as in Settings) opens with Explain, Translate, Copy text, Summarize, Save picture, Ask. It does not close by itself while Teko listens.
- [ ] With the mic unmuted, say "translate it" or any question instead of clicking: the menu folds and the answer comes. "copy the text" copies; "save it" saves the picture.
- [ ] Copy text and Save picture never send anything to the AI. Explain/Translate/Summarize send the picture only after the choice.
- [ ] Start it from the menu: Ctrl+Alt+Space with nothing selected, pick Highlight.
- [ ] Start it by voice: Ctrl+Alt+G, say "highlight this".
- [ ] Live-checked in dev 2026-11-27 (no voice): picker showed arrow + dot, ring opened with the six choices.

## Kumo mascot (0.15.0)
- [ ] Fresh settings (or Settings > Kumo > pick Kumo): the soft cloud floats in its corner, blinks, looks at the cursor.
- [ ] Every mood reads: listening waves, thinking drizzle, happy sparkles, oops storm, sleeping moon.
- [ ] Taskbar, tray and Alt+Tab show the blue tile with the cloud; the 16 px tray icon reads as a cloud.
- [ ] Settings tab, tray menu ("Show Kumo", "Kumo position"), chat subtitle and onboarding say Kumo; the Pebble tile still says Pebble.

## Provider voice rests after quota (issue #88)
- [ ] With the Gemini voice out of quota: the first read aloud falls back to Windows as before; the next ones in the same hour start with the Windows voice at once (no wait), and teko.log has no new "failed at piece" line.
- [ ] An hour later (or after a Teko restart) the provider voice is tried again.

## Freeze watchdog dump (issue #89)
- [ ] Freeze a test build (developer build with a test freeze): within about 45 s teko.log says "dump Ok", %APPDATA%\Teko\hang.dmp is larger than 1 MB, and Teko starts again.
- [ ] No console window or second Teko flashes while the dump is written.

## Auto-update (issue #87)
- [ ] With the repo still private: one minute after start, nothing pops up; teko.log has one "update check failed" line and Teko keeps working.
- [ ] Tray > Check for updates with no newer release: a notification says "Teko is up to date".
- [ ] Publish a newer signed release (installer, .sig, latest.json). Within a minute of a restart a notification says it is ready and the tray item reads "Update to X.Y.Z". Nothing installs by itself.
- [ ] Click "Update to X.Y.Z": the installer runs without questions, Teko starts again on the new version, settings, chats and keys are kept.
- [ ] A latest.json with a wrong signature is refused: "The update did not install", the old version keeps running.

## Read-along card (Hop)
- [ ] Select a paragraph in Edge or Word, Ctrl+Alt+R: a card opens beside Kumo with the text, and a tiny Kumo hops onto each word as it is said. With a Windows voice it should never be more than one word off; with the Gemini voice it may drift by about one word.
- [ ] A long selection: the card scrolls so the word being read stays in view.
- [ ] Ctrl+Alt+T (read the translation): the card shows the translated words.
- [ ] Esc stops the voice and the card goes away; reading a new selection replaces the card; the bubble's own read aloud and Guide narration show no card.
- [ ] The card never takes focus: typing in the app keeps working while it reads; clicks go through it.
- [ ] Settings > Voice > "Show the words while reading" off: voice only, no card.
- [ ] Arabic text: Kumo hops right to left.

## Live dictation
- [ ] Tap Ctrl+Alt+M once, then speak a few sentences into Notepad: words appear while you talk (about 1 to 2 s behind), the newest ones wait in the dashed pill on the card first.
- [ ] Tap again (or press Esc, or stay quiet 3 s): it stops; the last check fixes small mistakes in place.
- [ ] Hold Ctrl+Alt+M while speaking: the card says "Let go of the keys to type" and the words appear when you let go.
- [ ] Say "on Monday, no wait, Tuesday": Tuesday stays, Monday is gone (erased live if it was already typed).
- [ ] With a TV or a video talking in the background: its words are not typed.
- [ ] Click elsewhere in the same document while dictating: typing continues at the new place and Teko never erases anything after that.
- [ ] Switch to another window while dictating: the card says typing paused and nothing lands in the other window.
- [ ] A password field: nothing is typed.
- [ ] A 3-minute dictation on a free Gemini key: live words stop after 2 minutes (no quota errors), the last check types the rest.

## Provider fallback (#77)
- [ ] With a Gemini key out of quota and an OpenAI or Claude key saved: Ask answers, and the bubble status says "Answered by OpenAI (gpt-...)".
- [ ] Same in chat (Alt+Q): the answer comes, then a small note says who answered.
- [ ] Settings > AI > "Try another provider when busy" off: the quota message shows instead, no other provider is called.
- [ ] Only a Gemini key, Ollama not installed: the usual quota message, no delay beyond a few seconds.

## Voice on this PC (#84)
- [ ] Settings > Voice > Speech to text: pick "On this PC", press Download (68 MB): the button counts up, then shows Remove and the help says your voice stays on this PC.
- [ ] Turn Wi-Fi off. Hold Alt (voice ask) and speak: the question is written and, with Ollama running, answered.
- [ ] Wi-Fi off, Ollama running with a tool model (llama3.2), provider Ollama: Ctrl+Alt+G "set the volume to 30" plans and runs. The card shows the words at the end, not live.
- [ ] Wi-Fi off: Ctrl+Alt+M dictation types the words when you stop (no live words in this mode).
- [ ] Back on Gemini with the engine downloaded and Gemini out of quota: voice ask, dictation and voice command still work (the engine writes the words; another provider plans if one has a key).
- [ ] Remove deletes %APPDATA%\Teko\voice; choosing "On this PC" again without it says to download the engine first.
- [ ] Task Manager while transcribing: whisper-cli.exe runs for a moment, no console window flashes.

## What's new card (#79)
- [ ] Install a new version over an older one: the "What's new in Teko" card shows once at start; Esc or Got it closes it; the next start shows nothing.
- [ ] A fresh install shows the tour, not the card.

## Send feedback (#80)
- [ ] Settings > About > Send feedback and tray > Send feedback… open a GitHub new-issue page titled Feedback with Teko version, Windows version and the last 50 log lines; your home folder shows as %USERPROFILE%. Nothing is filed until you press Submit.
- [ ] Opens a new issue on the public Yasine8710/teko-releases (same as crash reports), not a 404.

## Export and import (#83)
- [ ] Settings > Privacy > Export: Explorer opens on Documents with "Teko backup <date>.json"; open it in Notepad: no API key, no microphone id.
- [ ] On another PC (or after changing a few settings and memory lines): Import… that file: the list shows what will change, nothing changes until Apply; Apply updates the settings and adds the missing memory lines; your keys still work.
- [ ] Import a random .json: "That file is not a Teko backup."

## Voice command undo (#82)
- [ ] Ctrl+Alt+G "make a small calculator website on the desktop and run it locally": then press Undo on the card: the new folder, its files and the local site are gone (the browser tab shows it cannot connect).
- [ ] Same, but edit index.html before Undo: the card says it kept index.html; the other files go.
- [ ] Ask it to write a file into a folder that already has your files: Undo removes only the new file, your files stay.

## Usage meter (#78)
- [ ] Ask a few questions, then Settings > AI > Today: "Gemini: N requests, about T tokens"; restart Teko: the counts stay.
- [ ] Set "Daily request limit" to 5 and ask 4 questions: a Windows notification says Gemini is close to the limit, once that day; the Today line turns red with the percent.

## Shortcut cheat sheet (#76)
- [ ] In any app, hold Ctrl+Alt alone about a second: the list of Teko shortcuts shows beside Kumo; let go: it hides. Typing in the app keeps working (no focus taken).
- [ ] Pressing a real shortcut (Ctrl+Alt+Space) never flashes the sheet. Change a shortcut in Settings: the next hold shows the new keys. Switch the UI language: the sheet follows.
- [ ] Task Manager: Teko CPU stays near 0% while idle with the sheet polling.

## Actions per app (#81)
- [ ] Settings > Actions > Edit Summarize > Programs: msedge.exe. Select text in Edge and open the menu: Summarize is first; in Notepad the usual order.
- [ ] A custom action "Explain code" bound to code.exe comes first in VS Code.

## Clipboard history (#85)
- [ ] Off by default: copy some text, Finder (Ctrl+Alt+F) > Tab says the history is off.
- [ ] Settings > Privacy > Clipboard history on. Copy a few texts over an hour, then Finder > Tab > "invoice an hour ago": the right copy is first; Enter puts it back on the clipboard (Ctrl+V pastes it).
- [ ] Describe it in a sentence ("the address I copied for the delivery"): after a pause the AI picks it ("Picked by the AI").
- [ ] Copy a password from KeePassXC, Bitwarden or 1Password: it never appears.
- [ ] Delete history empties it at once; %APPDATA%\Teko\clipboard.db holds no old text.

## #86 Accessibility
- [ ] NVDA on: open Settings, Tab through each page. Every box and switch reads its row name and help (not "edit, blank").
- [ ] NVDA on: select text, open the Teko menu. NVDA says "Teko, menu" and reads the selected choice as arrows move.
- [ ] Keyboard only: Settings, chat, Finder and the menu all work without the mouse; a focus ring is always visible.
- [ ] Windows high contrast (Settings > Accessibility > Contrast themes, "Night sky" and "Desert"): Settings, bubble, chat and Finder text readable, buttons have edges, no gradients.

## Chat: Kumo Sky (0.21.0)
- [ ] Alt+Q: the chat (760x700) opens in the middle of the screen with Kumo beside the close button; it cannot be resized or dragged; Alt+Q again or Esc hides it, and it opens in the middle again.
- [ ] Kumo is your chosen mascot (Settings > Kumo tab), tilts with thought bubbles while answering, hops when done.
- [ ] Empty box: the round button is a mic; type a letter: it becomes send; while Kumo answers: stop.
- [ ] Photo button: pick 2 photos: they show as tiles, then as polaroids in your message; click one to zoom, Esc closes it.
- [ ] Paperclip: a PDF (under 10 MB) gets a real answer about its content (Gemini, Claude or OpenAI; Ollama says it can't).
- [ ] Paperclip: a Word, Excel and PowerPoint file each get answered from their text; a damaged one says Teko could not read it.
- [ ] Drag a file from Explorer onto the window and paste a copied picture with Ctrl+V: both land in the tray.
- [ ] Mic (Gemini): Kumo listens with rings and the bars move with your voice; press send: "Writing it down…", then the voice note is sent and answered; play replays it; "What you said" shows the words.
- [ ] Trash or Esc while recording throws the note away; with the mic muted in Windows the chat says so.
- [ ] Close and reopen the chat, open that thread from the clock button: the voice note shows its words, play is greyed out.
- [ ] Clock button: drawer with New chat, search, your chats, this chat's model, Rename, Delete, Delete all history.
- [ ] Light and dark theme both readable (Settings > Look).

## Kumo drop (0.22.0)
- [ ] Settings > Kumo > Drop files on Kumo: off by default; switch on: catch animation, ring actions and the Shred undo window appear.
- [ ] Drag a file from Explorer onto Kumo: Kumo listens and its eyes follow, the pearl halo turns and the actions fan out toward the middle of the screen.
- [ ] Hover an action: it grows and its name shows by the cursor; Shred says "gone for good" in red; actions a file can't do (Extract text on a video) are dimmed.
- [ ] Drop on Kumo itself: Kumo thinks, then suggests up to three things with a reason each; Shred there needs a second click.
- [ ] Catch: Mist (droplets swirl in) and, after picking it in Settings, Inhale (wind, the file stretches and is sucked in); Kumo bounces as it lands.
- [ ] Shred a test file: it disappears, the note counts down with Undo; Undo brings it back; letting it run out deletes it (not in the Recycle Bin).
- [ ] Shred a folder: a "Hold to shred" card first; Keep it cancels.
- [ ] Tidy up a screenshot from the Desktop: it moves to Pictures, Undo moves it back.
- [ ] Zip a folder: folder.zip appears beside it. Copy path pastes the full path. Extract text on a screenshot shows its words, Copy copies them.
- [ ] Drag a file away from Kumo without dropping: the ring closes and Kumo goes back to rest. Clicking the empty area closes a card or note.

## Ask: do it for me, show me where (Kumo flies)
- [ ] Nothing selected, open the menu, Ask: "show me where dark mode is" in Settings. Kumo flies beside the control, it lights up, Kumo looks at it; you click; next step.
- [ ] Ask in Notepad: "save this as a file for me" (or "export this as a PDF for me" in an app that has it). A glowing frame says "Teko is doing it · Esc to stop", each press ripples, Esc stops at once.
- [ ] Ask "open spotify" (any app): the command card opens it. Ask "what is the capital of Peru?": answered in the bubble as before.
- [ ] With text selected, Ask "make this shorter": answered about the text, never a job.
- [ ] Voice "show me how to change the wallpaper" still offers the choice screen (or follows Settings); voice "do it for me" jobs skip it.
- [ ] Two monitors and 150% scale: Kumo lands beside the right control, the frame fits the window.

## Ask: Teko takes the pointer (Comet, Route map, Halo)
- [ ] Open a web form or a lab page, nothing selected, menu > Ask: "do the lab 1" (or "fill in this form"). Within a moment the spinning arc sits on the pointer; then the pointer glides to each box, clicks, types the answers, picks options, scrolls when needed.
- [ ] Comet (default): a fading tail behind the pointer, a ring on each click, Kumo waits on the window's top corner. Whoosh on moves, glass tick on clicks, soft ticks while typing.
- [ ] Settings > Voice > Do it for me look: Route map keeps the path with numbered stops (notes climb); Halo shows only a glow and a "Teko" tag on the pointer (small crisp clicks). Sounds off in Settings: silent.
- [ ] A Submit / Send button: Teko stops on it and shows "Press “Submit lab”?" beside it. Not now (or Esc) stops with "Everything before it is done"; Press it (or Enter) clicks it.
- [ ] Move the mouse while Teko works: it lets go at once ("You moved the mouse, so I let go"). Esc does the same.
- [ ] A box that already has text: Teko adds to the end unless the AI says to replace it. Undo (Ctrl+Z) in the page brings the old text back.
- [ ] Time it: from Enter to the first glide, and between steps on one screen (should feel continuous; each new screen costs one AI look). Note the numbers from teko.log ("guide: look took ... ms").
- [ ] An app run as administrator: Teko says Windows won't let it use the pointer there.
- [ ] A long page (lab with questions below the fold): Teko scrolls on its own to reach the next question and the buttons at the bottom, then keeps going without stopping after the first step.
- [ ] Teko uses keys like a person when it helps (Tab to the next box, Page Down); it never presses Enter itself.
- [ ] If a step changes nothing, Teko tries another way once, then stops with "I'm stuck on this screen". teko.log shows "guide: step <kind> on <control kind>" per step.
- [ ] Two monitors and 150% scale: the pointer lands on the right control, the drawing follows it.

## Ask: tours and faster steps (0.27.0)
- [ ] Open a project page on github.com, menu > Ask: "teach me how to use GitHub, step by step". The pointer glides to each part (Code, branch, Code button, commits, README, Issues, Pull requests...), stops, a ring lights the part, the explanation writes itself in beside it, stays about 3 s, then Teko moves on without asking. It only clicks to open the next section.
- [ ] Settings > Voice > Step text: Glow stream is picked by default. Each button plays a sample line in its way (Glow stream, Typewriter with a caret, Word glow, Decode). The next tour uses the picked one.
- [ ] Speed: glides feel quick (about 0.15-0.4 s) but still easy to follow; a tour of one screen runs from one AI look (teko.log: "guide: step explain" several times after one "guide: look took").
- [ ] Moving the mouse or Esc during a tour stops it at once.
- [ ] Windows "reduce animations" on: the step text appears at once.
- [ ] 0.28.0 speed: the pointer starts moving before the AI has finished (teko.log "first after N ms" is well under "look took"); in a tour there is no "Looking at the window" between batches on the same page; "read took" is lower than before (controls and picture read at once).
- [ ] 0.29.0: hands off the mouse for a whole job: Teko never says "You moved the mouse". Nudge the mouse on purpose: it lets go at once (teko.log "the person's own mouse moved"). After a click that opens a known next screen, teko.log shows "planned steps, no new look" and the next step starts in about half a second.

## Kumo in a corner: choices stay on screen
- [ ] Kumo docked bottom-right: drag a file onto Kumo. Every drop choice is fully on screen (fanned up-left), the name above the cursor is never cut off.
- [ ] Same with Kumo docked top-left and bottom-left, and with 6 drop actions in Settings.
- [ ] Kumo docked in a corner: open the Teko menu in each style (Ring, Arc, Dial). No choice is cut off; the selected choice's name does not cover another choice.

## Kumo drop: your own ring actions (0.24.0)
- [ ] Settings > Kumo > Actions in the ring shows 6 seats in ring order. Click a seat: its editor opens below. Earlier / Later and dragging a seat change the order; the ring follows on the next drag.
- [ ] Rename a built-in (Zip -> "Pack it"): the ring tag and Ask Kumo's "All actions" say "Pack it". Original name brings "Zip" back.
- [ ] Shred's seat holds the undo window; Tidy up's seat takes one folder (empty = by file type). A Tidy up then moves into that folder.
- [ ] Fill all 6 seats: no Add seat is left. Remove one: it can be added back from the free seat. Reset to default needs a second click and deletes your own actions.
- [ ] New: Ask AI with name "3-line summary" and a prompt. Drop a PDF on it: a small chat rises beside Kumo with the file and the prompt, the answer types in, then "Want to dig deeper? Open in Chat" slides up.
- [ ] Open in Chat (or the corner button): the small chat grows smoothly into the normal chat in the middle of the screen, same messages, History and the photo/file/screenshot buttons fade in. No flicker or jump at the end.
- [ ] Ask AI on a picture, a Word file, a text file and a folder; on a video the AI petal is dimmed.
- [ ] Alt+Q while the small chat is open: closes it; Alt+Q again opens it full size with the same chat.
- [ ] New: Open with a program "code" (or "paint"): drop a file on it, it opens in that program. A wrong program name says Kumo couldn't find it.
- [ ] Kumo docked top-left: the small chat opens below Kumo, inside the screen. At 150% scale it is the same size on screen.

## Kumo drop: Ask anything, small chat beside Kumo (0.25.0)
- [ ] Kumo docked bottom-right: drop a file on an Ask AI action. The small chat opens just above Kumo, right edges lined up, not in the middle of the screen.
- [ ] Open in Chat: the small chat slides and grows from beside Kumo to the middle of the screen and becomes the normal chat.
- [ ] Settings > Kumo: seat 1 is Ask anything; it has no Remove button. A ring that was full before keeps your own actions (the last built-in made room).
- [ ] Drop a PDF on Ask anything: the small chat opens beside Kumo with the file attached, nothing sent, the input says "What should Kumo do with it?". Type a request: it answers about the file, then the Open in Chat offer shows.
- [ ] Drop a video or an .exe on Ask anything: the chat gets a "Dropped items" note with its path and size; ask "where should I keep this?".

## Kumo drop: each drop is its own named chat (0.25.1)
- [ ] Drop a folder on Ask anything: the small chat's title is the folder's name before you type. Type "test" and send: the title stays the folder's name.
- [ ] Drop a second file: a new chat named after that file opens; History lists both chats under their own names.
- [ ] Click the small chat's title, type a new name, Enter: the name changes, before and after the first message.

## Chat: Rail design (0.26.0)
- [ ] Open the chat from the shortcut or the tray: your chats are listed on the left, each with its icon (DIR for a dropped folder, PDF, IMG, a speech bubble for typed chats), the open one highlighted.
- [ ] Drop a file on Kumo: the small chat beside Kumo has no list. Open in Chat: it grows to the middle and the list appears with the new chat in it.
- [ ] Search, New chat, Rename, Delete chat and Delete all history work from the left list; Esc closes the window.
- [ ] Dark theme and Arabic: the list sits on the correct side and stays readable.

## Answer window: before and after (0.30.0)
- [ ] Select a sentence with typos, Ctrl+Alt+Space, Fix: "Your text" shows the old words struck in red, the "Result" panel shows the clean sentence, Replace is the one blue button; Tab replaces it.
- [ ] Ask "explain what a CDN is with a short list": the "Answer" panel shows bold words, headings and bullets, no ** or ### marks; Copy is blue and copies the answer as written.
- [ ] Try again runs the same request once more; Show full answer sits inside the panel for long answers.
- [ ] Dark theme and Arabic: labels and panels stay readable and on the correct side.

## Ask: Teko does anything (0.31.0)
- [ ] Ctrl+Alt+Space with nothing selected, Ask, type "search YouTube for lofi music": the bubble hides, the browser opens the YouTube results page at once, no "press it?" card.
- [ ] Ask "open Notepad and write a shopping list with 3 items": Notepad opens and the list is typed in it.
- [ ] Ask "send 'on my way' to <a contact> on WhatsApp" (WhatsApp open or installed): Teko finds the chat, types the message and presses Enter by itself.
- [ ] Ask "open a new tab and go to wikipedia.org": Ctrl+T, the address typed, Enter.
- [ ] Ask "what is the capital of Peru?": no clicks; the bubble comes back with the answer; a follow-up works.
- [ ] Ask "set the volume to 30": Teko hands it to the voice command card, which sets it.
- [ ] Between steps on the same screen there is no visible pause (pointer jumps, text appears at once); a page or app that opens is used as soon as it shows.
- [ ] Moving the mouse or Esc stops Teko at once. A bank, PayPal or sign-in page stays yours: Teko points and waits.
- [ ] 0.31.1: after you press Enter in Ask, Teko's first move comes in about 1 s ("Looking at your screen" barely shows). Ask "summarize this page" on a web page: Teko takes one extra look with a picture (a few seconds) and answers.

## Conversations (0.32.0-0.33.0, #110)
- [ ] Settings > Conversations: the switch is off by default; turned on, each of WhatsApp, Instagram, Messenger and Telegram has its own switch and a Sign in button that opens the app's own page; signed in, the row says so.
- [ ] Telegram phone link: paste a bot token, Teko checks it, send /start <code> to the bot, the row says "Your phone is linked"; Send a test reaches the phone.
- [ ] A new message from someone in a chat Teko has never held: the card asks (I'll answer, Let Teko reply, Later) and the phone gets the same question with buttons; nothing is sent before a yes.
- [ ] After Let Teko reply, Teko answers in about a second, the first message carries the note, and the next messages come without a new knock.
- [ ] You type in that chat yourself (in the app or on the phone): Teko hands it back and stops writing there. Stop on the pill stops every chat at once.
- [ ] Answer the Telegram notification with words: Teko sends exactly those words, once, then lets go of the chat.
- [ ] Voice command: "let Teko talk with <a contact> on WhatsApp": the card asks for a yes, then Teko holds that chat and answers new messages. A name two chats share asks "Which one"; an unknown name says to open the chat once first.
- [ ] Ask with nothing selected, "take over my chat with <a contact> on Instagram": handed to the voice command card, same as above.
- [ ] Telegram Web K and Messenger, signed in: the open chat's name and lines are read right, mine on my side, and a sent reply leaves the box (these selectors were only checked on test pages).
- [ ] No app window shows in the taskbar or on screen while Teko watches; message text never appears in the log.

## Catch-up: what did I miss (0.34.0, #119)
- [ ] With Conversations on and two apps signed in, get a message on each, then say "what did I miss": the voice card shows one line per person (who, which app, what they want), and the same text reaches the phone.
- [ ] After the catch-up, those chats still show as unread in WhatsApp/Instagram (Teko did not open them).
- [ ] No unread chats: "Nothing new in your chats." Conversations off: Teko says to turn them on. Ask "any new messages?" with nothing selected does the same through the voice command.

## Voice reminders (0.35.0, #120)
- [ ] Say "remind me to drink water in 2 minutes": the card says "I'll remind you: drink water in 2 min"; 2 minutes later a chime, Kumo reacts, a Windows notification "Teko reminder", and the phone gets "Reminder: drink water" when linked.
- [ ] Say "remind me to call Karim at <a time 3 minutes from now>": it fires at that minute, once.
- [ ] Say "when I open Notepad, remind me to write the list": nothing until Notepad comes to the front, then it fires once.
- [ ] Settings > Voice > Reminders lists the waiting ones (time in your language, "When Notepad is open"); Delete removes one and it never fires. Quit and restart Teko: waiting reminders are still there and still fire.

## Meeting notes (0.36.0, #121)
- [ ] Say "take notes of this meeting": the card asks for a yes (and says to tell the others); after yes a red pill "Teko is taking notes" with a running clock sits at the top centre, over every window, and never takes the keyboard.
- [ ] Play a video with speech for 2-3 minutes and say a few sentences yourself; press Stop on the pill: it says "Stopping...", disappears, and a notification says the notes are in Chat.
- [ ] Alt+Q: a new chat named after the meeting holds the transcript ("Others" for the video, "You" for your words) and notes with Summary, Decisions and Action items; a follow-up question about the meeting works.
- [ ] With the Telegram link on, the phone gets the title and the first summary line. Saying "stop the notes" instead of pressing Stop does the same. A meeting where nobody speaks gives "Teko heard nobody speak" and no chat.

## Phone remote (0.37.0, #122)
- [ ] With the phone linked, write "set the volume to 20" to the bot: the PC volume changes and the phone gets the result.
- [ ] Write "send me my CV" (or a file name you have): the phone gets "Send CV.pdf to your phone?" with Yes and No; Yes sends the file as a document; No sends nothing and says so.
- [ ] Write "lock the PC": it locks. A file over 45 MB is refused with a clear message.
- [ ] Reply to an old "conversation done" notification: nothing runs. A reply to a chat notification still goes to that chat.

## Conversation rules (0.38.0, #123)
- [ ] Settings > Conversations > Who Teko answers: add WhatsApp "<a contact>" Always answer. A new message from them: no card, Teko answers at once.
- [ ] Add another contact as Never answer: their message brings no card and no reply until you read it yourself.
- [ ] Set quiet hours around the current time: someone new writes and Teko answers without asking (a Never contact still gets nothing).
- [ ] Set the daily summary 2 minutes from now after a conversation Teko finished: the phone gets "Today Teko handled 1 conversation" with its summary, once.

## Routines (0.39.0, #124)
- [ ] Ask "open Notepad and write a shopping list with 3 items"; when done, say "save that as shopping list": Teko says it saved it.
- [ ] Close Notepad, say "do my shopping list": Ask opens Notepad and writes a list again.
- [ ] "list my routines" names it; "run shopping list every day at <2 minutes from now>": it runs at that minute and shows in Settings > Voice > Reminders for the next day; Delete there stops it.
- [ ] "delete the routine shopping list": gone; "do my shopping list" now says there is no such routine.

## Finder inside files (0.40.0, #125)
- [ ] Save a Word file "notes-a.docx" containing "the boat leaves at noon" in Documents; wait a minute for Windows to index it. Ctrl+Alt+F, type "the document that says the boat leaves at noon", Enter: notes-a.docx is listed with Matched: inside: "the boat leaves at noon".
- [ ] A PDF with a known sentence: found the same way if Windows indexes PDF contents on this PC (note which).
- [ ] Typing plain words still shows results instantly (no pause from the content search).

## Brook pages, Tonight, checksums (0.41.0, #126)
- [ ] Paste a download page link (for example a project's releases page): Brook lists its files as offers; Download on one starts it.
- [ ] Paste an Ubuntu ISO link (its folder has SHA256SUMS): when done the row says "checksum OK".
- [ ] On an offer press Tonight: the row says "Starts at 01:00" (or your Settings > Brook time); set the time 2 minutes ahead before pressing it and it starts by itself then; Start now starts it at once.

## Focus time (0.42.0, #127)
- [ ] Say "focus for 2 minutes": a green pill "Focus time" counts down at the top centre.
- [ ] Have someone write to you on a Conversations app meanwhile: no card and no phone message. When the time ends: chime, a notification "1 chat waited for you", then the card.
- [ ] "stop focus" (or Stop on the pill) ends it at once without the chime; held cards show.

## First-run tour (0.43.0, #130)
- [ ] Settings > About > Tutorial, go through the practice: four tour cards follow, each with your shortcut as keys; Try it on the Finder card opens Finder; Skip the tour jumps to "You're all set".
- [ ] Arabic and dark theme: the cards read right to left and stay readable.

## Conversations: broken page detection (0.44.0, #142)
- [ ] With a Conversations app on, break its page for Teko (for a developer: change a selector in its adapter in a test build): after about a minute a notification and the phone say "<App> changed and Teko can't read it any more"; restore it and "<App> works again for Teko" follows.

## Conversations pace (0.45.0, #143)
- [ ] (Developer, test account) Lower `hourly_cap` in a test build to 2, let Teko answer three messages on Instagram: the third waits and the phone says Teko reached its limit; a reply typed on the card still goes.

## Conversations: /stop from the phone (0.46.0, #144)
- [ ] While Teko holds one or more chats, send "/stop" to the Teko bot on Telegram: the pill goes away and the phone says "Stopped. Teko let go of N chats."; with none held it says Teko wasn't talking in any chat.

## Conversations: draft mode (0.47.0, #145)
- [ ] Turn on "Ask before each reply", let someone write: the phone shows Teko's reply with Send and nothing goes out; tap Send and it goes. Next time change it in the card's box and press Enter: the changed words go.

## Conversations: log (0.48.0, #146)
- [ ] After Teko handles a chat, Settings > Conversations > "What Teko said for you" shows it with the summary and the messages; Delete removes it, Delete all empties the list, and it survives a restart.

## Conversations: style per person (0.49.0, #147)
- [ ] Give one contact a style very unlike the global one (for example "formal, French"), let Teko answer them and someone else: each chat follows its own style.

## Conversations: memory per contact (0.50.0, #148)
- [ ] Let Teko agree something small with a contact (for example "I'll bring the charger"), end it, then have them ask about it later: Teko's reply stays consistent. Delete that row in the log and ask again: Teko no longer knows.

## Conversations: calendar (0.51.0, #149)
- [ ] Link the Google or Outlook private iCal address in Settings > Conversations: the toast counts this week's busy times. Ask Teko (from another account) "are you free <a busy time>?" and "<a free time>?": it answers from the calendar and never accepts; the phone gets the question.

## Conversations: voice notes and photos (0.52.0, #150)
- [ ] In each app, while Teko holds a chat, receive a voice note: the log says it was understood and Teko answers what was said. Receive a photo with and without a caption: Teko answers about it. Turn the switch off: Teko no longer reads them.
- [ ] The voice note play-button selector of each adapter (`S.voice`) matches the live page.

## Conversations: groups (0.53.0, #151)
- [ ] In each app, a group message without a mention: no knock, no answer. Set the group to "Always answer", get mentioned or replied to: Teko answers once and lets go. Check `group` and `mentioned` are true in unread() on the live pages (WhatsApp, Messenger, Instagram selectors are guesses).
