//! Read-along and live dictation, the pure parts.
//!
//! Read-along: the text being read is cut into words, and the voice's position (a time from a
//! Windows voice's word marks, or samples played from a streamed provider voice) names the word
//! being spoken, so the card can move Kumo over it.
//!
//! Live dictation: transcripts of the recording so far arrive every half second. A word is typed
//! into the person's app only once two answers in a row agree on it and it is not one of the
//! newest words, which may still change ("Monday, no wait, Tuesday"). The rest waits on the card.
//! When the person stops, the transcript of the whole recording is compared with what was typed.

use crate::dock::Rect;
use crate::spoken::fold;
use serde::Serialize;

/// One word of the text being read. `start` and `end` count UTF-16 units, like Windows voices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Word {
    pub text: String,
    #[serde(skip)]
    pub start: usize,
    #[serde(skip)]
    pub end: usize,
}

/// The words of `text`, split at whitespace.
pub fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let (mut at, mut cur, mut start) = (0usize, String::new(), 0usize);
    for c in text.chars() {
        if c.is_whitespace() {
            if !cur.is_empty() {
                out.push(Word {
                    text: std::mem::take(&mut cur),
                    start,
                    end: at,
                });
            }
        } else {
            if cur.is_empty() {
                start = at;
            }
            cur.push(c);
        }
        at += c.len_utf16();
    }
    if !cur.is_empty() {
        out.push(Word {
            text: cur,
            start,
            end: at,
        });
    }
    out
}

/// The word that holds (or last started before) the UTF-16 position `at`.
pub fn word_at(words: &[Word], at: usize) -> Option<usize> {
    if words.is_empty() {
        return None;
    }
    Some(words.iter().rposition(|w| w.start <= at).unwrap_or(0))
}

/// A Windows voice's word marks turned into (milliseconds, word index), in time order.
pub fn marks(words: &[Word], cues: &[(u64, usize)]) -> Vec<(u64, usize)> {
    let mut out: Vec<(u64, usize)> = cues
        .iter()
        .filter_map(|&(ms, at)| word_at(words, at).map(|i| (ms, i)))
        .collect();
    out.sort_by_key(|m| m.0);
    out
}

/// The word being spoken at `ms` from the marks, None before the first one.
pub fn at_ms(marks: &[(u64, usize)], ms: u64) -> Option<usize> {
    marks.iter().take_while(|m| m.0 <= ms).last().map(|m| m.1)
}

/// About how many samples a voice needs per character, before the real length is known.
/// 24 kHz at about 14 characters a second.
pub const SAMPLES_PER_CHAR: f64 = 24_000.0 / 14.0;

struct Piece {
    /// The words this piece says, as indices into the text's words.
    first: usize,
    /// Running weight at the end of each word (characters, plus a pause after punctuation).
    weights: Vec<f64>,
    chars: usize,
    samples: u64,
    done: bool,
}

/// Where a streamed provider voice is in the text. A provider sends no word times, so a word's
/// share of a piece's audio is its share of the piece's letters, with a pause after punctuation.
/// A piece still arriving is assumed to last at least `chars * per_char` samples.
pub struct Streamed {
    pieces: Vec<Piece>,
    per_char: f64,
}

fn weight(w: &str) -> f64 {
    let pause = match w.chars().last() {
        Some('.' | '!' | '?' | '\u{61f}' | '\u{2026}' | ':' | ';') => 4.0,
        Some(',' | '\u{60c}') => 2.0,
        _ => 0.0,
    };
    w.chars().count() as f64 + 1.0 + pause
}

impl Streamed {
    /// `pieces` are the parts the voice is asked for, in order, each a piece of `text`.
    pub fn new(text: &str, all: &[Word], pieces: &[String], per_char: f64) -> Streamed {
        let mut out = Vec::new();
        let mut from = 0usize; // byte index in text
        for p in pieces {
            let (s, e) = match text[from..].find(p.as_str()) {
                Some(i) => (from + i, from + i + p.len()),
                None => (from, (from + p.len()).min(text.len())),
            };
            from = e;
            let u = |b: usize| text[..b].encode_utf16().count();
            let (us, ue) = (u(s), u(e));
            let mine: Vec<usize> = (0..all.len())
                .filter(|&i| all[i].start >= us && all[i].start < ue)
                .collect();
            let mut acc = 0.0;
            let weights = mine
                .iter()
                .map(|&i| {
                    acc += weight(&all[i].text);
                    acc
                })
                .collect();
            out.push(Piece {
                first: mine.first().copied().unwrap_or(0),
                weights,
                chars: p.chars().count(),
                samples: 0,
                done: false,
            });
        }
        Streamed {
            pieces: out,
            per_char,
        }
    }

