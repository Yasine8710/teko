# Conversations follow-ups #141-#151 (2026-12-04)

Owner asked for more ideas on conversation takeover, then: "don't do 12 (SMS, Signal, Discord) and do all the others". Filed as #141-#151, built one by one like #119-#130.

## #141 Live check of Telegram and Messenger
- Telegram and Messenger are off and signed out in Teko on the owner's PC (2026-12-04), so their adapters were only checked on fixtures. Needs the owner to turn them on in Settings > Conversations and sign in; then the read-only CDP probe (`TEKO_CONVO_DEBUG_PORT`) checks signedIn, chats, unread, current, lines, and the fixtures follow what differs.

## #142 Broken adapter detection (0.44.0)
- Every look records a read per app (`convo::Health`): ok, or failed (an adapter error, or a signed-in page with no chat list). Failing for 60 s in a row (a page loading or a short network cut does not count) pauses that app: a notification and a phone message say the app changed and Teko stopped answering there. The next good read resumes it and says so.
- Limit: an adapter whose `signedIn()` breaks and says "signed out" looks signed out, not broken.

## #143 Pace: messages per app and hour (0.45.0)
- At most 20 messages an hour on Instagram and Messenger (strict about automation), 40 on WhatsApp and Telegram, counted over the last hour per app (`Engine.sent_at`).
- At the cap, held chats in that app wait (no AI call, nothing sent) until the hour frees room; the phone is told once an hour. Words the person typed on the card or the phone still go.

## #144 /stop from the phone (0.46.0)
- "/stop" sent to the Telegram bot (any case, or "/stop@<bot>") lets go of every chat Teko holds, the same as Stop on the pill, and the phone answers how many. Chats still asking keep asking. Any other words keep their old meaning (a reply to a held chat, or an order).

## #145 Draft mode (0.47.0)
- Settings > Conversations: "Ask before each reply" (every chat) and the rule kind "Draft first" per person. A person has one rule: adding one replaces the others; "never" wins in the saved file.
- Teko writes the reply but does not send it: the phone shows it with a Send button (or reply to that message with other words), the card shows it in its reply box to send as is or change.
- Limit: a draft is not rewritten when more messages come before Send; the person sees the chat and can type their own words.

## #146 Log of what Teko said (0.48.0)
- Each conversation Teko let go of after sending at least one message is logged on the PC (`conversations.json` next to the settings): who, app, when, the summary (the AI's, "You wrote in the chat yourself." or "You stopped Teko.") and every message Teko sent. Newest first, at most 200.
- Settings > Conversations > "What Teko said for you": one row each, the messages behind a disclosure, Delete per row and Delete all.
- Also fixed: the "A rule for one person" row squeezed its help to one word a line; it now wraps its controls under the label.

## #147 A writing style per person (0.49.0)
- Settings > Conversations > "A style for one person": app, name, style ("warm, short, Darija"). In that chat the contact's style replaces the global one; other chats keep the global one. One style per contact (adding again replaces it), at most 100.

## #148 Memory of past conversations (0.50.0)
- No new store: the #146 log is the memory. Before each AI turn Teko adds the last 3 conversations with the same contact (same app and name): when, the summary and the last 4 messages it sent, with the order to stay consistent and not contradict them.
- Deletable where the log is: Settings > Conversations > "What Teko said for you" says so; a deleted row is forgotten.

## #149 Calendar check (0.51.0)
- Windows has no calendar API for an unpackaged app, so the person pastes their calendar's private iCal address (Google: Secret address in iCal format; Outlook: Publish calendar). Kept in Credential Manager like the bot token; checked once on Link.
- Only start and end times are parsed; titles, places and attendees never reach the AI. Free ("transparent") events such as holidays and cancelled ones are skipped. Repeats: daily, weekly with days, monthly, yearly, with count, until and excluded dates.
- The AI gets the next 7 days of busy times and the rule: answer "are you free" from it, never accept or confirm (holding reply + ask_person).
- Limits: a TZID time is read as local time (fine when the calendar and the PC share a zone); a moved single occurrence of a repeating event keeps its old time.

## #150 Voice notes and photos (0.52.0)
- Each adapter marks messages holding a voice note or a photo (an image drawn 80 px wide or more; avatars and emoji are smaller). The page reads them itself: a voice note is played just long enough for the app to load it, then decoded and resampled to 16 kHz mono WAV (works for Gemini, OpenAI-style and the local engine alike); a photo is scaled to 1024 px JPEG. Rust starts the read and polls for it (ExecuteScript can't wait for a promise), up to 25 s.
- Before the AI answers, the newest 3 unread media messages are understood once each: voice through the same transcription as the voice command, photos described by the AI. The AI sees "[voice note] <words>" or "[photo: <description>] <caption>"; when that fails, "[a voice note Teko could not hear]" so it can say so instead of ignoring it.
- Settings > Conversations > "Understand voice notes and photos" (on): the AI provider sees them.
- Limits: the voice selectors are guesses until checked on signed-in pages (#141); playing a voice note may show the sender it was played; images on another domain (Instagram CDN) may refuse to be read and count as not seen.

## #151 Groups only when mentioned (0.53.0)
- Adapters mark a group row and whether the preview or a badge says the person was mentioned or replied to. Telegram's groups are known for sure (negative chat ids); WhatsApp, Messenger and Instagram use selector guesses to confirm on signed-in pages.
- A group never gets a knock and quiet hours never open one. Only a group set to "Always answer" (by name, in "A rule for one person") is answered, and only for a mention or reply: Teko answers what was asked of the person in one message, then lets go and logs it.
- Fail-safe: a group the adapter can't recognise looks like a person's chat, so the knock still asks first; a person's chat is never silenced by mistake. Risk to check live: a group set to "Always answer" whose group mark is missed would be answered for every message.
