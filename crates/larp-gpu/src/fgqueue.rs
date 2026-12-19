//! A queue of its own for the swap chain when starting with FSR 2x or hybrid 4x
//! (`LARP_FG_PRESENT_QUEUE=0` disables it, read once,
//! where the swap chain is made, `crate::host`).
//!
//! A Present goes on the queue the swap chain was made on, behind what is
//! already there. On the graphics queue, the title's own picture of a frame,
//! shown half a frame after the frame's generated one, waits behind much of
//! the next frame's work, and so reaches the screen just before the next
//! generated picture (short and long gaps in turn). Here the swap chain is
//! made on a direct queue of ours with three buffers, normal priority; the
//! generation stays on the graphics queue, and only the copies (or draws)
//! into the swap chain's buffers and the Presents go to this queue.
//!
//! The rules, which `crate::dlssfg` and `crate::host` keep:
//! - only this queue writes the swap chain's buffers (DXGI's wait for a
//!   buffer to come off the screen is put on this queue);
//! - a list here that reads what a graphics-queue list wrote waits for that
//!   list's fence value first ([`PresentQueue::run`]'s `wait`), and only for
//!   values already signalled on the graphics queue, so this queue never
//!   waits for work not yet sent;
//! - a graphics-queue list that writes what a list here reads (frame
//!   generation's pictures, the title's presented texture) waits for this
//!   queue's fence ([`PresentQueue::fence`]) at a value already signalled
//!   here: neither queue ever waits for the other's later work, so the two
//!   cannot wait on each other;
//! - what a list here names is kept until [`PresentQueue::fence`] passes the
//!   value behind it ([`PresentQueue::retire`], or the caller's own list).
//!
//! Not used where Intel's swap chain presents (`crate::xefg`: it has its own
//! queue): the switch is then ignored, and said so once.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC, D3D12_FENCE_FLAG_NONE, ID3D12CommandAllocator,
    ID3D12CommandQueue, ID3D12Device, ID3D12Fence, ID3D12GraphicsCommandList,
};
use windows::core::Interface;

/// The swap chain's buffers with the switch on: two pictures for each of the
/// title's frames, one of them on the screen, would leave no buffer spare.
pub(crate) const BUFFERS: u32 = 3;

/// The sets of frame generation's pictures used in turn with the switch on:
/// the next frame is generated into one set while the last frame's
/// pictures are still shown from the other, so the title's work on the
/// graphics queue never waits for a picture's time. At most this many
/// frames' pictures wait to be shown.
pub(crate) const SLOTS: usize = 2;

/// How long a bounded wait for this queue lasts (as frame generation's own,
/// `crate::dlssfg`): a hung card may never signal.
pub(crate) const BOUND: Duration = Duration::from_secs(2);

/// `LARP_FG_PRESENT_QUEUE`: off with `0` alone.
fn parse(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

/// Whether the switch is on (read once).
pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse(std::env::var("LARP_FG_PRESENT_QUEUE").ok().as_deref()))
}

/// A list of this queue's and its allocator, and the fence value behind
/// its last run.
struct OwnList {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

struct State {
    /// The last value signalled on [`PresentQueue::fence`].
    sent: u64,
    /// The last value signalled on [`PresentQueue::handoff`] (graphics queue).
    handed: u64,
    lists: Vec<OwnList>,
    /// Things lists here name, each until the fence passes its value.
    retiring: Vec<(u64, Box<dyn Any + Send>)>,
}

/// The queue, its fence, and the fence the host's own present signals on
/// the graphics queue before it hands a picture here.
pub(crate) struct PresentQueue {
    pub(crate) queue: ID3D12CommandQueue,
    /// Signalled on this queue behind each run (after its Present).
    pub(crate) fence: ID3D12Fence,
    handoff: ID3D12Fence,
    /// Taken last of every lock that is held with it (after the host's
    /// presenter and frame generation's), and held across a run: the
    /// fence's values go to the queue in order, and a buffer index read
    /// under it is the one the run's Present presents.
    state: Mutex<State>,
}

// SAFETY: D3D12 queues, fences, allocators and lists are free-threaded; the
// lists and allocators are used only under `state`.
unsafe impl Send for PresentQueue {}
// SAFETY: as above.
unsafe impl Sync for PresentQueue {}
// SAFETY: as above; `retiring` holds `Send` things.
unsafe impl Send for State {}

static QUEUE: OnceLock<PresentQueue> = OnceLock::new();

/// Set once the swap chain was made on [`QUEUE`]; never cleared (the swap
/// chain is made once for the run, and its buffers made again on its queue).
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// The queue, where the swap chain presents on it.
pub(crate) fn active() -> Option<&'static PresentQueue> {
    if ACTIVE.load(Relaxed) { QUEUE.get() } else { None }
}