    /// More audio of piece `i` was queued.
    pub fn wrote(&mut self, i: usize, samples: u64) {
        if let Some(p) = self.pieces.get_mut(i) {
            p.samples += samples;
        }
    }

    /// Piece `i` has all its audio: its length is now exact.
    pub fn ended(&mut self, i: usize) {
        if let Some(p) = self.pieces.get_mut(i) {
            p.done = true;
        }
    }

    /// The first word of piece `i` (where a Windows voice takes over after a failure).
    pub fn first_word(&self, i: usize) -> usize {
        self.pieces.get(i).map_or(0, |p| p.first)
    }

    /// The word being spoken once `played` samples have played.
    pub fn word_at(&self, played: u64) -> Option<usize> {
        let mut acc = 0.0;
        let played = played as f64;
        let mut last = None;
        for p in self.pieces.iter().filter(|p| !p.weights.is_empty()) {
            let est = p.chars as f64 * self.per_char;
            let len = if p.done {
                p.samples as f64
            } else {
                (p.samples as f64).max(est)
            };
            let total = *p.weights.last().unwrap_or(&1.0);
            if played < acc + len {
                let at = (played - acc) / len.max(1.0) * total;
                let k = p
                    .weights
                    .iter()
                    .position(|&w| at < w)
                    .unwrap_or(p.weights.len() - 1);
                return Some(p.first + k);
            }
            acc += len;
            last = Some(p.first + p.weights.len() - 1);
        }
        last
    }
}

/// Where a card of `size` goes beside Kumo: to its right, else its left, top edges level, always
/// inside the work area.
pub fn card_beside(kumo: Rect, size: (i32, i32), gap: i32, work: Rect) -> (i32, i32) {
    let (w, h) = size;
    let x = if kumo.right + gap + w <= work.right {
        kumo.right + gap
    } else {
        kumo.left - gap - w
    };
    let x = x.min(work.right - w).max(work.left);
    let y = (kumo.top - 8).min(work.bottom - h).max(work.top);
    (x, y)
}

/// Words held back from typing: the newest ones may still change.
pub const HOLD: usize = 2;

/// What to do after one live transcript.
#[derive(Debug, PartialEq, Eq)]
pub struct Heard {
    /// Erase this many characters before the cursor first: typed words two answers now replace.
    pub erase: usize,
    /// Then type this (it starts with a space when words were typed before).
    pub type_now: String,
    /// Words not sure yet, shown on the card.
    pub waiting: String,
}

/// What to do once the whole recording is written down: erase `erase` characters before the
/// cursor, then type `add`. When erasing is not safe (the person clicked or typed meanwhile),
/// type only `tail`: the words past the ones already typed.
#[derive(Debug, PartialEq, Eq)]
pub struct Fix {
    pub erase: usize,
    pub add: String,
    pub tail: String,
}

/// The live dictation of one recording.
#[derive(Default)]
pub struct Live {
    typed: Vec<String>,
    prev: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    fold(a).trim() == fold(b).trim()
}

fn joined(words: &[String], after_typed: bool) -> String {
    if words.is_empty() {
        return String::new();
    }
    let s = words.join(" ");
    if after_typed {
        format!(" {s}")
    } else {
        s
    }
}

impl Live {
    pub fn new() -> Live {
        Live::default()
    }

    /// What has been typed so far.
    pub fn typed(&self) -> String {
        self.typed.join(" ")
    }

