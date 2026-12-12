# Conversation takeover ("Teko, handle this chat")

Owner request 2026-12-03. The person hands a chat to Teko (voice Ctrl+Alt+G or typed in Ask) and Teko carries it on as them, in the background, even while they watch a fullscreen video. With the feature on, a NEW conversation (someone writes first) waits for the person's approval before Teko answers. The person's phone gets a notification when a conversation starts and when it ends.

## Owner decisions (2026-12-03)
- Phone: a **Telegram bot** the person creates (BotFather token pasted in Settings). Approve / Decline buttons on the phone.
- Teko's **first message** in a conversation it takes over ends with a short note ("(my assistant Teko is replying for me)"); editable or off in Settings.
- Apps in v1: **WhatsApp, Instagram, Messenger, Telegram** (web versions).
- The person accepts the ban risk (these apps forbid automation). Settings repeats the warning before an app is turned on.

- Approval card: option 1 **Knock** of the preview https://claude.ai/artifact/BjB1UsV6RrrveYjohjxD9W (slides out of Kumo with a spring, the first message types itself in, "I'll answer" / "Let Teko reply"). While a takeover runs, a small "Teko is talking with Sara" pill sits by Kumo.
- Issues: epic #110; parts #111 settings + Telegram, #112 hidden windows, #113 adapters, #114 engine, #115 card + phone buttons, #116 voice + Ask, #117 live checklist.

## Why Teko's own hidden windows (the only way that meets "works in the background")
- Driving the person's own browser (UIA, pointer, keys) needs the window in front: it would break a fullscreen video, and a background tab has no accessibility tree. Not usable.
- Windows toast reading (UserNotificationListener) needs a packaged app. Not usable.
- Official APIs (WhatsApp Business, Instagram Graph) are for business accounts only. Not usable.
- So Teko runs each enabled app's **web version in its own hidden WebView2 window** with its own profile folder (`%APPDATA%\Teko\convo\<app>`), signed in once from Settings (WhatsApp/Telegram: QR from the phone as an extra linked device; Instagram/Messenger: normal sign-in). It never touches the person's mouse, keyboard or browser.
- Hidden pages are throttled by Chromium: the windows use `background_throttling(Disabled)` and the args `--disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows`, which need their own WebView2 environment (own `data_directory`).
- Rust talks to the page only through WebView2 `ExecuteScript` (`WebviewWindow::with_webview`), which returns JSON. The remote site gets **no Tauri IPC** (no capability lists these URLs), so a hostile page cannot call Teko.

## Parts (one issue each, in this order)
1. **Settings + Telegram link** (`teko_core::convo` settings, Settings > Conversations tab): feature switch, the four apps (each: switch, Sign in button, signed-in state), reply style (how I write, language), disclosure note (switch + text), Telegram bot token (Credential Manager, never in settings.json), pairing (send /start to the bot, Teko learns the chat id), Test notification. `teko_core::telegram` builds Bot API requests; `app/src/telegram.rs` sends and long-polls `getUpdates` for button presses.
2. **Hidden app windows** (`app/src/convo_web.rs`): one per enabled app, created at start when the feature is on, shown only for sign-in. `eval_json(app, js) -> Result<Value>` over ExecuteScript. Survives sleep and network loss (reload after 60 s with no heartbeat).
3. **App adapters** (`src/ui/convo/<app>.js`, injected): `unread()` (chats with new incoming messages: id, name, last messages), `open(id)`, `read(id)` (last 30 messages: who, text, time), `send(id, text)` (type into the composer with input events, press send), `signedIn()`. Pure selectors live in one table per app so a site change is a one-line fix. Fixture HTML per app under `tests/ui/convo/` for Playwright tests. Real selectors need the owner signed in once (owner consents to the DOM being inspected; message text is never logged).
4. **Engine** (`teko_core::convo` pure state machine + `app/src/convo.rs` loop): polls every 2 s. States per chat: `Watching` -> (new incoming chat) `AwaitingApproval` -> `Active` -> `Done` (or `Declined`, `HandedBack`). A chat the person hands over by voice/Ask goes straight to `Active`. Replies: AI gets the person's style, the last 30 messages and rules; answers JSON `{reply, done, ask_person}`. Human pace: waits 4-15 s by length before sending (lower ban risk). Never agrees to money, meetings, passwords, addresses or anything it does not know: it sends `ask_person` to the phone and the PC card and waits ("Sara asks if you can come Friday. What should I say?"). Ends when the AI says done or after 15 min of silence; summary to the phone. Max 40 replies per chat. The person replying themselves in that chat (seen as an outgoing message Teko did not send) hands the chat back at once.
5. **Approval card** (`src/ui/convo.html`): topmost, non-focus-stealing card beside Kumo (shows over a fullscreen browser video) with the sender, app, first message preview, Let Teko reply / I'll answer, an animation chosen from a preview. Same choice on the phone (Telegram inline buttons). First answer wins; the other is withdrawn.
6. **Triggers**: voice command function `take_over {app, contact, goal?}` in `command.rs`; Ask (Free) act `{"do": "take_over", "app", "contact", "goal"}`. Both refuse when the feature or that app is off and say where to turn it on. Ambiguous contact: the card lists matches.
7. **Live checklist + docs.**