/// The queue to make the swap chain on, made at the first ask; `None` where
/// it cannot be (said once): the swap chain is then made as without the
/// switch.
pub(crate) fn make(device: &ID3D12Device) -> Option<&'static PresentQueue> {
    if let Some(made) = QUEUE.get() {
        return Some(made);
    }
    // SAFETY: plain object creation.
    let made = unsafe {
        (|| -> windows::core::Result<PresentQueue> {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })?;
            let _ = queue.SetName(windows::core::w!("larp presentation queue"));
            Ok(PresentQueue {
                queue,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                handoff: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                state: Mutex::new(State { sent: 0, handed: 0, lists: Vec::new(), retiring: Vec::new() }),
            })
        })()
    };
    match made {
        Ok(made) => {
            let _ = QUEUE.set(made);
            QUEUE.get()
        }
        Err(e) => {
            tracing::warn!(error = %e, "presentation queue (LARP_FG_PRESENT_QUEUE): not made; the swap chain presents on the graphics queue");
            None
        }
    }
}

/// The swap chain was made on the queue [`make`] gave.
pub(crate) fn made_on() {
    ACTIVE.store(true, Relaxed);
    tracing::info!(
        buffers = BUFFERS,
        picture_sets = SLOTS,
        "presentation queue (LARP_FG_PRESENT_QUEUE): the swap chain presents on a queue of its own; frame generation's \
         pictures and the plain presents are copied and presented there"
    );
}

/// Intel's swap chain was made instead: the switch does nothing (said once).
pub(crate) fn ignored() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::debug!("presentation queue (LARP_FG_PRESENT_QUEUE): ignored, XeSS frame generation's swap chain has a queue of its own");
    }
}

