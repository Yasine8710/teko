//! Byte-range planner: which parts are left, and how a finished connection takes half of the biggest one.

use serde::{Deserialize, Serialize};

/// A part smaller than twice this is not split any more.
pub const MIN_SPLIT: u64 = 256 * 1024;

/// A range `[start, end)` still to download.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seg {
    pub start: u64,
    pub end: u64,
}

struct Slot {
    pos: u64,
    end: u64,
    claimed: bool,
}

pub struct Plan {
    slots: Vec<Slot>,
}

impl Plan {
    /// Splits `total` bytes into `parts` equal parts.
    pub fn new(total: u64, parts: u32) -> Plan {
        let parts = u64::from(parts.max(1)).min((total / MIN_SPLIT).max(1));
        let size = total.div_ceil(parts);
        let mut remaining = Vec::new();
        let mut at = 0;
        while at < total {
            let end = (at + size).min(total);
            remaining.push(Seg { start: at, end });
            at = end;
        }
        Plan::from_remaining(&remaining)
    }

    pub fn from_remaining(segs: &[Seg]) -> Plan {
        let slots = segs
            .iter()
            .filter(|s| s.start < s.end)
            .map(|s| Slot {
                pos: s.start,
                end: s.end,
                claimed: false,
            })
            .collect();
        Plan { slots }
    }

    /// Next part for a free connection: an unclaimed one, else the upper half of the biggest running one.
    pub fn claim(&mut self) -> Option<usize> {
        if let Some(i) = self.slots.iter().position(|s| !s.claimed && s.pos < s.end) {
            self.slots[i].claimed = true;
            return Some(i);
        }
        let (i, left) = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.claimed)
            .map(|(i, s)| (i, s.end.saturating_sub(s.pos)))
            .max_by_key(|&(_, left)| left)?;
        if left < 2 * MIN_SPLIT {
            return None;
        }
        let mid = self.slots[i].pos + left / 2;
        let end = self.slots[i].end;
        self.slots[i].end = mid;
        self.slots.push(Slot {
            pos: mid,
            end,
            claimed: true,
        });
        Some(self.slots.len() - 1)
    }

    /// Reserves up to `want` bytes for part `id`; returns `(offset, len)`, len 0 when the part is done.
    pub fn take(&mut self, id: usize, want: u64) -> (u64, u64) {
        let s = &mut self.slots[id];
        let len = want.min(s.end.saturating_sub(s.pos));
        let at = s.pos;
        s.pos += len;
        (at, len)
    }

    /// Next byte and end of part `id`.
    pub fn span(&self, id: usize) -> (u64, u64) {
        let s = &self.slots[id];
        (s.pos, s.end)
    }

    /// Gives a part back (the connection failed or was told to stop).
    pub fn release(&mut self, id: usize) {
        self.slots[id].claimed = false;
    }

    pub fn is_done(&self) -> bool {
        self.slots.iter().all(|s| s.pos >= s.end)
    }

    pub fn left(&self) -> u64 {
        self.slots.iter().map(|s| s.end.saturating_sub(s.pos)).sum()
    }

    /// What is still to do, for the resume file. Starts `rewind` bytes early: a reserved chunk may not be written yet.
    pub fn remaining(&self, rewind: u64) -> Vec<Seg> {
        self.slots
            .iter()
            .filter(|s| s.pos < s.end)
            .map(|s| Seg {
                start: s.pos.saturating_sub(rewind).max(self.floor(s)),
                end: s.end,
            })
            .collect()
    }

    /// Lowest byte this part may be rewound to: the end of the part before it, so rewinds never overlap another part.
    fn floor(&self, s: &Slot) -> u64 {
        self.slots
            .iter()
            .filter(|o| o.end <= s.pos && !std::ptr::eq(*o, s))
            .map(|o| o.end)
            .max()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_covers_every_byte_once() {
        for (total, parts) in [(10_000_000u64, 8), (1, 4), (MIN_SPLIT * 3 + 7, 16), (0, 3)] {
            let p = Plan::new(total, parts);
            let mut segs = p.remaining(0);
            segs.sort_by_key(|s| s.start);
            let mut at = 0;
            for s in &segs {
                assert_eq!(s.start, at);
                at = s.end;
            }
            assert_eq!(at, total);
            assert!(segs.len() as u32 <= parts.max(1));
        }
    }

    #[test]
    fn finished_connection_splits_the_biggest_part() {
        let mut p = Plan::new(8 * MIN_SPLIT * 4, 2);
        let a = p.claim().unwrap();
        let b = p.claim().unwrap();
        assert_ne!(a, b);
        let (at, len) = p.take(a, 1000);
        assert_eq!((at, len), (0, 1000));
        let c = p.claim().unwrap();
        assert!(c > b, "third claim made a new part");
        let (sc, ec) = p.span(c);
        let victim = [a, b]
            .into_iter()
            .find(|&v| p.span(v).1 == sc)
            .expect("split point shared with a running part");
        assert!(p.span(victim).0 < sc && sc < ec);
    }

    #[test]
    fn small_parts_are_not_split() {
        let mut p = Plan::new(MIN_SPLIT, 1);
        p.claim().unwrap();
        assert!(p.claim().is_none());
    }

    #[test]
    fn simulation_never_overlaps_and_covers_all() {
        let total = 50 * 1024 * 1024 + 123;
        let mut p = Plan::new(total, 4);
        let mut got = vec![0u8; total as usize];
        let mut live: Vec<usize> = (0..4).filter_map(|_| p.claim()).collect();
        let mut step = 0u64;
        while !live.is_empty() {
            step += 1;
            let k = (step as usize) % live.len();
            let id = live[k];
            let (at, len) = p.take(id, 70_001 + step % 5000);
            if len == 0 {
                live.remove(k);
                if let Some(n) = p.claim() {
                    live.push(n);
                }
                continue;
            }
            for b in &mut got[at as usize..(at + len) as usize] {
                assert_eq!(*b, 0, "byte written twice");
                *b = 1;
            }
        }
        assert!(got.iter().all(|&b| b == 1));
        assert!(p.is_done());
    }

    #[test]
    fn remaining_rewinds_but_never_into_another_part() {
        let mut p = Plan::new(10 * MIN_SPLIT, 2);
        let a = p.claim().unwrap();
        let b = p.claim().unwrap();
        p.take(a, 100);
        p.take(b, 100);
        let r = p.remaining(1 << 40);
        assert_eq!(r[0].start, 0);
        assert_eq!(
            r[1].start, r[0].end,
            "second part rewinds only to its own start"
        );
        let r = p.remaining(0);
        assert_eq!(r[0].start, 100);
    }
}