## Notifications (Telegram)
- Started: "WhatsApp: Sara wrote to you. Let Teko reply?" [Let Teko reply] [I'll answer].
- Needs you: "Sara asks: ... What should Teko say?" (the person answers by replying to the bot; that text is sent as is).
- Done: "Done with Sara on WhatsApp (6 messages). Summary: ...".
- The person's own bot: Telegram's servers see these texts. Settings says so.

## Not in v1
Group chats (only one-to-one), voice notes and pictures (Teko says it will look later and asks the person), several conversations at once beyond 3, mobile apps.

## Progress
- 2026-12-03 #111 done: Settings > Conversations, Telegram bot link and pairing (commit 6ff194a).
- #112 hidden windows, verified live: WhatsApp Web in Teko's own off-screen window (profile `%APPDATA%\Teko\convo`) stayed `visibilityState: visible` with timers at 9.5-10 ticks/s over 7 minutes (`convo_probe`, test build over CDP). Tauri's `background_throttling` is not supported on Windows, so the window sits at (-32000, -32000), visible and out of the taskbar, with the Chromium flags above. Navigation is locked to each app's own hosts; new windows and permissions are refused.
- #115 card: `convo.html` (Knock), `convo://ask|settled|pill`, `convo_answer`, `convo_scene`, `convo_stop_all`; 6 UI tests.
- #114 engine: `app/src/convo.rs` loop every 2 s over a `Page` trait (tested with a fake page: reply with note, no second AI call without news, NeedsYou, phone answer sent as is, hand back, goodbye ends, stop during the wait sends nothing).
- #113 adapters: `src/ui/convo/{common,whatsapp,telegram,instagram,messenger}.js` written from the apps' known page structure, NOT yet checked against a signed-in account. Next: the owner signs in (WhatsApp first) and Teko's selectors are checked on their page; message text is never logged.
- 2026-12-03 first live takeover on the owner's Instagram (0.32.0 test build): a message from their second account was spotted as unread, the Knock card and the phone asked, the owner said yes 5 s later, Teko opened the chat and answered as them, and read its own message back as theirs. Found: the note lost its line break (Instagram drops it: now a space), the first reply was slow (pacing is now 2.5-9 s counted from when the message was seen, the AI's time included, and every send logs its timing). Sending from the owner's account was only ever done by Teko after the owner's yes.
- 0.32.3 (owner: "reply immediately", "let me write the reply", "no need to open Instagram"): no pacing any more; the reply is sent the moment its JSON string closes in the AI stream (`convo::reply_ready`), before the rest of the answer. Watching tick 500 ms, holding 250 ms, a wake flag skips the wait when there is something to send, the AI connection is kept warm every 45 s, and opening a chat waits for its name and messages instead of 900 ms. The person can type the reply on the Knock card (`convo_reply`; the card takes the keyboard only after a click on the box, `convo_focus`) or answer Teko's Telegram notification with the words: Teko sends them from the hidden window, then lets go of a chat it did not hold (`Phase::Once`). AI replies stay bounded by the model (1-3 s measured).
- 0.32.4-0.32.6: Instagram window kept off screen and out of the taskbar; knock cards close; a given chat is held for the whole conversation; WhatsApp mine by side (live ids lost the true_ mark); send types then presses until the box is empty, in all 4 adapters.
- 2026-12-04 #113 adapter fixtures: `tests/ui/convo/{whatsapp,telegram,messenger,instagram}.html`, reduced copies of each app's page, and `tests/ui/test_convo_adapters.py` (5 tests: signed in, unread, chats, current, lines, type + press). Instagram and WhatsApp were also checked on the owner's signed-in pages; Telegram and Messenger only on these fixtures (live rows open).
- 2026-12-04 #116 handover trigger (0.33.0): `Step::TakeOver` in the voice command (`take_over` declaration: app, contact, goal; risk Ask), Ask Free hands it there; `convo::take_over` starts the app, lists its chats (`__teko.chats()`), `teko_core::convo::find_chat` matches the spoken name (exact, else every word a prefix; several give "Which one"), holds the chat Active with the goal.