    /// A transcript of the recording so far (already cleaned). The words two answers agree on,
    /// minus the newest `HOLD`, are typed; the rest waits. A typed word that two answers in a row
    /// replace with the same other word ("Monday" -> "Tuesday") is erased, with what followed it.
    pub fn heard(&mut self, transcript: &str) -> Heard {
        let cur: Vec<String> = transcript.split_whitespace().map(str::to_string).collect();
        let agree = cur
            .iter()
            .zip(&self.prev)
            .take_while(|(a, b)| same(a, b))
            .count();
        let k = self
            .typed
            .iter()
            .zip(&cur)
            .take_while(|(a, b)| same(a, b))
            .count();
        let mut erase = 0;
        // A shorter answer alone erases nothing: the last check settles it.
        if k < self.typed.len() && agree > k {
            let before = self.typed().chars().count();
            self.typed.truncate(k);
            erase = before - self.typed().chars().count();
        }
        let sure = agree.min(cur.len().saturating_sub(HOLD));
        let n = self.typed.len();
        let new: Vec<String> = if sure > n {
            cur[n..sure].to_vec()
        } else {
            Vec::new()
        };
        let type_now = joined(&new, n > 0);
        self.typed.extend(new);
        // Shown from the first word the app does not hold yet (a replaced word shows its new form).
        let shown = self
            .typed
            .iter()
            .zip(&cur)
            .take_while(|(a, b)| same(a, b))
            .count();
        let waiting = cur.get(shown..).unwrap_or(&[]).join(" ");
        self.prev = cur;
        Heard {
            erase,
            type_now,
            waiting,
        }
    }

    /// The transcript of the whole recording (cleaned): what to erase and type so the app holds
    /// exactly that. Typed words that match stay; from the first difference on, the rest is
    /// replaced.
    pub fn finish(&mut self, full: &str) -> Fix {
        let fin: Vec<String> = full.split_whitespace().map(str::to_string).collect();
        let keep = self
            .typed
            .iter()
            .zip(&fin)
            .take_while(|(a, b)| a == b)
            .count();
        let typed_chars = self.typed().chars().count();
        let kept_chars = self.typed[..keep].join(" ").chars().count();
        let erase = typed_chars - kept_chars;
        let add = joined(&fin[keep..], keep > 0);
        let n = self.typed.len();
        let tail = joined(fin.get(n..).unwrap_or(&[]), n > 0);
        self.typed = fin;
        Fix { erase, add, tail }
    }
}

/// A live request's audio grows to about this long, then its words are sealed and the next
/// requests start after them: every request stays small however long the dictation runs.
pub const SEAL_SECS: usize = 20;
/// Each window also takes this much audio before the sealed words end, so a word cut at the seal
/// is heard whole again.
pub const OVERLAP_SECS: usize = 2;
/// Window words that may be a cut word heard as noise, before the repeated sealed words.
const SKIP: usize = 3;
/// The overlap holds at most this many words (2 s of very fast speech): a longer match is a
/// phrase said twice, not the overlap.
const OVERLAP_WORDS: usize = 12;

/// The live dictation's sliding window: live requests send only the audio from a little before
/// the sealed words end, and the sealed words are kept here, so each answer still gives the
/// transcript of the whole recording so far.
pub struct Window {
    base: usize,
    sealed: Vec<String>,
    seal: usize,
    overlap: usize,
}

/// Where a window's transcript joins the sealed words: (sealed words kept, first new window
/// word). The window repeats the sealed tail, so the longest run of window words (starting at one
/// of its first few) that equals sealed words ending at the last one, or at one of the `HOLD`
/// before it (a cut word the window hears whole), is the overlap. A single shared word counts only
/// at both edges; without an overlap every window word is new.
fn stitch(sealed: &[String], heard: &[String]) -> (usize, usize) {
    let f = |w: &[String]| {
        w.iter()
            .map(|x| fold(x).trim().to_string())
            .collect::<Vec<_>>()
    };
    let (s, h) = (f(sealed), f(heard));
    let mut best = (s.len(), 0, 0);
    for i in 0..=SKIP.min(h.len()) {
        for end in (s.len().saturating_sub(HOLD)..=s.len()).rev() {
            let m = (1..=end.min(h.len() - i).min(OVERLAP_WORDS))
                .rev()
                .find(|&m| h[i..i + m] == s[end - m..end])
                .unwrap_or(0);
            let need = if i == 0 && end == s.len() { 1 } else { 2 };
            if m >= need && m > best.2 {
                best = (end, i + m, m);
            }
        }
    }
    (best.0, best.1)
}

impl Window {
    /// `rate` is the recording's samples per second.
    pub fn new(rate: usize) -> Window {
        Window {
            base: 0,
            sealed: Vec::new(),
            seal: SEAL_SECS * rate,
            overlap: OVERLAP_SECS * rate,
        }
    }

