//! Taps, long presses and swipes from the touch panel's points, polled every few tens of ms (the CC700 Pro's
//! controller has no interrupt line wired: docs/CC700PRO.md).
//!
//! One finger: a gesture starts when the panel reports a point and ends when it reports none.
//! - a long press is told while the finger is still down, once it has stayed [`LONG_MS`] within [`STILL_PX`];
//! - on release: a swipe when it moved [`SWIPE_PX`] or more (along the axis it moved most), else a tap when it
//!   stayed within [`STILL_PX`] and was not a long press; anything in between is nothing (a sloppy swipe is not a tap).

#![no_std]

/// Hold for a long press.
pub const LONG_MS: u64 = 600;
/// Movement still counted as staying put.
pub const STILL_PX: i32 = 20;
/// Movement that makes a swipe.
pub const SWIPE_PX: i32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// The finger moved to the left.
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Where the finger came down.
    Tap {
        x: u16,
        y: u16,
    },
    Long {
        x: u16,
        y: u16,
    },
    Swipe(Dir),
}

#[derive(Clone, Copy, Debug)]
struct Down {
    x0: u16,
    y0: u16,
    at: u64,
    x: u16,
    y: u16,
    /// Moved beyond [`STILL_PX`] at some point.
    moved: bool,
    long_told: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Recognizer {
    down: Option<Down>,
}

impl Recognizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The finger is down (at `point`) or not; returns what this sample completes.
    pub fn sample(&mut self, now_ms: u64, point: Option<(u16, u16)>) -> Option<Gesture> {
        match (point, &mut self.down) {
            (Some((x, y)), None) => {
                self.down = Some(Down { x0: x, y0: y, at: now_ms, x, y, moved: false, long_told: false });
                None
            }
            (Some((x, y)), Some(d)) => {
                d.x = x;
                d.y = y;
                let (dx, dy) = (i32::from(x) - i32::from(d.x0), i32::from(y) - i32::from(d.y0));
                d.moved |= dx.abs() > STILL_PX || dy.abs() > STILL_PX;
                if !d.moved && !d.long_told && now_ms.saturating_sub(d.at) >= LONG_MS {
                    d.long_told = true;
                    return Some(Gesture::Long { x: d.x0, y: d.y0 });
                }
                None
            }
            (None, Some(d)) => {
                let d = *d;
                self.down = None;
                let (dx, dy) = (i32::from(d.x) - i32::from(d.x0), i32::from(d.y) - i32::from(d.y0));
                if dx.abs().max(dy.abs()) >= SWIPE_PX {
                    let dir = if dx.abs() >= dy.abs() {
                        if dx < 0 { Dir::Left } else { Dir::Right }
                    } else if dy < 0 {
                        Dir::Up
                    } else {
                        Dir::Down
                    };
                    return Some(Gesture::Swipe(dir));
                }
                (!d.moved && !d.long_told).then_some(Gesture::Tap { x: d.x0, y: d.y0 })
            }
            (None, None) => None,
        }
    }
}
