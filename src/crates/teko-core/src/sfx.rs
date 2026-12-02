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
    ListenStart,
    PlanReady,
    Step1,
    Step2,
    Step3,
    Step4,
    Step5,
    Step6,
    Ask,
    AllDone,
    Refuse,
    Undo,
    TakeOn,
    Whoosh,
    Glass,
    Key,
    YourTurn,
    Pencil,
    Crisp,
}

impl Sfx {
    pub const ALL: [Sfx; 35] = [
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
        Sfx::ListenStart,
        Sfx::PlanReady,
        Sfx::Step1,
        Sfx::Step2,
        Sfx::Step3,
        Sfx::Step4,
        Sfx::Step5,
        Sfx::Step6,
        Sfx::Ask,
        Sfx::AllDone,
        Sfx::Refuse,
        Sfx::Undo,
        Sfx::TakeOn,
        Sfx::Whoosh,
        Sfx::Glass,
        Sfx::Key,
        Sfx::YourTurn,
        Sfx::Pencil,
        Sfx::Crisp,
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
            Sfx::ListenStart => "listen_start",
            Sfx::PlanReady => "plan_ready",
            Sfx::Step1 => "step_1",
            Sfx::Step2 => "step_2",
            Sfx::Step3 => "step_3",
            Sfx::Step4 => "step_4",
            Sfx::Step5 => "step_5",
            Sfx::Step6 => "step_6",
            Sfx::Ask => "ask",
            Sfx::AllDone => "all_done",
            Sfx::Refuse => "refuse",
            Sfx::Undo => "undo",
            Sfx::TakeOn => "take_on",
            Sfx::Whoosh => "whoosh",
            Sfx::Glass => "glass",
            Sfx::Key => "key",
            Sfx::YourTurn => "your_turn",
            Sfx::Pencil => "pencil",
            Sfx::Crisp => "crisp",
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

impl Sfx {
    /// The sound for the `n`th finished step of a plan (counting from 0): a rising run of notes
    /// that tops out after six.
    pub fn step(n: usize) -> Sfx {
        [
            Sfx::Step1,
            Sfx::Step2,
            Sfx::Step3,
            Sfx::Step4,
            Sfx::Step5,
            Sfx::Step6,
        ][n.min(5)]
    }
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
        assert_eq!(seen.len(), 35);
    }

    #[test]
    fn pages_cannot_ask_for_anything_else() {
        for bad in ["", "Fly", "../fly", "fly.wav", "fly ", "rec-on"] {
            assert_eq!(Sfx::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn step_sounds_climb_and_stop_at_six() {
        assert_eq!(Sfx::step(0), Sfx::Step1);
        assert_eq!(Sfx::step(5), Sfx::Step6);
        assert_eq!(Sfx::step(40), Sfx::Step6);
    }

    #[test]
    fn gain_is_bounded_and_rises() {
        assert_eq!(gain(0), 0.0);
        assert_eq!(gain(100), 1.0);
        assert_eq!(gain(9000), 1.0);
        assert!(gain(30) < gain(60) && gain(60) < gain(90));
    }
}
