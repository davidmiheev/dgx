//! Frame pacing (step 3.5), as C's event loop paces frames (`DrawWindow` in
//! `Xfun.c`):
//!
//! - **One frame per batch.** The window applies every queued event, then
//!   asks [`Pacer::next`] once the queue is empty.
//! - **About 30 fps at most.** A frame asked for within [`FRAME_INTERVAL`] of
//!   the last one waits for the rest of the interval. It is carried over, not
//!   lost.
//! - **Coarse while interacting.** A frame the user's input asked for is
//!   coarse while `R` is on (the default). Once input has been quiet for
//!   [`QUIET`] after a coarse frame, a full frame replaces it, even if nothing
//!   changed since. A coarse frame is never left on screen.
//!
//! [`Pacer`] keeps no clock: the window passes the time in, so the tests can
//! use their own.
//!
//! Differences from C: C draws a frame asked for within the interval at once
//! when no more events are queued. Here it waits out the interval, because
//! winit asks only once the queue is empty, so a flood of events and a lone
//! key look the same. Pointer motion with no button held is not input, so
//! moving the pointer after a drag does not hold the coarse frame on screen.

use std::time::{Duration, Instant};

use dgx_plot::Quality;

/// Shortest time from the start of one frame to the start of the next (33 ms
/// in C).
pub const FRAME_INTERVAL: Duration = Duration::from_millis(33);

/// How long input must be quiet before a coarse frame is replaced by a full
/// one (40 ms in C).
pub const QUIET: Duration = Duration::from_millis(40);

/// What the window should do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Draw a frame now, at this quality.
    Draw(Quality),
    /// Nothing to do until this time, unless an event comes first.
    WaitUntil(Instant),
    /// Nothing to do until an event comes.
    Wait,
}

/// When to draw frames, and at what quality.
#[derive(Clone, Debug, Default)]
pub struct Pacer {
    /// The state changed since the last frame.
    changed: bool,
    /// Input changed it (not only the window).
    by_input: bool,
    /// When the last frame started.
    frame_start: Option<Instant>,
    /// The last input, or the end of the last coarse frame if that is later:
    /// the quiet period runs from it.
    active: Option<Instant>,
    /// The frame on screen is coarse.
    coarse: bool,
}

impl Pacer {
    /// A pacer with nothing to draw.
    pub fn new() -> Self {
        Self::default()
    }

    /// The state changed at `now` and needs a frame. `input`: the user
    /// changed it (a key, the mouse); otherwise the window did (a resize, the
    /// scale factor).
    pub fn changed(&mut self, input: bool, now: Instant) {
        self.changed = true;
        if input {
            self.by_input = true;
            self.input(now);
        }
    }

    /// Input arrived at `now`, whether or not it changed anything (a button
    /// release, say): the quiet period starts again.
    pub fn input(&mut self, now: Instant) {
        self.active = Some(self.active.map_or(now, |a| a.max(now)));
    }

    /// What to do at `now`, the event queue being empty. `refine`: coarse
    /// frames while the user interacts (`R`).
    pub fn next(&self, now: Instant, refine: bool) -> Next {
        if self.changed {
            let due = self.frame_start.map(|start| start + FRAME_INTERVAL);
            return match due {
                Some(due) if now < due => Next::WaitUntil(due),
                _ if self.by_input && refine => Next::Draw(Quality::Coarse),
                _ => Next::Draw(Quality::Full),
            };
        }
        if self.coarse {
            let due = self.active.map_or(now, |a| a + QUIET);
            return if now >= due {
                Next::Draw(Quality::Full)
            } else {
                Next::WaitUntil(due)
            };
        }
        Next::Wait
    }

