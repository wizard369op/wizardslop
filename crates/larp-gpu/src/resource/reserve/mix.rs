//! Sample the mix of successful *ordinary committed* texture requests.
//! Only used by explicit reserve report runs. Grouping the complete
//! requests avoids treating layout, clear or cast variants as one.

use super::Request;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};

const LIMIT: usize = 512;
const TOP: usize = 12;

struct Group {
    shape: Request,
    calls: u64,
    us: u64,
    last: u64,
    burst: u64,
    peak: u64,
}

#[derive(Default)]
struct Mix {
    rows: Vec<Group>,
    other: u64,
    other_us: u64,
}

impl Mix {
    fn record(&mut self, shape: &Request, frame: u64, us: u64) {
        if let Some(g) = self.rows.iter_mut().find(|g| &g.shape == shape) {
            g.calls += 1;
            g.us += us;
            g.burst = if frame == g.last { g.burst + 1 } else { 1 };
            g.peak = g.peak.max(g.burst);
            g.last = frame;
        } else if self.rows.len() < LIMIT {
            self.rows.push(Group { shape: shape.clone(), calls: 1, us, last: frame, burst: 1, peak: 1 });
        } else {
            self.other += 1;
            self.other_us += us;
        }
    }
}

static MIX: LazyLock<Mutex<Mix>> = LazyLock::new(Mutex::default);
static BUSY: AtomicU64 = AtomicU64::new(0);

pub(super) fn record(shape: &Request, frame: u64, us: u64) {
    if let Ok(mut m) = MIX.try_lock() {
        m.record(shape, frame, us);
    } else {
        BUSY.fetch_add(1, Relaxed);
    }
}

pub(super) fn report() {
    let mut m = std::mem::take(&mut *MIX.lock().unwrap_or_else(|e| e.into_inner()));
    let busy = BUSY.swap(0, Relaxed);
    if m.rows.is_empty() && busy == 0 {
        return;
    }
    m.rows.sort_unstable_by_key(|g| std::cmp::Reverse(g.us));
    let mut buckets = [[0u64; 2]; 4];
    for g in &m.rows {
        let k = (g.shape.plain.Flags.0 & 3) as usize;
        buckets[k][0] += g.calls;
        buckets[k][1] += g.us;
    }
    tracing::info!(groups=m.rows.len(),overflow=m.other,overflow_us=m.other_us,busy,groups_by_flags=?buckets,"texture requests (ordinary, counts and us by RT/depth bits)");
    for g in m.rows.into_iter().take(TOP) {
        let d = g.shape.plain;
        tracing::info!(
            calls = g.calls,
            us = g.us,
            peak = g.peak,
            width = d.Width,
            height = d.Height,
            depth = d.DepthOrArraySize,
            levels = d.MipLevels,
            format = d.Format.0,
            flags = d.Flags.0,
            samples = d.SampleDesc.Count,
            state = g.shape.state,
            casts = g.shape.formats.len(),
            clear = g.shape.clear.is_some(),
            "texture request group (observed peak within one frame)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(width: u64) -> Request {
        let mut s = Request { plain: Default::default(), state: 1, clear: None, formats: vec![] };
        s.plain.Width = width;
        s
    }

    #[test]
    fn separate_cost_and_maximum_demand_for_the_same_size_with_distinct_states() {
        let mut m = Mix::default();
        let a = sample(512);
        let mut b = a.clone();
        b.state = 2;
        for i in 0..8 {
            m.record(&a, i / 3, 5);
        }
        m.record(&b, 2, 80);
        assert_eq!(m.rows.len(), 2);
        assert_eq!((m.rows[0].calls, m.rows[0].us, m.rows[0].peak), (8, 40, 3));
        assert_eq!((m.rows[1].calls, m.rows[1].us, m.rows[1].peak), (1, 80, 1));
    }

    #[test]
    fn still_counts_known_requests_after_overflow() {
        let mut m = Mix::default();
        for w in 0..LIMIT as u64 + 5 {
            m.record(&sample(w), 1, 3);
        }
        m.record(&sample(0), 2, 10);
        assert_eq!(m.rows.len(), LIMIT);
        assert_eq!((m.other, m.other_us), (5, 15));
        assert_eq!((m.rows[0].calls, m.rows[0].us), (2, 13));
    }
}
