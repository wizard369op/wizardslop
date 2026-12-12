//! Relate time on the CPU to the thread requests the title actually made.
//! Only the first few hundred distinct requests are reported, only on a
//! timing run. No thread handle or start address is retained beyond the
//! call except as a numeric key for grouping common entry points.

use std::ffi::c_void;
use std::sync::{LazyLock, Mutex};

use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Threading::GetThreadId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Request {
    Create(usize),
    Mask(u64),
    Priority(i32, i32),
}

const LIMIT: usize = 512;

#[derive(Default)]
struct Seen {
    starts: Vec<usize>,
    records: Vec<(u32, Request)>,
}

impl Seen {
    fn record(&mut self, id: u32, request: Request) -> Option<(&'static str, i64, i64)> {
        if id == 0 || self.records.len() >= LIMIT || self.records.contains(&(id, request)) {
            return None;
        }
        self.records.push((id, request));
        Some(match request {
            Request::Create(start) => {
                let group = self.starts.iter().position(|&p| p == start).unwrap_or_else(|| {
                    self.starts.push(start);
                    self.starts.len() - 1
                });
                ("entry", group as i64, 0)
            }
            Request::Mask(bits) => ("mask", bits as i64, 0),
            Request::Priority(title, host) => ("priority", i64::from(title), i64::from(host)),
        })
    }
}

#[inline]
pub(super) fn note(thread: *mut c_void, what: Request) {
    if !thread.is_null() && larp_gpu::cardzones::times() {
        observe(thread, what);
    }
}

#[cold]
fn observe(thread: *mut c_void, what: Request) {
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);
    // SAFETY: query a handle already passed to placement or priority by
    // the title. If stale or not queryable, the ID will be zero. Preserve
    // last error even when the query fails.
    let (last, id) = unsafe { (GetLastError(), GetThreadId(thread)) };
    let record = SEEN.lock().unwrap_or_else(|e| e.into_inner()).record(id, what);
    if let Some((kind, asked, host)) = record {
        tracing::info!("title thread request (LARP_CARD_TIMES): OS id {id} {kind} {asked} {host}");
    }
    // SAFETY: the calling thread's own status.
    unsafe { SetLastError(last) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_start_same_group_without_recording_an_address() {
        let mut s = Seen::default();
        assert_eq!(s.record(7, Request::Create(0x1234)), Some(("entry", 0, 0)));
        assert_eq!(s.record(7, Request::Create(0x1234)), None);
        assert_eq!(s.record(9, Request::Create(0x2345)), Some(("entry", 1, 0)));
        assert_eq!(s.record(10, Request::Create(0x1234)), Some(("entry", 0, 0)));
        assert_eq!(s.record(10, Request::Mask(0x1f00)), Some(("mask", 0x1f00, 0)));
        assert_eq!(s.record(7, Request::Priority(-15, -1)), Some(("priority", -15, -1)));
        assert_eq!(s.record(7, Request::Priority(1, 0)), Some(("priority", 1, 0)));
        assert_eq!(s.record(7, Request::Priority(1, 0)), None);
    }

    #[test]
    fn no_unbounded_tracking_or_invalid_ids() {
        let mut s = Seen::default();
        assert!(s.record(0, Request::Create(1)).is_none());
        for i in 1..=LIMIT + 15 {
            assert_eq!(s.record(i as u32, Request::Create(i)).is_some(), i <= LIMIT);
        }
        assert_eq!((s.starts.len(), s.records.len()), (LIMIT, LIMIT));
    }
}
