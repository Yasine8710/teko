//! The sounds Pebble makes for what the person does. Names are what pages may ask for.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sfx {
    Fly,
    Bloom,
    Tick,
    Pick,
    Answer,
    Replace,
    Copy,
    Oops,
    Fold,
    RecOn,
    RecOff,
    SpeakOn,
    SpeakOff,
    Shutter,
    Send,
    Receive,
}

impl Sfx {
    pub const ALL: [Sfx; 16] = [
        Sfx::Fly,
        Sfx::Bloom,
        Sfx::Tick,
        Sfx::Pick,
        Sfx::Answer,
        Sfx::Replace,
        Sfx::Copy,
        Sfx::Oops,
        Sfx::Fold,
        Sfx::RecOn,
        Sfx::RecOff,
        Sfx::SpeakOn,
        Sfx::SpeakOff,
        Sfx::Shutter,
        Sfx::Send,
        Sfx::Receive,
    ];

    /// The file stem and the name pages use.
    pub const fn name(self) -> &'static str {
        match self {
            Sfx::Fly => "fly",
            Sfx::Bloom => "bloom",
            Sfx::Tick => "tick",
            Sfx::Pick => "pick",
            Sfx::Answer => "answer",
            Sfx::Replace => "replace",
            Sfx::Copy => "copy",
            Sfx::Oops => "oops",
            Sfx::Fold => "fold",
            Sfx::RecOn => "rec_on",
            Sfx::RecOff => "rec_off",
            Sfx::SpeakOn => "speak_on",
            Sfx::SpeakOff => "speak_off",
            Sfx::Shutter => "shutter",
            Sfx::Send => "send",
            Sfx::Receive => "receive",
        }
    }

    pub fn parse(name: &str) -> Option<Sfx> {
        Sfx::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Player volume (0.0 to 1.0) for a 0 to 100 setting. Squared, because loudness is not linear.
pub fn gain(volume: u32) -> f64 {
    let v = f64::from(volume.min(100)) / 100.0;
    v * v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_round_trips_and_is_unique() {
        let mut seen = std::collections::HashSet::new();
        for s in Sfx::ALL {
            assert_eq!(Sfx::parse(s.name()), Some(s));
            assert!(seen.insert(s.name()), "{}", s.name());
        }
        assert_eq!(seen.len(), 16);
    }

    #[test]
    fn pages_cannot_ask_for_anything_else() {
        for bad in ["", "Fly", "../fly", "fly.wav", "fly ", "rec-on"] {
            assert_eq!(Sfx::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn gain_is_bounded_and_rises() {
        assert_eq!(gain(0), 0.0);
        assert_eq!(gain(100), 1.0);
        assert_eq!(gain(9000), 1.0);
        assert!(gain(30) < gain(60) && gain(60) < gain(90));
    }
}
