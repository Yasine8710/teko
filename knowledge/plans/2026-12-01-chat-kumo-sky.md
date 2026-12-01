# Chat: Kumo Sky (0.21.0)

Owner asked for a redesign of the Alt+Q chat that is dynamic, clear and professional, and that sends photos, files and voice messages. Round 1 previews (Studio, Pocket, Spotlight) were rejected; from round 2 the owner picked E, Kumo Sky.

## Design
- Window fixed at 760x700, transparent, not resizable or draggable, centred again on every open (owner asked for a fixed, wider window in the middle of the screen). The mascot sits in the header beside the close button (`#avatar`, moods idle/listening/thinking/happy/oops). The SVG comes from `chat_mascot`, so it is the mascot chosen in Settings.
- Sky gradient card, clay bubbles, photos as polaroids (2 or fewer) or a 3-column grid. Files are cards with a coloured type badge. Voice notes are pills with play, level bars and length, plus a "What you said" transcript.
- Chats live in a drawer (clock button): new chat, search, list, this chat's model, rename, delete, wipe.
- One round button: mic when the box is empty, send when there is something to send, stop while the answer streams. While recording, send sends the note.

## Data
- `AttachmentIn` kinds: image, text, pdf (base64, 10 MB), voice (`data` = transcript, `dur_ms`, `wave` <= 64 bars). Stored descriptors never keep image, PDF or audio bytes. Voice keeps its transcript, so later turns and the history still have the words.
- PDFs: `teko_ai::Part::Document`. Gemini `inline_data`, Claude `document`, OpenAI chat `file` with a data URL. Ollama returns a plain error.
- Office: `chat_read_file(name, data)` -> `teko_core::office::extract` (docx paragraphs, pptx slides in number order, xlsx shared and inline strings and numbers as tab-separated rows), cut to 200 KB. Errors: too_big, empty_file, unreadable.
- Voice: `chat_rec_start` (Gemini only, as for hold-to-talk; mic errors reuse `voice::mic_notice` codes), `chat://level` events about 20 per second, `chat_rec_stop` -> `voice::transcribe` -> `{transcript, dur_ms, audio}`, and `chat_rec_cancel`. CSP gained `media-src 'self' blob:` for playback.

## Not done
- Audio is not stored: an old voice note cannot be played again (its words are kept).
- Voice notes need Gemini. Other providers get "Voice needs Gemini".
