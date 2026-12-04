//! Meeting notes: Teko records a call in one-minute pieces (your microphone and what the PC
//! plays, apart), writes each piece down, and at the end turns the transcript into a summary
//! and action items saved as a chat.

/// One minute of a meeting, written down. Empty when nobody spoke.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    /// Minutes since the start.
    pub minute: u32,
    pub you: String,
    pub others: String,
}

/// A meeting stops by itself after this long (a forgotten Stop must not record all day).
pub const MAX_MINUTES: u32 = 180;
/// A piece quieter than this (peak, 0..1) is not sent to be written down.
pub const QUIET_PEAK: f32 = 0.02;

/// What the transcription model is told for each piece.
pub const HEAR: &str = "Write down exactly what is said in this recording of a meeting, in the language spoken. \
Plain text only, no timestamps, no speaker names, no comments. If nobody speaks, answer with nothing.";

/// What the AI is told to make of the whole transcript.
pub const NOTES: &str = "You turn a meeting transcript into notes for the person who recorded it. \
\"You\" lines are what they said, \"Others\" lines what the other people in the call said. \
Write in the meeting's language, in markdown: a one-line title starting with \"# \", then \"## Summary\" (3-6 short bullets), \
\"## Decisions\" (bullets, or \"None\"), and \"## Action items\" (bullets \"- [ ] who: what (when, if said)\", or \"None\"). \
Use only what the transcript says; never invent names, dates or numbers.";

/// The transcript for the notes, a block per minute that had words.
pub fn transcript(pieces: &[Piece]) -> String {
    let mut out = String::new();
    for p in pieces {
        for (who, words) in [("Others", &p.others), ("You", &p.you)] {
            let w = words.trim();
            if !w.is_empty() {
                out.push_str(&format!(
                    "[{:02}:{:02}] {who}: {w}\n",
                    p.minute / 60,
                    p.minute % 60
                ));
            }
        }
    }
    out
}

/// The phone gets two lines: the title and the first summary bullet.
pub fn short(notes: &str) -> String {
    notes
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '-', '*', ' ']).trim())
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("summary"))
        .take(2)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The chat's name: the notes' own title, else "Meeting notes".
pub fn title(notes: &str) -> String {
    notes
        .lines()
        .find_map(|l| l.trim().strip_prefix("# "))
        .map(|t| t.trim().chars().take(80).collect::<String>())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Meeting notes".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transcript_keeps_who_said_what_per_minute() {
        let p = |minute, you: &str, others: &str| Piece {
            minute,
            you: you.into(),
            others: others.into(),
        };
        let t = transcript(&[
            p(0, "hi all", "hello"),
            p(1, "", ""),
            p(75, " ok, I'll send it ", ""),
        ]);
        assert_eq!(
            t,
            "[00:00] Others: hello\n[00:00] You: hi all\n[01:15] You: ok, I'll send it\n"
        );
        assert_eq!(transcript(&[]), "");
    }

    #[test]
    fn notes_give_a_title_and_a_short_version() {
        let notes = "# Budget call\n\n## Summary\n- Q3 spend is on track\n- Hiring paused\n## Action items\n- [ ] Sam: send the sheet";
        assert_eq!(title(notes), "Budget call");
        assert_eq!(short(notes), "Budget call\nQ3 spend is on track");
        assert_eq!(title("no heading here"), "Meeting notes");
    }
}
