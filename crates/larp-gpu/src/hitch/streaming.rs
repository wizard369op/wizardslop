//! Which frames coincide with a burst of streamed texture placements?
//! The comparison includes short frames. Counts and durations can be
//! summed over different threads, so they do not decompose the interval.

use super::{COLUMNS, K};

#[derive(Default)]
pub(super) struct Windows {
    by_load: [Sample; 3],
}

#[derive(Default)]
struct Sample {
    frames: u64,
    elapsed: u64,
    worst: u32,
    over_25: u64,
    over_33: u64,
    placed: u64,
    place_ns: u64,
    early: u64,
    buffers: u64,
    buffer_ns: u64,
    wait: u64,
    prepare: u64,
    faults: u64,
}

impl Windows {
    pub(super) fn add(&mut self, us: u32, v: &[u64; COLUMNS]) {
        let n = v[K::PlacedCalls as usize];
        let i = match n {
            0 => 0,
            1..=24 => 1,
            _ => 2,
        };
        let r = &mut self.by_load[i];
        r.frames += 1;
        r.elapsed += u64::from(us);
        r.worst = r.worst.max(us);
        r.over_25 += u64::from(us > 25_000);
        r.over_33 += u64::from(us > 33_333);
        r.placed += n;
        r.place_ns += v[K::PlacedNs as usize];
        r.early += v[K::EarlyCalls as usize];
        r.buffers += v[K::TitleCreations as usize];
        r.buffer_ns += v[K::TitleCreateNs as usize];
        r.wait += v[K::WaitCardUs as usize];
        r.prepare += v[K::PrepareUs as usize];
        r.faults += v[COLUMNS - 3];
    }

    pub(super) fn report(self) {
        for (low, r) in [0, 1, 25].into_iter().zip(self.by_load) {
            if r.frames == 0 {
                continue;
            }
            tracing::info!(
                target: "larp_gpu::hitch",
                low,
                frames = r.frames,
                elapsed_us = r.elapsed,
                worst_us = r.worst,
                over_25 = r.over_25,
                over_33 = r.over_33,
                placed = r.placed,
                place_ns = r.place_ns,
                early = r.early,
                buffers = r.buffers,
                buffer_ns = r.buffer_ns,
                wait_us = r.wait,
                prepare_us = r.prepare,
                faults = r.faults,
                "intervals by texture placements (0, 1-24, 25+)"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_present_goes_in_one_bin_even_on_the_boundaries() {
        let mut window = Windows::default();
        let mut v = [0; COLUMNS];
        for (n, us) in [(0, 25_000), (1, 25_001), (24, 33_333), (25, 33_334), (300, 12_000)] {
            v[K::PlacedCalls as usize] = n;
            v[K::PrepareUs as usize] = n * 2;
            v[COLUMNS - 3] = n + 3;
            window.add(us, &v);
        }
        let [a, b, c] = std::mem::take(&mut window).by_load;
        assert_eq!((a.frames, b.frames, c.frames), (1, 2, 2));
        assert_eq!((a.over_25, b.over_25, b.over_33, c.over_33), (0, 2, 0, 1));
        assert_eq!((b.placed, c.elapsed, c.worst, c.prepare, c.faults), (25, 45_334, 33_334, 650, 331));
        assert!(window.by_load.iter().all(|r| r.frames == 0));
    }
}
