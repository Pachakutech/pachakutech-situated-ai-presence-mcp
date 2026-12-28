//! Jaw clock for the system voice. The synthesizer says whether it is
//! speaking. This clock holds the jaw open for that utterance and closes it
//! when the utterance ends. Phoneme cues are the Linux path.

#![cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]

/// Open for the whole utterance. The same amount shape C already uses.
pub(super) const SYSTEM_JAW_OPEN: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    /// `speak` has started. A silent `isSpeaking` before the first sound is the startup gap.
    Armed,
    /// The synthesizer has been heard.
    Heard,
    /// The next poll closes the jaw, then the clock is idle.
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SystemPoll {
    Idle,
    Talking,
    Finished,
}

pub(super) struct SystemVoice {
    phase: Phase,
    /// `didStart` arrived, so the end is `didFinish` or `didCancel`.
    from_delegate: bool,
    /// `begin` ran since the last finished poll. An idle stop does not announce.
    uttered: bool,
}

impl SystemVoice {
    pub(super) fn idle() -> Self {
        Self { phase: Phase::Idle, from_delegate: false, uttered: false }
    }

    pub(super) fn begin(&mut self) {
        self.phase = Phase::Armed;
        self.from_delegate = false;
        self.uttered = true;
    }

    /// Stop, including a stop while nothing is speaking. The next poll finishes.
    pub(super) fn request_finish(&mut self) {
        self.phase = Phase::Finish;
    }

    /// `speaking_now` is `isSpeaking`. `delegate_heard` is `didStart` for this utterance.
    /// `ended` is `didFinish` or `didCancel` for this utterance.
    pub(super) fn observe(&mut self, speaking_now: bool, delegate_heard: bool, ended: bool) {
        if !matches!(self.phase, Phase::Armed | Phase::Heard) {
            return;
        }
        if ended {
            self.phase = Phase::Finish;
            return;
        }
        if self.phase == Phase::Armed && (speaking_now || delegate_heard) {
            self.phase = Phase::Heard;
            self.from_delegate = delegate_heard;
        }
        if self.phase == Phase::Heard {
            if delegate_heard {
                self.from_delegate = true;
            }
            if !self.from_delegate && !speaking_now {
                self.phase = Phase::Finish;
            }
        }
    }

    pub(super) fn stage_talking(&self) -> bool {
        matches!(self.phase, Phase::Armed | Phase::Heard)
    }

    pub(super) fn jaw(&self) -> f32 {
        if self.stage_talking() { SYSTEM_JAW_OPEN } else { 0.0 }
    }

    /// This finish closes an utterance that `begin` started.
    pub(super) fn closing(&self) -> bool {
        self.phase == Phase::Finish && self.uttered
    }

    pub(super) fn take_poll(&mut self) -> SystemPoll {
        match self.phase {
            Phase::Idle => SystemPoll::Idle,
            Phase::Armed | Phase::Heard => SystemPoll::Talking,
            Phase::Finish => {
                self.phase = Phase::Idle;
                self.from_delegate = false;
                self.uttered = false;
                SystemPoll::Finished
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_jaw_stays_open_through_the_startup_gap_and_closes_when_the_voice_ends() {
        let mut voice = SystemVoice::idle();
        assert_eq!(voice.jaw(), 0.0);
        assert!(!voice.stage_talking());
        assert_eq!(voice.take_poll(), SystemPoll::Idle);

        voice.begin();
        assert!(voice.stage_talking());
        assert_eq!(voice.jaw(), SYSTEM_JAW_OPEN);
        voice.observe(false, false, false);
        assert_eq!(voice.take_poll(), SystemPoll::Talking);
        assert_eq!(voice.jaw(), SYSTEM_JAW_OPEN);

        voice.observe(true, false, false);
        assert_eq!(voice.take_poll(), SystemPoll::Talking);

        voice.observe(false, false, false);
        assert!(voice.closing());
        assert_eq!(voice.jaw(), 0.0);
        assert!(!voice.stage_talking());
        assert_eq!(voice.take_poll(), SystemPoll::Finished);
        assert_eq!(voice.take_poll(), SystemPoll::Idle);
        assert_eq!(voice.jaw(), 0.0);
    }

    #[test]
    fn a_delegate_end_closes_the_jaw_and_a_short_clip_needs_no_heard_sample() {
        let mut voice = SystemVoice::idle();
        voice.begin();
        voice.observe(false, true, false);
        voice.observe(false, true, false);
        assert_eq!(voice.take_poll(), SystemPoll::Talking);
        voice.observe(true, true, true);
        assert!(voice.closing());
        assert_eq!(voice.take_poll(), SystemPoll::Finished);

        voice.begin();
        voice.observe(false, false, true);
        assert_eq!(voice.jaw(), 0.0);
        assert_eq!(voice.take_poll(), SystemPoll::Finished);
    }

    #[test]
    fn a_stop_closes_the_jaw_and_an_idle_stop_finishes_once() {
        let mut voice = SystemVoice::idle();
        voice.begin();
        voice.observe(true, false, false);
        voice.request_finish();
        assert!(voice.closing());
        assert_eq!(voice.jaw(), 0.0);
        assert_eq!(voice.take_poll(), SystemPoll::Finished);

        voice.request_finish();
        assert!(!voice.closing());
        assert_eq!(voice.take_poll(), SystemPoll::Finished);
        assert_eq!(voice.take_poll(), SystemPoll::Idle);
    }

    #[test]
    fn a_new_utterance_keeps_the_jaw_open() {
        let mut voice = SystemVoice::idle();
        voice.begin();
        voice.observe(true, false, false);
        voice.begin();
        assert!(voice.stage_talking());
        assert_eq!(voice.jaw(), SYSTEM_JAW_OPEN);
        assert_eq!(voice.take_poll(), SystemPoll::Talking);
    }
}