    /// Where the sealed words end (in samples): an answer names it to show it is current.
    pub fn base(&self) -> usize {
        self.base
    }

    /// Where the next request's audio starts.
    pub fn start(&self) -> usize {
        self.base.saturating_sub(self.overlap)
    }

    /// The (cleaned) transcript of the audio from `start()` to `upto`, asked when the window was at
    /// `base`: the transcript of the whole recording so far, or None when the window has moved
    /// since (the answer is late). A long window is sealed here.
    pub fn answer(&mut self, base: usize, upto: usize, transcript: &str) -> Option<String> {
        if base != self.base {
            return None;
        }
        let heard: Vec<String> = transcript.split_whitespace().map(str::to_string).collect();
        let (keep, from) = stitch(&self.sealed, &heard);
        let mut all = self.sealed[..keep].to_vec();
        all.extend_from_slice(&heard[from..]);
        let full = all.join(" ");
        if upto >= self.base + self.seal {
            self.sealed = all;
            self.base = upto;
        }
        Some(full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_keep_utf16_places() {
        let w = words("  Hi  café 😀ok\tend");
        let t: Vec<_> = w
            .iter()
            .map(|w| (w.text.as_str(), w.start, w.end))
            .collect();
        assert_eq!(
            t,
            vec![
                ("Hi", 2, 4),
                ("café", 6, 10),
                ("😀ok", 11, 15),
                ("end", 16, 19)
            ]
        );
        assert!(words(" \n ").is_empty());
    }

    #[test]
    fn a_position_names_the_word_it_falls_in() {
        let w = words("one two three");
        assert_eq!(word_at(&w, 0), Some(0));
        assert_eq!(word_at(&w, 3), Some(0)); // the space after "one"
        assert_eq!(word_at(&w, 4), Some(1));
        assert_eq!(word_at(&w, 99), Some(2));
        assert_eq!(word_at(&[], 0), None);
    }

    #[test]
    fn windows_marks_follow_time() {
        let w = words("Press Esc to stop.");
        let m = marks(&w, &[(400, 6), (0, 0), (700, 10), (900, 13)]);
        assert_eq!(m, vec![(0, 0), (400, 1), (700, 2), (900, 3)]);
        assert_eq!(at_ms(&m, 0), Some(0));
        assert_eq!(at_ms(&m, 450), Some(1));
        assert_eq!(at_ms(&m, 5000), Some(3));
        assert_eq!(at_ms(&[(100, 0)], 50), None);
    }

    #[test]
    fn a_streamed_voice_moves_through_the_words_in_order() {
        let text = "Hello there. Second part here.";
        let all = words(text);
        let pieces = vec!["Hello there.".to_string(), "Second part here.".to_string()];
        let mut s = Streamed::new(text, &all, &pieces, 100.0);
        // Piece 0 fully arrived: 1200 samples. Piece 1 still unknown: 17 chars * 100.
        s.wrote(0, 1200);
        s.ended(0);
        assert_eq!(s.word_at(0), Some(0));
        assert_eq!(s.word_at(1199), Some(1));
        assert_eq!(s.word_at(1200), Some(2)); // first word of the second piece
        let mut last = 0;
        for played in (0..4000).step_by(50) {
            let w = s.word_at(played).unwrap();
            assert!(w >= last, "went back at {played}");
            last = w;
        }
        assert_eq!(last, 4);
        assert_eq!(s.first_word(1), 2);
    }

    #[test]
    fn a_long_word_gets_more_time_than_a_short_one() {
        let text = "a extraordinarily";
        let all = words(text);
        let mut s = Streamed::new(text, &all, &[text.to_string()], 1.0);
        s.wrote(0, 1000);
        s.ended(0);
        // "a" weighs 2 of 18: it is over before 12% of the audio.
        assert_eq!(s.word_at(50), Some(0));
        assert_eq!(s.word_at(150), Some(1));
    }

    #[test]
    fn the_card_sits_right_of_kumo_or_left_when_no_room() {
        let work = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let kumo = Rect {
            left: 500,
            top: 300,
            right: 580,
            bottom: 380,
        };
        assert_eq!(card_beside(kumo, (400, 200), 10, work), (590, 292));
        let edge = Rect {
            left: 1700,
            top: 950,
            right: 1780,
            bottom: 1030,
        };
        assert_eq!(card_beside(edge, (400, 200), 10, work), (1290, 840));
    }

    #[test]
    fn only_words_two_answers_agree_on_are_typed() {
        let mut l = Live::new();
        let h = l.heard("Hi Sami can");
        assert_eq!(h.type_now, "", "the first answer alone types nothing");
        assert_eq!(h.waiting, "Hi Sami can");
        let h = l.heard("Hi Sami, can we meet");
        assert_eq!(h.type_now, "Hi Sami, can");
        assert_eq!(h.waiting, "we meet");
        let h = l.heard("Hi Sami, can we meet on");
        assert_eq!(h.type_now, " we");
        assert_eq!(h.waiting, "meet on");
        assert_eq!(h.erase, 0);
    }

    #[test]
    fn a_late_correction_erases_the_typed_word_once_two_answers_agree() {
        let mut l = Live::new();
        l.heard("can we meet on Monday no");
        l.heard("can we meet on Monday no wait");
        assert_eq!(l.typed(), "can we meet on Monday");
        let h = l.heard("can we meet on Tuesday");
        assert_eq!(h.erase, 0, "one answer is not enough");
        assert_eq!(h.waiting, "Tuesday");
        let h = l.heard("can we meet on Tuesday at three");
        assert_eq!(h.erase, " Monday".len());
        assert_eq!(h.type_now, " Tuesday");
        assert_eq!(l.typed(), "can we meet on Tuesday");
    }

    #[test]
    fn a_self_correction_in_the_newest_words_is_never_typed() {
        let mut l = Live::new();
        l.heard("we meet on Monday");
        l.heard("we meet on Monday no");
        assert_eq!(l.typed(), "we meet on", "Monday is still held");
        let h = l.heard("we meet on Tuesday");
        assert_eq!(h.waiting, "Tuesday");
        let h = l.heard("we meet on Tuesday at three");
        assert_eq!((h.erase, h.type_now.as_str()), (0, " Tuesday"));
        assert!(!l.typed().contains("Monday"));
    }

    #[test]
    fn a_shorter_answer_types_nothing_and_waits_for_nothing() {
        let mut l = Live::new();
        l.heard("one two three four");
        l.heard("one two three four five");
        assert_eq!(l.typed(), "one two three");
        let h = l.heard("one two");
        assert_eq!(
            h,
            Heard {
                erase: 0,
                type_now: String::new(),
                waiting: String::new()
            }
        );
    }

    #[test]
    fn the_last_check_appends_or_replaces_from_the_first_difference() {
        let mut l = Live::new();
        l.heard("Hi Sammy, can we meet");
        l.heard("Hi Sammy, can we meet on");
        assert_eq!(l.typed(), "Hi Sammy, can we");
        let f = l.finish("Hi Sami, can we meet on Tuesday.");
        assert_eq!(f.erase, 14);
        assert_eq!(f.add, " Sami, can we meet on Tuesday.");
        assert_eq!(f.tail, " meet on Tuesday.");
        assert_eq!(l.typed(), "Hi Sami, can we meet on Tuesday.");

        let mut l = Live::new();
        l.heard("all good here");
        l.heard("all good here now");
        let f = l.finish("all good here now.");
        assert_eq!(
            (f.erase, f.add.as_str(), f.tail.as_str()),
            (0, " here now.", " here now.")
        );

        let mut l = Live::new();
        let f = l.finish("Only at the end.");
        assert_eq!(
            (f.erase, f.add.as_str(), f.tail.as_str()),
            (0, "Only at the end.", "Only at the end.")
        );
        let mut l = Live::new();
        assert_eq!(
            l.finish(""),
            Fix {
                erase: 0,
                add: String::new(),
                tail: String::new()
            }
        );
    }

    /// Words fully inside the audio [start, end) of a script where word k is said from k*0.4 s to
    /// k*0.4+0.3 s; a word cut at the start comes back garbled, one cut at the end is left out
    /// (as the live prompt asks).
    fn heard_between(script: &[String], rate: usize, start: usize, end: usize) -> String {
        let span = |k: usize| (k * rate * 2 / 5, k * rate * 2 / 5 + rate * 3 / 10);
        let mut out = Vec::new();
        for (k, w) in script.iter().enumerate() {
            let (a, b) = span(k);
            if b <= end && a >= start {
                out.push(w.clone());
            } else if a < start && b > start && b <= end {
                out.push("mmf".to_string());
            }
        }
        out.join(" ")
    }

    #[test]
    fn a_window_repeats_the_sealed_tail_and_only_new_words_are_added() {
        let w = |s: &str| s.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let sealed = w("so we meet on Tuesday at three");
        // A garbled first word (cut in the middle), then the overlap, then new words.
        assert_eq!(
            stitch(&sealed, &w("ee Tuesday at three and then lunch")),
            (7, 4)
        );
        // The sealed answer's last word was a cut one: the window's form replaces it.
        assert_eq!(
            stitch(&w("so we meet on Tues"), &w("meet on Tuesday at three")),
            (4, 2)
        );
        // No overlap found (it was quiet): every word is new.
        assert_eq!(stitch(&sealed, &w("Next point")), (7, 0));
        // One shared word further in is not proof of an overlap.
        assert_eq!(stitch(&w("we went to the"), &w("I saw the cat")), (4, 0));
    }

    #[test]
    fn a_window_answer_gives_the_whole_transcript_and_seals_long_windows() {
        let rate = 10;
        let mut win = Window::new(rate);
        assert_eq!((win.base(), win.start()), (0, 0));
        assert_eq!(
            win.answer(0, 5 * rate, "Hello there"),
            Some("Hello there".into())
        );
        assert_eq!(win.base(), 0, "a short window is not sealed");
        let upto = SEAL_SECS * rate;
        assert_eq!(
            win.answer(0, upto, "Hello there, how are you"),
            Some("Hello there, how are you".into())
        );
        assert_eq!(win.base(), upto, "a long window is sealed");
        assert_eq!(win.start(), upto - OVERLAP_SECS * rate);
        assert_eq!(
            win.answer(0, upto + 9, "late"),
            None,
            "asked before the seal: dropped"
        );
        assert_eq!(
            win.answer(upto, upto + 30, "are you doing today"),
            Some("Hello there, how are you doing today".into())
        );
    }

    #[test]
    fn five_minutes_of_dictation_keep_typing_words_to_the_end() {
        let rate = 16_000;
        let vocab = "so the plan for today is that we finish the report then call Sami about \
            the budget and maybe book a room for Friday because everyone is free"
            .split_whitespace()
            .collect::<Vec<_>>();
        let secs = 330; // five and a half minutes
        let n = secs * 5 / 2;
        let script: Vec<String> = (0..n).map(|k| vocab[k % vocab.len()].to_string()).collect();
        let (tick, every, latency) = (rate / 20, rate * 9 / 10, rate); // 50 ms, 0.9 s, 1 s
        let mut win = Window::new(rate);
        let mut live = Live::new();
        let mut asked: Vec<(usize, usize, usize, usize)> = Vec::new(); // (due, base, start, upto)
        let (mut sent, mut shown, mut longest) = (0usize, 0usize, 0usize);
        let mut typed_at = Vec::new();
        let mut now = 0;
        while now < secs * rate {
            now += tick;
            while asked.first().is_some_and(|a| a.0 <= now) {
                let (_, base, start, upto) = asked.remove(0);
                if upto < shown {
                    continue;
                }
                shown = upto;
                if let Some(full) =
                    win.answer(base, upto, &heard_between(&script, rate, start, upto))
                {
                    live.heard(&full);
                }
            }
            if now >= sent.max(every) + every && asked.len() < 2 {
                sent = now;
                longest = longest.max(now - win.start());
                asked.push((now + latency, win.base(), win.start(), now));
            }
            if now % (30 * rate) == 0 {
                typed_at.push(live.typed().split_whitespace().count());
            }
        }
        let typed: Vec<String> = live
            .typed()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        assert_eq!(
            typed[..],
            script[..typed.len()],
            "every word once, in order"
        );
        assert!(typed.len() + 12 >= n, "typed {} of {n} words", typed.len());
        assert!(
            typed_at.windows(2).all(|w| w[1] > w[0] + 50),
            "words keep coming every 30 s: {typed_at:?}"
        );
        assert!(
            longest <= (SEAL_SECS + OVERLAP_SECS + 3) * rate,
            "each request stays short: {} s",
            longest / rate
        );
    }
}