    /// A frame at `quality` was drawn, from `start` to `end`; or nothing was,
    /// because the window has no area, and nothing needs to be until it does.
    pub fn drawn(&mut self, quality: Quality, start: Instant, end: Instant) {
        self.changed = false;
        self.by_input = false;
        self.frame_start = Some(start);
        self.coarse = quality == Quality::Coarse;
        if self.coarse {
            self.active = Some(self.active.map_or(end, |a| a.max(end)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn nothing_to_do_until_something_changes() {
        let t = Instant::now();
        let mut pacer = Pacer::new();
        assert_eq!(pacer.next(t, true), Next::Wait);
        pacer.input(t);
        assert_eq!(
            pacer.next(t, true),
            Next::Wait,
            "input that changed nothing"
        );
        pacer.changed(false, t);
        assert_eq!(pacer.next(t, true), Next::Draw(Quality::Full));
        pacer.drawn(Quality::Full, t, t + ms(20));
        assert_eq!(pacer.next(t + ms(500), true), Next::Wait);
    }

    #[test]
    fn input_draws_coarse_while_r_is_on() {
        let t = Instant::now();
        let mut pacer = Pacer::new();
        pacer.changed(true, t);
        assert_eq!(pacer.next(t, true), Next::Draw(Quality::Coarse));
        assert_eq!(pacer.next(t, false), Next::Draw(Quality::Full));
        // The window changing too does not make it full.
        pacer.changed(false, t);
        assert_eq!(pacer.next(t, true), Next::Draw(Quality::Coarse));
    }

    #[test]
    fn at_most_one_frame_per_interval_and_none_lost() {
        let t = Instant::now();
        let mut pacer = Pacer::new();
        pacer.changed(false, t);
        pacer.drawn(Quality::Full, t, t + ms(5));
        pacer.changed(false, t + ms(10));
        assert_eq!(pacer.next(t + ms(10), true), Next::WaitUntil(t + ms(33)));
        assert_eq!(pacer.next(t + ms(32), true), Next::WaitUntil(t + ms(33)));
        assert_eq!(pacer.next(t + ms(33), true), Next::Draw(Quality::Full));
    }

    #[test]
    fn a_coarse_frame_is_replaced_after_quiet() {
        let t = Instant::now();
        let mut pacer = Pacer::new();
        pacer.changed(true, t);
        pacer.drawn(Quality::Coarse, t, t + ms(12));
        // Quiet from the end of the frame.
        assert_eq!(pacer.next(t + ms(20), true), Next::WaitUntil(t + ms(52)));
        // A button release changes nothing but starts the quiet period again.
        pacer.input(t + ms(30));
        assert_eq!(pacer.next(t + ms(52), true), Next::WaitUntil(t + ms(70)));
        assert_eq!(pacer.next(t + ms(70), true), Next::Draw(Quality::Full));
        // Even with R turned off meanwhile.
        assert_eq!(pacer.next(t + ms(70), false), Next::Draw(Quality::Full));
        pacer.drawn(Quality::Full, t + ms(70), t + ms(90));
        assert_eq!(pacer.next(t + ms(1000), true), Next::Wait);
    }

    #[test]
    fn interaction_stays_coarse_at_the_capped_rate() {
        let t = Instant::now();
        let mut pacer = Pacer::new();
        let mut frames = vec![];
        // A drag: motion every 5 ms for 200 ms; each frame takes 12 ms.
        let mut busy_until = t;
        for i in 0..=40 {
            let now = t + ms(5 * i);
            pacer.changed(true, now);
            if now < busy_until {
                continue;
            }
            if let Next::Draw(quality) = pacer.next(now, true) {
                frames.push((5 * i, quality));
                busy_until = now + ms(12);
                pacer.drawn(quality, now, busy_until);
            }
        }
        let starts: Vec<u64> = frames.iter().map(|&(start, _)| start).collect();
        assert_eq!(starts, [0, 35, 70, 105, 140, 175]);
        assert!(frames.iter().all(|&(_, q)| q == Quality::Coarse));
        // The drag ends at 200 ms. Its last motions are drawn when the
        // interval allows, then a full frame 40 ms after that frame.
        assert_eq!(pacer.next(t + ms(201), true), Next::WaitUntil(t + ms(208)));
        assert_eq!(pacer.next(t + ms(208), true), Next::Draw(Quality::Coarse));
        pacer.drawn(Quality::Coarse, t + ms(208), t + ms(220));
        assert_eq!(pacer.next(t + ms(221), true), Next::WaitUntil(t + ms(260)));
        assert_eq!(pacer.next(t + ms(260), true), Next::Draw(Quality::Full));
    }

    #[test]
    fn a_window_change_replaces_a_coarse_frame_at_once() {
        let t = Instant::now();
        let mut pacer = Pacer::new();
        pacer.changed(true, t);
        pacer.drawn(Quality::Coarse, t, t + ms(10));
        pacer.changed(false, t + ms(34));
        assert_eq!(pacer.next(t + ms(34), true), Next::Draw(Quality::Full));
    }

    #[test]
    fn a_full_frame_drawn_anyway_clears_the_coarse_one() {
        // The window system asked for a frame (an expose), drawn full.
        let t = Instant::now();
        let mut pacer = Pacer::new();
        pacer.changed(true, t);
        pacer.drawn(Quality::Coarse, t, t + ms(10));
        pacer.drawn(Quality::Full, t + ms(20), t + ms(40));
        assert_eq!(pacer.next(t + ms(41), true), Next::Wait);
    }
}
