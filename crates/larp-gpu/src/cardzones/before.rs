//! What was known about the next submission while the queue had no lists.
//! These are boundaries in time. A thread may be doing unrelated work or
//! waiting at a boundary. No part of the gap is counted twice here.

use std::time::Duration;

/// In the caller's clock until projected onto the queue's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Origin {
    /// Start of ExecuteCommandLists and last close of its immediate lists.
    Title { call: u64, closed: Option<u64> },
    /// A previously held batch is being submitted. Its original request
    /// may have returned long ago. Only the start of the release is known.
    Released(u64),
    /// Submission of the layer's own copy to the swap chain.
    Present(u64),
    /// Another send after the first one in this scope.
    Further,
    #[default]
    Unknown,
}

impl Origin {
    pub(super) fn title(call: u64, closes: impl Iterator<Item = u64>) -> Self {
        // A missing reading, or a close in the submission call itself,
        // gives no evidence that all lists were closed before the call.
        let mut closed = None;
        for t in closes {
            if t == 0 || t > call {
                return Self::Title { call, closed: None };
            }
            closed = Some(t.max(closed.unwrap_or(0)));
        }
        Self::Title { call, closed }
    }

    pub(super) fn on_queue(self, now_ns: u64, clock: (u64, u64)) -> Self {
        let project = |ns| super::request_clock(Duration::from_nanos(now_ns.checked_sub(ns)?), clock);
        match self {
            Self::Title { call, closed } => {
                project(call).map(|call| Self::Title { call, closed: closed.and_then(project) }).unwrap_or_default()
            }
            Self::Released(t) => project(t).map(Self::Released).unwrap_or_default(),
            Self::Present(t) => project(t).map(Self::Present).unwrap_or_default(),
            other => other,
        }
    }
}

/// Subdivision of the time up to send, bounded by the gap itself.
/// Timings of the title call line up with the original GPU gaps report.
#[derive(Default)]
pub(super) struct Before {
    pub to_close: u64,
    pub closed_to_call: u64,
    pub missing_close: u64,
    pub call_to_send: u64,
    pub to_release: u64,
    pub release_to_send: u64,
    pub to_present: u64,
    pub present_to_send: u64,
    pub further: u64,
    pub unknown: u64,
}

impl Before {
    pub(super) fn add(&mut self, start: u64, end: u64, origin: Origin) {
        match origin {
            Origin::Title { call, closed } => {
                let call = call.clamp(start, end);
                if let Some(close) = closed {
                    let close = close.clamp(start, call);
                    self.to_close += close - start;
                    self.closed_to_call += call - close;
                } else {
                    self.missing_close += call - start;
                }
                self.call_to_send += end - call;
            }
            Origin::Released(t) => {
                let t = t.clamp(start, end);
                self.to_release += t - start;
                self.release_to_send += end - t;
            }
            Origin::Present(t) => {
                let t = t.clamp(start, end);
                self.to_present += t - start;
                self.present_to_send += end - t;
            }
            Origin::Further => self.further += end - start,
            Origin::Unknown => self.unknown += end - start,
        }
    }

    pub(super) fn before_request(&self) -> u64 {
        self.to_close + self.closed_to_call + self.missing_close
    }

    pub(super) fn no_request(&self) -> u64 {
        self.to_release + self.release_to_send + self.to_present + self.present_to_send + self.further + self.unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_use_a_complete_set_of_closed_lists() {
        let from = |v: &[u64]| Origin::title(40, v.iter().copied());
        assert_eq!(from(&[1, 39, 15]), Origin::Title { call: 40, closed: Some(39) });
        for v in [&[][..], &[1, 0, 39], &[41, 30]] {
            assert_eq!(from(v), Origin::Title { call: 40, closed: None });
        }
        let q = (1000, 100_000_000);
        assert_eq!(from(&[10, 20]).on_queue(100, q), Origin::Title { call: 994, closed: Some(992) });
        assert_eq!(from(&[20]).on_queue(39, q), Origin::Unknown);
        assert_eq!(from(&[20]).on_queue(100, (6, q.1)), Origin::Title { call: 0, closed: None });
    }

    #[test]
    fn release_and_present_are_never_counted_as_title_calls() {
        let mut x = Before::default();
        x.add(50, 100, Origin::title(80, [70].into_iter()));
        x.add(50, 100, Origin::Released(65));
        x.add(50, 100, Origin::Present(145));
        x.add(50, 100, Origin::Further);
        assert_eq!((x.to_close, x.closed_to_call, x.call_to_send), (20, 10, 20));
        assert_eq!((x.to_release, x.release_to_send), (15, 35));
        assert_eq!((x.to_present, x.present_to_send), (50, 0));
        assert_eq!(x.no_request(), 150);
    }

    #[test]
    fn every_tick_up_to_the_send_has_exactly_one_owner() {
        for start in 0..9 {
            for end in start..12 {
                for t in 0..15 {
                    for origin in [
                        Origin::title(t, [4, 2].into_iter()),
                        Origin::title(t, [12].into_iter()),
                        Origin::Released(t),
                        Origin::Present(t),
                        Origin::Further,
                        Origin::Unknown,
                    ] {
                        let mut x = Before::default();
                        x.add(start, end, origin);
                        assert_eq!(x.before_request() + x.call_to_send + x.no_request(), end - start);
                    }
                }
            }
        }
    }
}
