//! The final mix for `LARP_AUDIO_DUMP`: this process's own audio output
//! (and its children's), as Windows plays it, captured through the audio
//! engine's process loopback (Windows 10 2004 on) into `mix.wav`, 48 kHz
//! stereo 16-bit. Only our own process is captured, and the file stays in
//! the dump folder. `mix.csv` lists where the capture itself skipped
//! (`gap`, frames the engine did not deliver) or flagged a glitch
//! (`discontinuity`), so an analyser does not count those as clicks.
//!
//! The COM interfaces are called through their vtables by hand: four
//! methods of three interfaces and a completion handler of ours.
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, SetEvent, WaitForSingleObject};
use windows_sys::core::GUID;

use super::audiodump::wav_header;

type HRESULT = i32;
const S_OK: HRESULT = 0;
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IAGILE_OBJECT: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
const IID_COMPLETION_HANDLER: GUID = GUID::from_u128(0x41d949ab_9862_444a_80f6_c261334da5eb);
const IID_AUDIO_CLIENT: GUID = GUID::from_u128(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const IID_AUDIO_CAPTURE_CLIENT: GUID = GUID::from_u128(0xc8adbd64_e71e_48a0_a4de_185c395cd317);

const SHAREMODE_SHARED: i32 = 0;
const STREAMFLAGS_LOOPBACK: u32 = 0x0002_0000;
const STREAMFLAGS_EVENTCALLBACK: u32 = 0x0004_0000;
const STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
const BUFFERFLAGS_DATA_DISCONTINUITY: u32 = 1;
const BUFFERFLAGS_SILENT: u32 = 2;
const ACTIVATION_TYPE_PROCESS_LOOPBACK: i32 = 1;
const LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE: i32 = 0;
const VT_BLOB: u16 = 65;
const COINIT_MULTITHREADED: u32 = 0;

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
/// At most this much mix is written (about 90 minutes).
const MAX_BYTES: u64 = 1 << 30;

#[repr(C, packed)]
struct WaveFormatEx {
    format: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block_align: u16,
    bits: u16,
    extra: u16,
}

#[repr(C)]
struct ActivationParams {
    kind: i32,
    process: u32,
    mode: i32,
}

/// A `PROPVARIANT` holding a blob, as laid out on x64.
#[repr(C)]
struct BlobVariant {
    vt: u16,
    reserved: [u16; 3],
    size: u32,
    data: *const u8,
}

#[repr(C)]
struct UnknownVtbl {
    QueryInterface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    Release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct OperationVtbl {
    base: UnknownVtbl,
    GetActivateResult: unsafe extern "system" fn(*mut c_void, *mut HRESULT, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct ClientVtbl {
    base: UnknownVtbl,
    Initialize: unsafe extern "system" fn(*mut c_void, i32, u32, i64, i64, *const WaveFormatEx, *const GUID) -> HRESULT,
    GetBufferSize: usize,
    GetStreamLatency: usize,
    GetCurrentPadding: usize,
    IsFormatSupported: usize,
    GetMixFormat: usize,
    GetDevicePeriod: usize,
    Start: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    Stop: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    Reset: usize,
    SetEventHandle: unsafe extern "system" fn(*mut c_void, HANDLE) -> HRESULT,
    GetService: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct CaptureVtbl {
    base: UnknownVtbl,
    GetBuffer: unsafe extern "system" fn(*mut c_void, *mut *mut u8, *mut u32, *mut u32, *mut u64, *mut u64) -> HRESULT,
    ReleaseBuffer: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    GetNextPacketSize: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

/// The vtable of the COM object at `this`.
///
/// # Safety
/// `this` is a live COM object whose vtable starts with `T`.
unsafe fn vtbl<'a, T>(this: *mut c_void) -> &'a T {
    // SAFETY: the caller's.
    unsafe { &**this.cast::<*const T>() }
}

/// # Safety
/// `this` is a live COM object we hold a reference on.
unsafe fn release(this: *mut c_void) {
    if !this.is_null() {
        // SAFETY: the caller's.
        unsafe { (vtbl::<UnknownVtbl>(this).Release)(this) };
    }
}

/// Our completion handler: sets its event when activation is done. It
/// lives for the process (one capture per run), so it counts no references.
#[repr(C)]
struct Handler {
    vtbl: &'static HandlerVtbl,
    done: HANDLE,
}

#[repr(C)]
struct HandlerVtbl {
    base: UnknownVtbl,
    ActivateCompleted: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

unsafe extern "system" fn handler_query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    // SAFETY: COM passes a valid IID and out pointer.
    let (iid, out) = unsafe { (&*iid, &mut *out) };
    let same = |g: &GUID| g.data1 == iid.data1 && g.data2 == iid.data2 && g.data3 == iid.data3 && g.data4 == iid.data4;
    // Agile: the audio engine may complete activation on any thread.
    if [IID_IUNKNOWN, IID_IAGILE_OBJECT, IID_COMPLETION_HANDLER].iter().any(same) {
        *out = this;
        S_OK
    } else {
        *out = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn handler_count(_: *mut c_void) -> u32 {
    1
}

unsafe extern "system" fn handler_completed(this: *mut c_void, _operation: *mut c_void) -> HRESULT {
    // SAFETY: `this` is our leaked handler.
    unsafe { SetEvent((*this.cast::<Handler>()).done) };
    S_OK
}

static HANDLER_VTBL: HandlerVtbl = HandlerVtbl {
    base: UnknownVtbl { QueryInterface: handler_query, AddRef: handler_count, Release: handler_count },
    ActivateCompleted: handler_completed,
};

/// Starts capturing into `dir\mix.wav` on a thread of its own.
pub(crate) fn start(dir: &Path) {
    let dir = dir.to_path_buf();
    let _ = std::thread::Builder::new().name("larp mix capture".into()).spawn(move || {
        if let Err(e) = capture(&dir) {
            tracing::warn!(e, "LARP_AUDIO_DUMP: the mix is not captured (needs Windows 10 2004 or later)");
        }
    });
}

fn check(hr: HRESULT, what: &'static str) -> Result<(), String> {
    if hr < 0 { Err(format!("{what}: {:#010x}", hr as u32)) } else { Ok(()) }
}

/// The audio client for this process's loopback, activated.
fn activate() -> Result<*mut c_void, String> {
    type CoInit = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
    type Activate =
        unsafe extern "system" fn(*const u16, *const GUID, *const BlobVariant, *mut c_void, *mut *mut c_void) -> HRESULT;
    let co_init = crate::host::function("ole32.dll", "CoInitializeEx").ok_or("no CoInitializeEx")?;
    let activate = crate::host::function("mmdevapi.dll", "ActivateAudioInterfaceAsync").ok_or("no process loopback")?;
    // SAFETY: the host's exports of those names, of these types.
    let (co_init, activate) =
        unsafe { (std::mem::transmute::<usize, CoInit>(co_init), std::mem::transmute::<usize, Activate>(activate)) };
    // SAFETY: this thread is ours; it stays in the multithreaded apartment.
    check(unsafe { co_init(std::ptr::null_mut(), COINIT_MULTITHREADED) }, "CoInitializeEx")?;
    let params = ActivationParams {
        kind: ACTIVATION_TYPE_PROCESS_LOOPBACK,
        // SAFETY: no preconditions.
        process: unsafe { GetCurrentProcessId() },
        mode: LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    };
    let variant = BlobVariant {
        vt: VT_BLOB,
        reserved: [0; 3],
        size: size_of::<ActivationParams>() as u32,
        data: (&raw const params).cast(),
    };
    // SAFETY: an unnamed auto-reset event.
    let done = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if done.is_null() {
        return Err("no event".into());
    }
    let handler = Box::leak(Box::new(Handler { vtbl: &HANDLER_VTBL, done }));
    let device: Vec<u16> = "VAD\\Process_Loopback\0".encode_utf16().collect();
    let mut operation = std::ptr::null_mut();
    // SAFETY: valid arguments; the handler outlives the operation.
    let hr = unsafe {
        activate(device.as_ptr(), &IID_AUDIO_CLIENT, &variant, (handler as *mut Handler).cast(), &mut operation)
    };
    check(hr, "ActivateAudioInterfaceAsync")?;
    // SAFETY: our event.
    let waited = unsafe { WaitForSingleObject(done, 10_000) };
    let mut result = S_OK;
    let mut client = std::ptr::null_mut();
    if waited == 0 {
        // SAFETY: the operation the call returned, completed.
        unsafe { (vtbl::<OperationVtbl>(operation).GetActivateResult)(operation, &mut result, &mut client) };
    }
    // SAFETY: we hold the operation; the event is ours and signalled or
    // timed out (the handler is never freed, so a late completion is safe).
    unsafe { release(operation) };
    if waited != 0 {
        return Err("activation timed out".into());
    }
    // SAFETY: our event, no longer waited on.
    unsafe { CloseHandle(done) };
    check(result, "activation")?;
    if client.is_null() {
        return Err("no audio client".into());
    }
    Ok(client)
}

fn capture(dir: &Path) -> Result<(), String> {
    let client = activate()?;
    let format = WaveFormatEx {
        format: 1,
        channels: CHANNELS,
        rate: RATE,
        bytes_per_second: RATE * u32::from(CHANNELS) * 2,
        block_align: CHANNELS * 2,
        bits: 16,
        extra: 0,
    };
    // SAFETY: the client we activated; its vtable is the audio client's.
    let methods = unsafe { vtbl::<ClientVtbl>(client) };
    let flags = STREAMFLAGS_LOOPBACK | STREAMFLAGS_EVENTCALLBACK | STREAMFLAGS_AUTOCONVERTPCM;
    // 200 ms of buffer, in 100-ns units.
    // SAFETY: as above.
    check(
        unsafe { (methods.Initialize)(client, SHAREMODE_SHARED, flags, 2_000_000, 0, &format, std::ptr::null()) },
        "Initialize",
    )?;
    // SAFETY: an unnamed auto-reset event, kept for the process.
    let ready = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    // SAFETY: as above.
    check(unsafe { (methods.SetEventHandle)(client, ready) }, "SetEventHandle")?;
    let mut capture = std::ptr::null_mut();
    // SAFETY: as above.
    check(unsafe { (methods.GetService)(client, &IID_AUDIO_CAPTURE_CLIENT, &mut capture) }, "GetService")?;
    // SAFETY: the capture client the audio client gave.
    let cap = unsafe { vtbl::<CaptureVtbl>(capture) };
    let mut out = Mix::create(dir).map_err(|e| e.to_string())?;
    // SAFETY: as above.
    check(unsafe { (methods.Start)(client) }, "Start")?;
    tracing::info!("LARP_AUDIO_DUMP: capturing this process's mix");
    loop {
        // SAFETY: our event.
        unsafe { WaitForSingleObject(ready, 100) };
        loop {
            let mut frames = 0u32;
            // SAFETY: the capture client.
            if unsafe { (cap.GetNextPacketSize)(capture, &mut frames) } < 0 || frames == 0 {
                break;
            }
            let (mut data, mut flags, mut position) = (std::ptr::null_mut(), 0u32, 0u64);
            // SAFETY: as above; the buffer is ours until released.
            let hr = unsafe {
                (cap.GetBuffer)(capture, &mut data, &mut frames, &mut flags, &mut position, std::ptr::null_mut())
            };
            if hr < 0 {
                break;
            }
            let bytes = frames as usize * usize::from(CHANNELS) * 2;
            let silent = flags & BUFFERFLAGS_SILENT != 0 || data.is_null();
            // SAFETY: `frames` frames of our format at `data`.
            let samples = (!silent).then(|| unsafe { std::slice::from_raw_parts(data, bytes) });
            out.write(samples, frames, position, flags & BUFFERFLAGS_DATA_DISCONTINUITY != 0);
            // SAFETY: as above.
            unsafe { (cap.ReleaseBuffer)(capture, frames) };
        }
        out.tick();
        if out.full() {
            break;
        }
    }
    // SAFETY: the clients are ours.
    unsafe {
        (methods.Stop)(client);
        release(capture);
        release(client);
    }
    Ok(())
}

/// `mix.wav` and `mix.csv` being written.
struct Mix {
    wav: BufWriter<File>,
    csv: BufWriter<File>,
    frames: u64,
    /// The engine's position expected next (`None` before the first packet).
    expected: Option<u64>,
    since: std::time::Instant,
    patched: std::time::Instant,
}

impl Mix {
    fn create(dir: &Path) -> std::io::Result<Mix> {
        let mut wav = BufWriter::with_capacity(1 << 16, File::create(dir.join("mix.wav"))?);
        wav.write_all(&wav_header(CHANNELS, RATE, 0))?;
        let mut csv = BufWriter::new(File::create(dir.join("mix.csv"))?);
        writeln!(csv, "ms,event,pos,frames")?;
        let now = std::time::Instant::now();
        Ok(Mix { wav, csv, frames: 0, expected: None, since: now, patched: now })
    }

    fn write(&mut self, samples: Option<&[u8]>, frames: u32, position: u64, discontinuity: bool) {
        let ms = self.since.elapsed().as_millis();
        if let Some(expected) = self.expected
            && position > expected
        {
            let _ = writeln!(self.csv, "{ms},gap,{},{}", self.frames, position - expected);
        }
        if discontinuity {
            let _ = writeln!(self.csv, "{ms},discontinuity,{},0", self.frames);
        }
        self.expected = Some(position + u64::from(frames));
        let bytes = frames as usize * usize::from(CHANNELS) * 2;
        let ok = match samples {
            Some(s) => self.wav.write_all(s),
            None => self.wav.write_all(&vec![0u8; bytes]),
        };
        if ok.is_ok() {
            self.frames += u64::from(frames);
        }
    }

    fn data_bytes(&self) -> u64 {
        self.frames * u64::from(CHANNELS) * 2
    }

    fn full(&self) -> bool {
        self.data_bytes() >= MAX_BYTES
    }

    /// Once a second: the header's sizes brought up to date.
    fn tick(&mut self) {
        use std::io::{Seek, SeekFrom};
        if self.patched.elapsed().as_secs() < 1 {
            return;
        }
        self.patched = std::time::Instant::now();
        let data = self.data_bytes().min(u64::from(u32::MAX - 36)) as u32;
        let _ = self.csv.flush();
        if self.wav.flush().is_err() {
            return;
        }
        let file = self.wav.get_mut();
        let _ = file
            .seek(SeekFrom::Start(4))
            .and_then(|_| file.write_all(&(36 + data).to_le_bytes()))
            .and_then(|_| file.seek(SeekFrom::Start(40)))
            .and_then(|_| file.write_all(&data.to_le_bytes()))
            .and_then(|_| file.seek(SeekFrom::End(0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_are_the_systems() {
        assert_eq!(size_of::<WaveFormatEx>(), 18);
        assert_eq!(size_of::<ActivationParams>(), 12);
        assert_eq!(size_of::<BlobVariant>(), 24);
        assert_eq!(std::mem::offset_of!(BlobVariant, size), 8);
        assert_eq!(std::mem::offset_of!(BlobVariant, data), 16);
        assert_eq!(size_of::<ClientVtbl>(), 15 * 8);
        assert_eq!(size_of::<CaptureVtbl>(), 6 * 8);
    }

    /// This test process can set up capture of its own output (a PC
    /// without an audio engine, a CI runner, has nothing to capture).
    #[test]
    fn this_process_can_capture_its_own_output() {
        match activate() {
            // SAFETY: the client activate gave us.
            Ok(client) => unsafe { release(client) },
            Err(e) => eprintln!("no capture here: {e}"),
        }
    }
}