fn held(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl PresentQueue {
    /// The value the fence has passed (all ones once the device is gone).
    pub(crate) fn completed(&self) -> u64 {
        // SAFETY: our fence.
        unsafe { self.fence.GetCompletedValue() }
    }

    /// The fence [`PresentQueue::hand_off`] signals.
    pub(crate) fn handoff(&self) -> &ID3D12Fence {
        &self.handoff
    }

    /// Signals the hand-off fence at its next value through `signal` (on
    /// the graphics queue, behind everything sent to it so far); the value.
    pub(crate) fn hand_off(
        &self,
        signal: impl FnOnce(&ID3D12Fence, u64) -> windows::core::Result<()>,
    ) -> Option<u64> {
        let mut state = held(&self.state);
        let value = state.handed + 1;
        match signal(&self.handoff, value) {
            Ok(()) => {
                state.handed = value;
                Some(value)
            }
            Err(e) => {
                tracing::warn!(error = %e, "presentation queue: the graphics queue's hand-off was not signalled");
                None
            }
        }
    }

    /// Records with `record` into a list of this queue's whose last run has
    /// finished (a new one if none has), runs it here behind a wait for
    /// `wait` (a fence value already signalled on another queue; no wait
    /// where it has passed). Signal the read fence before Present so the
    /// next flip cannot delay reuse of the source. Pass that value to
    /// the caller so it can order later writes before it calls Present.
    /// Returns the copy's
    /// fence value, or `None` where
    /// `record` recorded nothing to run (false) or the list did not run:
    /// then `present` was not called and nothing of the caller's runs.
    pub(crate) fn run(
        &self,
        device: &ID3D12Device,
        wait: Option<(&ID3D12Fence, u64)>,
        record: impl FnOnce(&ID3D12GraphicsCommandList) -> bool,
        present: impl FnOnce(u64),
    ) -> Option<u64> {
        let mut state = held(&self.state);
        let finished = self.completed();
        state.retiring.retain(|(value, _)| *value > finished);
        let index = match state.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None => {
                // SAFETY: plain object creation.
                let made = unsafe {
                    (|| -> windows::core::Result<OwnList> {
                        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                        let list: ID3D12GraphicsCommandList =
                            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                        list.Close()?;
                        Ok(OwnList { allocator, list, sent: 0 })
                    })()
                };
                match made {
                    Ok(list) => {
                        state.lists.push(list);
                        state.lists.len() - 1
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "presentation queue: no list");
                        return None;
                    }
                }
            }
        };
        let value = state.sent + 1;
        let own = &state.lists[index];
        // SAFETY: the list's last run has finished; `record` records into an
        // open list, which is closed before it runs; the wait is for a value
        // already signalled elsewhere.
        let ran = unsafe {
            (|| -> windows::core::Result<bool> {
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                crate::markers::layer(&own.list, crate::markers::FRAME_GENERATION);
                let recorded = record(&own.list);
                crate::markers::layer_close(&own.list);
                own.list.Close()?;
                if !recorded {
                    return Ok(false);
                }
                if let Some((fence, at)) = wait
                    && fence.GetCompletedValue() < at
                {
                    self.queue.Wait(fence, at)?;
                }
                self.queue.ExecuteCommandLists(&[Some(own.list.cast()?)]);
                Ok(true)
            })()
        };
        match ran {
            Ok(true) => {}
            Ok(false) => return None,
            Err(e) => {
                tracing::warn!(error = %e, "presentation queue: a list did not run");
                return None;
            }
        }
        // SAFETY: our queue and fence. A list has already been submitted.
        // Never publish a value the next graphics submission could wait on
        // forever, or let the caller retire unsignalled resources.
        if let Err(e) = unsafe { self.queue.Signal(&self.fence, value) } {
            drop(state);
            crate::host::fail(format_args!("presentation queue: copy signal failed: {e}"));
        }
        state.sent = value;
        state.lists[index].sent = value;
        present(value);
        Some(value)
    }

    /// Keeps `thing` until the fence passes `value`.
    pub(crate) fn retire(&self, value: u64, thing: Box<dyn Any + Send>) {
        if self.completed() >= value {
            return;
        }
        held(&self.state).retiring.push((value, thing));
    }

    /// Waits (bounded by [`BOUND`]) until the fence passes `value`. False
    /// where it had not.
    pub(crate) fn wait_for(&self, value: u64) -> bool {
        let until = Instant::now() + BOUND;
        loop {
            if self.completed() >= value {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Waits (bounded) until everything sent here has run: before the swap
    /// chain's buffers are made again. False where it had not.
    pub(crate) fn idle(&self) -> bool {
        // The copy signal precedes Present. Serialize this extra marker
        // with run() so a resize also waits for the last queued flip.
        let mut state = held(&self.state);
        let sent = state.sent + 1;
        // SAFETY: this queue is the fence's only writer.
        if let Err(e) = unsafe { self.queue.Signal(&self.fence, sent) } {
            tracing::warn!(error = %e, "presentation queue: resize marker failed");
            return false;
        }
        state.sent = sent;
        drop(state);
        self.wait_for(sent)
    }
}

/// How many of `items`, from the front, must go for none left to be one
/// `is` says (the number up to and with the last such).
pub(crate) fn through_last<T>(items: &std::collections::VecDeque<T>, is: impl Fn(&T) -> bool) -> usize {
    items.iter().rposition(is).map_or(0, |i| i + 1)
}

/// What frame generation keeps for lists on both queues is let go once both
/// fences have passed the values behind them.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn both_passed(ours: (u64, u64), shown: (u64, u64)) -> bool {
    ours.0 >= ours.1 && shown.0 >= shown.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn presentation_queue_defaults_on_and_accepts_zero_to_disable() {
        assert!(parse(None));
        assert!(parse(Some("1")));
        assert!(!parse(Some("0")));
        assert!(!parse(Some(" 0 ")));
    }

    #[test]
    fn a_set_is_free_once_every_picture_shown_from_it_has_gone() {
        // Pictures by the set they are shown from, oldest first.
        let pending: VecDeque<usize> = VecDeque::from([1, 1, 0, 0]);
        assert_eq!(through_last(&pending, |&s| s == 1), 2);
        assert_eq!(through_last(&pending, |&s| s == 0), 4);
        assert_eq!(through_last(&VecDeque::from([0, 0]), |&s| s == 1), 0);
        assert_eq!(through_last(&VecDeque::<usize>::new(), |_| true), 0);
    }

    #[test]
    fn what_both_queues_name_waits_for_both_fences() {
        assert!(!both_passed((9, 9), (4, 5)));
        assert!(!both_passed((8, 9), (5, 5)));
        assert!(both_passed((9, 9), (5, 5)));
        // A removed device's fences read all ones.
        assert!(both_passed((u64::MAX, 9), (u64::MAX, 5)));
    }

    #[test]
    fn buffers_and_sets_leave_a_spare() {
        // Two pictures a frame, one on the screen, one being written.
        const { assert!(BUFFERS >= 3 && SLOTS >= 2) };
    }
}
