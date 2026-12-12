//! Update the search indexes while a large pass makes its views.
//!
//! The recorder still resolves every descriptor in order and does every
//! memory refresh on the original list. The worker only touches the private
//! Picks value, off the title memory and the device. It sees resolution
//! results, including removed slots, once each and in order. It can retain
//! a replaced copy until it handles that row. All work finishes under the
//! original lock before collecting spans or letting another pass in.

use super::{Picked, Picks};
use std::sync::mpsc::{Sender, channel};
use std::thread::{Builder, JoinHandle};

const BLOCK: usize = 256;
const MIN_SLOTS: usize = 8192;
type Part = Vec<(u32, Option<Picked>)>;

pub(super) struct Index {
    send: Sender<Part>,
    filling: Part,
    result: JoinHandle<(Picks, u64)>,
}

impl Index {
    /// Start only after selecting all the slots. The diagnostics sweep
    /// reads the old answers on the recorder. Leave it on its usual path.
    pub(super) fn begin(p: &mut Picks, n: usize, reuse: bool) -> Option<Self> {
        if cfg!(feature = "diagnostics") || n < MIN_SLOTS || !crate::asked!("LARP_HEAP_INDEX") {
            return None;
        }
        Self::spawn(p, n, reuse)
    }

    fn spawn(p: &mut Picks, n: usize, reuse: bool) -> Option<Self> {
        let (send, read) = channel::<Part>();
        let (start, wait) = channel::<Picks>();
        let result = Builder::new()
            .name("larp-view-index".into())
            .spawn(move || {
                let mut rows = wait.recv().expect("missing index");
                if rows.slots.is_empty() {
                    rows.slots.reserve(n);
                }
                let mut unchanged = 0;
                for block in read {
                    for (i, picked) in block {
                        if reuse
                            && let (Some(a), Some(b)) = (rows.slots.get(&i), &picked)
                            && super::same_index_row(a, b)
                        {
                            unchanged += 1;
                            continue;
                        }
                        let _old = rows.take(i);
                        if let Some(row) = picked {
                            rows.put(i, row);
                        }
                    }
                }
                (rows, unchanged)
            })
            .ok()?;
        // Move the index only after a successful spawn. On failure the
        // caller retains the entire original index for the inline path.
        start.send(std::mem::take(p)).unwrap_or_else(|_| panic!("index worker exited before starting"));
        Some(Self { send, filling: Vec::with_capacity(BLOCK), result })
    }

    pub(super) fn push(&mut self, index: u32, value: Option<Picked>) {
        self.filling.push((index, value));
        if self.filling.len() == BLOCK {
            let block = std::mem::replace(&mut self.filling, Vec::with_capacity(BLOCK));
            self.send.send(block).expect("heap index worker exited early");
        }
    }

    pub(super) fn finish(self, into: &mut Picks) -> u64 {
        let Self { send, filling, result } = self;
        if !filling.is_empty() {
            send.send(filling).expect("heap index worker exited early");
        }
        drop(send);
        let (built, same) = result.join().expect("heap index worker failed");
        *into = built;
        same
    }
}

/// Only reached when measuring hitches. Sum ordinary passes over a short
/// window instead of formatting one line per frame. Report outliers in full.
pub(super) fn account(cols: [u64; 8]) {
    static TOTALS: std::sync::Mutex<(u32, [u64; 8])> = std::sync::Mutex::new((0, [0; 8]));
    let mut state = TOTALS.lock().unwrap_or_else(|e| e.into_inner());
    for (v, n) in state.1.iter_mut().zip(cols) {
        *v += n;
    }
    state.0 += 1;
    if state.0 < 128 {
        return;
    }
    let (passes, [candidates, unchanged, changes, select, visit, gather, refresh, total]) = std::mem::take(&mut *state);
    drop(state);
    tracing::info!(
        target: "larp_gpu::hitch",
        passes, candidates, unchanged, changes,
        selection_us=select, visiting_us=visit, collecting_us=gather, refreshing_us=refresh, total_us=total,
        "buffer pass sums"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(i: u32) -> Picked {
        let lo = u64::from(i % 31) * 16;
        Picked { copy: None, watch: (lo, lo + 16), entry: (!i.is_multiple_of(3)).then_some(i % 73) }
    }

    #[test]
    fn builds_then_replaces_and_removes_in_the_same_order() {
        for n in [0, 1, BLOCK - 1, BLOCK, BLOCK + 1, MIN_SLOTS + 247] {
            let mut expected = Picks::default();
            let mut actual =
                Picks { seq: 154, ended: 671, passes: 1, watches: Some(Default::default()), ..Picks::default() };
            for pass in 0..3 {
                let mut worker = Index::spawn(&mut actual, n, pass > 0).unwrap();
                let mut same = 0;
                for i in 0..n as u32 {
                    let slot = 15 + i * 7;
                    let make = || (pass == 0 || i % 5 != pass).then(|| row(i + if i % 2 == 1 { pass } else { 0 }));
                    let old = expected.take(slot);
                    if let Some(v) = make() {
                        if old.as_ref().is_some_and(|a| super::super::same_index_row(a, &v)) {
                            same += 1;
                        }
                        expected.put(slot, v);
                    }
                    worker.push(slot, make());
                }
                assert_eq!(worker.finish(&mut actual), same);
                assert_eq!((actual.seq, actual.ended, actual.passes), (154, 671, 1));
                assert_eq!(actual.by_entry, expected.by_entry);
                assert_eq!(actual.by_watch, expected.by_watch);
                assert_eq!(actual.slots.len(), expected.slots.len());
                let mut watch = std::collections::BTreeSet::new();
                actual.watches.as_ref().unwrap().visit(&[(0, u64::MAX)], |r| {
                    watch.insert(r);
                });
                assert_eq!(watch, expected.by_watch.keys().copied().collect());
                for (key, a) in &expected.slots {
                    assert!(super::super::same_index_row(a, &actual.slots[key]));
                }
            }
        }
    }
}
