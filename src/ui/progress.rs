//! How far some work is: what is being done, how much of it, and how long it has taken or may
//! still take. Every bar of the window is drawn here.

use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, relative, Animation, AnimationExt, SharedString};

use crate::data::duration;
use crate::theme;

/// How long a part is watched before anything is said of its end, and how much two halves of
/// that time may differ in speed. Sooner, or on a connection that comes and goes, it would be a guess.
const SETTLED: Duration = Duration::from_secs(4);
const STEADY: f64 = 1.5;
/// How many of its last moments the speed is taken from, and how far apart they are.
const MOMENTS: usize = 20;
const APART: Duration = Duration::from_millis(500);

/// Work that goes on.
#[derive(Clone)]
pub struct Progress {
    /// What is being done.
    pub text: SharedString,
    /// How much of that is done, where it is counted.
    pub fraction: Option<f32>,
    began: Instant,
    /// How much was done when, in the part of the work that is being done.
    moments: Vec<(Instant, f32)>,
}

impl Progress {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Progress {
            text: text.into(),
            fraction: None,
            began: Instant::now(),
            moments: Vec::new(),
        }
    }

    /// Takes in what the engine says of it.
    pub fn take(&mut self, text: impl Into<SharedString>, fraction: Option<f32>) {
        self.take_at(text.into(), fraction, Instant::now());
    }

    fn take_at(&mut self, text: SharedString, fraction: Option<f32>, now: Instant) {
        // Where less is done than before, or it is not counted, it is another part.
        if fraction.is_none() || fraction < self.fraction {
            self.moments.clear();
        }
        (self.text, self.fraction) = (text, fraction);
        let Some(fraction) = fraction else { return };
        let last = self.moments.last();
        if last.is_none_or(|(then, _)| now.duration_since(*then) >= APART) {
            self.moments.push((now, fraction));
            if self.moments.len() > MOMENTS {
                self.moments.remove(0);
            }
        }
    }

    /// The seconds this part still takes at the speed it has, if that has settled.
    fn left(&self, now: Instant) -> Option<f64> {
        let (first, last) = (self.moments.first()?, self.moments.last()?);
        let half = self.moments[self.moments.len() / 2];
        let speed = |from: (Instant, f32), to: (Instant, f32)| {
            f64::from(to.1 - from.1) / to.0.duration_since(from.0).as_secs_f64()
        };
        if last.0.duration_since(first.0) < SETTLED {
            return None;
        }
        let (before, lately) = (speed(*first, half), speed(half, *last));
        let steady = before > 0. && lately > 0. && before.max(lately) < STEADY * before.min(lately);
        let left = f64::from(1. - last.1) / speed(*first, *last);
        steady.then(|| (left - now.duration_since(last.0).as_secs_f64()).max(0.))
    }

    /// How much is done and how long it still takes, or else how long it has taken.
    pub fn said(&self) -> String {
        self.said_at(Instant::now())
    }

    fn said_at(&self, now: Instant) -> String {
        let time = match self.left(now) {
            Some(left) if left <= 60. => Some("under 1 min left".into()),
            Some(left) => Some(format!("{} min left", (left / 60.).ceil())),
            None => match now.duration_since(self.began).as_secs() {
                // What is soon over needs no clock.
                0..2 => None,
                taken @ 2..60 => Some(format!("{taken} s so far")),
                taken => Some(format!("{} so far", duration(taken as f64))),
            },
        };
        let percent = self.fraction.map(|f| format!("{:.0}%", f * 100.));
        let both: Vec<String> = percent.into_iter().chain(time).collect();
        both.join(" · ")
    }

    /// That, as it stands at the end of a line.
    pub fn far(&self) -> gpui::Div {
        div()
            .flex_none()
            .font_family(theme::MONO)
            .text_size(px(11.5))
            .text_color(theme::muted())
            .child(self.said())
    }

    /// A bar that fills, or that only moves where nothing is counted.
    pub fn bar(&self) -> impl IntoElement {
        div()
            .relative()
            .h(px(4.))
            .w_full()
            .rounded_full()
            .bg(theme::sunken())
            .overflow_hidden()
            .child(match self.fraction {
                Some(f) => div()
                    .h_full()
                    .w(relative(f.clamp(0.005, 1.0)))
                    .rounded_full()
                    .bg(theme::ink())
                    .into_any_element(),
                None => div()
                    .id("indeterminate")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(relative(0.28))
                    .rounded_full()
                    .bg(theme::ink())
                    .with_animation(
                        "travel",
                        Animation::new(Duration::from_millis(1600)).repeat(),
                        |el, delta| el.left(relative(-0.28 + delta * 1.28)),
                    )
                    .into_any_element(),
            })
    }

    /// The bar over what is being done and how far that is, as a sheet has it.
    pub fn lines(&self) -> gpui::Div {
        div().flex().flex_col().gap(px(8.)).child(self.bar()).child(
            div()
                .flex()
                .justify_between()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(theme::ink())
                .child(self.text.clone())
                .child(self.far()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Work that is so far done at each of these seconds.
    fn work(done: &[(u64, f32)]) -> (Progress, Instant) {
        let mut work = Progress::new("Asking");
        let at = |s: u64| work.began + Duration::from_secs(s);
        let (done, last): (Vec<_>, _) = (
            done.iter().map(|(s, f)| (at(*s), *f)).collect(),
            at(done.last().unwrap().0),
        );
        for (now, fraction) in done {
            work.take_at("Downloading".into(), Some(fraction), now);
        }
        (work, last)
    }

    #[test]
    fn the_time_left_is_said_once_the_speed_has_settled() {
        let steady: Vec<(u64, f32)> = (0..9).map(|s| (s, 0.2 + s as f32 / 1000.)).collect();
        // What was there of a download that is resumed was not done in this time.
        let (slow, now) = work(&steady);
        assert_eq!(slow.said_at(now), "21% · 14 min left");
        let (soon, now) = work(&steady[..4]);
        assert_eq!(soon.said_at(now), "20% · 3 s so far");
        let (fast, now) = work(&[(0, 0.), (2, 0.25), (4, 0.5), (6, 0.75)]);
        assert_eq!(fast.said_at(now), "75% · under 1 min left");
        // One that stops and starts is not foretold, nor one that stands still.
        let (uneven, now) = work(&[(0, 0.), (2, 0.01), (4, 0.02), (6, 0.3), (8, 0.6)]);
        assert_eq!(uneven.said_at(now), "60% · 8 s so far");
        let (still, now) = work(&[(0, 0.3), (3, 0.3), (6, 0.3), (9, 0.3)]);
        assert_eq!(still.said_at(now), "30% · 9 s so far");
    }

    #[test]
    fn another_part_has_a_speed_of_its_own() {
        let (mut work, now) = work(&[(0, 0.), (2, 0.3), (4, 0.6), (6, 0.9)]);
        let later = |s: u64| now + Duration::from_secs(s);
        work.take_at("Checking".into(), Some(0.1), later(1));
        assert_eq!(work.said_at(later(1)), "10% · 7 s so far");
        // Without a count there is no percentage, only the time.
        work.take_at("Converting".into(), None, later(120));
        assert_eq!(work.said_at(later(120)), "2 min 6 s so far");
        assert_eq!(Progress::new("Asking").said(), "");
    }
}
