//! Overrides of shared Windows APIs whose console meaning differs.
//!
//! Only the differences live here; everything else passes through to the
//! host (see `HostPolicy`).
#![allow(non_snake_case)]
// Title code calls these through its import table, passing pointers the real
// API would trust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, c_void};

use crate::modules::files::host;
use crate::{HleModule, HostPolicy, hle_export, registry, runtime};

/// `GetModuleHandleW(NULL)` must return the title's image, not our exe;
/// title images and our console modules are found by name.
pub extern "system" fn GetModuleHandleW(name: *const u16) -> *mut c_void {
    if name.is_null() {
        return runtime::main_image().unwrap_or(0) as *mut c_void;
    }
    find_module(&wide(name), false).unwrap_or_else(|| host::get_module_handle_w(name))
}

/// See [`GetModuleHandleW`].
pub extern "system" fn GetModuleHandleA(name: *const u8) -> *mut c_void {
    if name.is_null() {
        return runtime::main_image().unwrap_or(0) as *mut c_void;
    }
    find_module(&narrow(name), false).unwrap_or_else(|| host::get_module_handle_a(name))
}

/// A NUL-terminated string from the title.
fn narrow(text: *const u8) -> String {
    // SAFETY: the title passes a NUL-terminated string.
    unsafe { CStr::from_ptr(text.cast()) }
        .to_string_lossy()
        .into_owned()
}

/// See [`narrow`].
fn wide(text: *const u16) -> String {
    // SAFETY: the title passes a NUL-terminated string.
    unsafe {
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    }
}

/// A title image's path is its original file, not our cache copy;
/// `NULL` means the title's exe.
pub extern "system" fn GetModuleFileNameW(module: *mut c_void, out: *mut u16, size: u32) -> u32 {
    let Some(path) = title_path(module) else {
        return host::get_module_file_name_w(module, out, size);
    };
    let wide: Vec<u16> = path.encode_utf16().collect();
    // SAFETY: the title passes a buffer of `size` characters.
    copy_truncated(&wide, unsafe {
        std::slice::from_raw_parts_mut(out, size as usize)
    })
}

/// See [`GetModuleFileNameW`].
pub extern "system" fn GetModuleFileNameA(module: *mut c_void, out: *mut u8, size: u32) -> u32 {
    let Some(path) = title_path(module) else {
        return host::get_module_file_name_a(module, out, size);
    };
    // SAFETY: the title passes a buffer of `size` bytes.
    copy_truncated(path.as_bytes(), unsafe {
        std::slice::from_raw_parts_mut(out, size as usize)
    })
}

fn title_path(module: *mut c_void) -> Option<String> {
    let base = if module.is_null() {
        runtime::main_image()?
    } else {
        module as usize
    };
    Some(runtime::image_path(base)?.to_string_lossy().into_owned())
}

/// `GetModuleFileName`'s contract: copy with a NUL; if it does not fit,
/// truncate to the buffer, report `ERROR_INSUFFICIENT_BUFFER` and return
/// the buffer size.
fn copy_truncated<T: Copy + Default>(text: &[T], out: &mut [T]) -> u32 {
    let Some(room) = out.len().checked_sub(1) else {
        host::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return 0;
    };
    let n = text.len().min(room);
    out[..n].copy_from_slice(&text[..n]);
    out[n] = T::default();
    if n < text.len() {
        host::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return out.len() as u32;
    }
    n as u32
}

const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// Console-only DLLs we implement load as a pseudo handle (titles load
/// `xgameruntime.dll` this way), the title's DLLs as the images we map
/// (on first use if nothing imports them); anything else loads on the host.
pub extern "system" fn LoadLibraryExA(
    name: *const u8,
    file: *mut c_void,
    flags: u32,
) -> *mut c_void {
    if !name.is_null()
        && let Some(handle) = find_module(&narrow(name), runs_code(flags))
    {
        return handle;
    }
    host::load_library_ex_a(name, file, flags)
}

/// See [`LoadLibraryExA`].
pub extern "system" fn LoadLibraryExW(
    name: *const u16,
    file: *mut c_void,
    flags: u32,
) -> *mut c_void {
    if !name.is_null()
        && let Some(handle) = find_module(&wide(name), runs_code(flags))
    {
        return handle;
    }
    host::load_library_ex_w(name, file, flags)
}

/// False for loads as data or resources (`DONT_RESOLVE_DLL_REFERENCES`,
/// `LOAD_LIBRARY_AS_DATAFILE(_EXCLUSIVE)`, `AS_IMAGE_RESOURCE`): those run
/// no code, so a title DLL we have not mapped can go to the host.
fn runs_code(flags: u32) -> bool {
    flags & (0x1 | 0x2 | 0x20 | 0x40) == 0
}

pub extern "system" fn LoadLibraryA(name: *const u8) -> *mut c_void {
    LoadLibraryExA(name, std::ptr::null_mut(), 0)
}

pub extern "system" fn LoadLibraryW(name: *const u16) -> *mut c_void {
    LoadLibraryExW(name, std::ptr::null_mut(), 0)
}

/// Looks up our implementations behind a pseudo handle; real modules go to
/// the host.
pub extern "system" fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void {
    // `NULL` is the process's exe, which for the title is its own image.
    let module = if module.is_null() {
        runtime::main_image().unwrap_or(0) as *mut c_void
    } else {
        module
    };
    let Some(m) = registry().iter().find(|m| handle(m) == module) else {
        return host_override(module, name).unwrap_or_else(|| host::get_proc_address(module, name));
    };
    // Values below 0x10000 are ordinals; we export by name only. A miss
    // fails as the host's does, with the last error set.
    if (name as usize) < 0x1_0000 {
        tracing::warn!(
            module = m.name,
            ordinal = name as usize,
            "GetProcAddress: by ordinal, not supported"
        );
        host::set_last_error(ERROR_PROC_NOT_FOUND);
        return std::ptr::null_mut();
    }
    // SAFETY: not an ordinal, so the title passes a NUL-terminated name.
    let name = unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy();
    match m.exports.iter().find(|e| e.name == name) {
        Some(e) => e.address as *mut c_void,
        None => {
            tracing::warn!(module = m.name, %name, "GetProcAddress: not implemented");
            host::set_last_error(ERROR_PROC_NOT_FOUND);
            std::ptr::null_mut()
        }
    }
}

/// What a host module's `name` (or ordinal) is bound to at import binding
/// when we override it: a title that looks a function up by name must not
/// get past our overrides (the network guard, path rewriting).
fn host_override(module: *mut c_void, name: *const u8) -> Option<*mut c_void> {
    if module.is_null() || runtime::image_path(module as usize).is_some() {
        return None;
    }
    let symbol = if (name as usize) < 0x1_0000 {
        format!("#{}", name as usize)
    } else {
        narrow(name)
    };
    let mut path = [0u16; 260];
    let len = host::get_module_file_name_w(module, path.as_mut_ptr(), path.len() as u32) as usize;
    let path = String::from_utf16_lossy(&path[..len.min(path.len())]);
    let file = path.rsplit('\\').next()?;
    crate::registry::lookup(file, &symbol).map(|address| address as *mut c_void)
}

/// Our pseudo modules and the title's images stay loaded: `LoadLibrary`
/// took no reference on them, so the host's count must not drop.
pub extern "system" fn FreeLibrary(module: *mut c_void) -> i32 {
    if registry().iter().any(|m| handle(m) == module)
        || runtime::image_path(module as usize).is_some()
    {
        return 1;
    }
    host::free_library(module)
}

/// Title images hear of thread starts and ends from us, not from the
/// Windows loader (`larp_loader::disable_thread_calls`).
pub extern "system" fn DisableThreadLibraryCalls(module: *mut c_void) -> i32 {
    host::disable_thread_library_calls(module)
}

/// Title debug output goes to our log (no debugger needs to be attached).
pub extern "system" fn OutputDebugStringA(text: *const u8) {
    if !text.is_null() {
        let text = narrow(text);
        host::note_title_output(text.trim());
        tracing::info!(target: "title", "{}", text.trim_end());
    }
}

/// See [`OutputDebugStringA`].
pub extern "system" fn OutputDebugStringW(text: *const u16) {
    if !text.is_null() {
        let text = wide(text);
        host::note_title_output(text.trim());
        tracing::info!(target: "title", "{}", text.trim_end());
    }
}

/// The CRT's `exit`, through which the title's entry point returns: logs
/// the code and the caller, then exits on the host.
pub extern "C" fn exit(code: i32) -> ! {
    tracing::info!(code, from = %host::callers(), "title: exits");
    // Compiled host pipelines kept for the next run, as at the window's
    // close (`lifecycle::end`); once a run, whichever way out comes first.
    larp_gpu::pipeline::save_pipeline_cache();
    host::exit(code)
}

/// The CRT's `abort` (also reached from `terminate`): logged like [`exit`].
pub extern "C" fn abort() -> ! {
    tracing::error!(from = %host::callers(), "title: aborts");
    host::abort()
}

/// The CRT's `terminate` and the STL's invalid-argument exit: logged, then
/// the host's `abort`.
pub extern "C" fn terminate() -> ! {
    tracing::error!(from = %host::callers(), "title: calls terminate");
    host::abort()
}

/// See [`terminate`].
pub extern "C" fn _invalid_parameter_noinfo_noreturn() -> ! {
    tracing::error!(from = %host::callers(), "title: passed an invalid parameter");
    host::abort()
}

/// Logs where the host C runtime's `abort` was called from: an exit with
/// code 3 that the title's own hooks above never see, from inside a host
/// DLL the title passes through to (its C++ runtime terminating on an
/// exception nothing catches, a library's own fatal check) or from ours.
/// Under Proton the title vanished this way during its first load with
/// nothing in any log. The handler returns, and the abort goes on.
pub fn report_host_aborts() {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    unsafe extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    extern "C" fn on_abort(_: i32) {
        let mut frames = [std::ptr::null_mut(); 40];
        // SAFETY: fills at most `frames.len()` return addresses.
        let n = unsafe {
            RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut())
        };
        let stack: Vec<_> = frames[..usize::from(n)]
            .iter()
            .map(|&f| larp_loader::locate(f as usize))
            .collect();
        let thread = std::thread::current();
        larp_loader::log_crash(&format!(
            "host abort (the process exits with code 3) on thread {:?} ({}): {}",
            thread.id(),
            thread.name().unwrap_or("unnamed"),
            stack.join(" < ")
        ));
    }
    const SIGABRT: i32 = 22;
    // SAFETY: the C runtime's `signal` with a handler of the right type.
    unsafe { signal(SIGABRT, on_abort) };
}

/// The title's unhandled-exception filter. Ours stands in front of it and
/// reports the crash first; the title still gets its own back.
static TITLE_FILTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub extern "system" fn SetUnhandledExceptionFilter(filter: usize) -> usize {
    host::set_unhandled_exception_filter(report_unhandled);
    TITLE_FILTER.swap(filter, std::sync::atomic::Ordering::AcqRel)
}

extern "system" fn report_unhandled(info: *const c_void) -> i32 {
    host::report_unhandled(info);
    match TITLE_FILTER.load(std::sync::atomic::Ordering::Acquire) {
        0 => 0, // EXCEPTION_CONTINUE_SEARCH
        filter => {
            type Filter = extern "system" fn(*const c_void) -> i32;
            // SAFETY: the title registered this filter.
            let filter: Filter = unsafe { std::mem::transmute(filter) };
            filter(info)
        }
    }
}

/// Files the title asks Windows Error Reporting to add to a crash report
/// are not handed to the host's: a crash past our filter would otherwise
/// attach (and, with the player's consent to send extra data, upload) a
/// file named by a console path that can resolve to a real file on the
/// player's drive. Accepted and ignored, as if registered; each path is
/// logged once. Our own crash report (`crashes.log`) is unchanged.
pub extern "system" fn WerRegisterFile(path: *const u16, kind: i32, flags: u32) -> i32 {
    wer_once("registered", path);
    tracing::trace!(kind, flags, "WerRegisterFile");
    0 // S_OK
}

/// See [`WerRegisterFile`]: nothing was registered, so nothing to remove.
pub extern "system" fn WerUnregisterFile(path: *const u16) -> i32 {
    wer_once("unregistered", path);
    0 // S_OK
}

fn wer_once(what: &'static str, path: *const u16) {
    static SEEN: std::sync::Mutex<Vec<(&str, String)>> = std::sync::Mutex::new(Vec::new());
    let path = if path.is_null() { String::new() } else { wide(path) };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.iter().any(|(w, p)| *w == what && *p == path) {
        tracing::info!(%path, "title: crash report file {what}, kept from the host's error reporting");
        seen.push((what, path));
    }
}

/// See [`exit`]; only the current process is logged.
pub extern "system" fn TerminateProcess(process: *mut c_void, code: u32) -> i32 {
    if process as isize == -1 {
        tracing::info!(code, from = %host::callers(), "title: terminates the process");
        // Compiled host pipelines kept for the next run, as at the title's
        // exit ([`exit`]).
        larp_gpu::pipeline::save_pipeline_cache();
    }
    host::terminate_process(process, code)
}

/// The pseudo handle of one of our modules: its address, never a real image.
fn handle(m: &HleModule) -> *mut c_void {
    m as *const HleModule as *mut c_void
}

/// The title's images and our console modules by name; `None` leaves the
/// name to the host, which only DLLs `HostPolicy` passes through get (as at
/// import binding); others fail. With `load`, a title DLL not mapped yet is
/// mapped now.
fn find_module(path: &str, load: bool) -> Option<*mut c_void> {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    // As the Windows loader does, a name without extension means a DLL.
    let file = if file.contains('.') {
        file.to_owned()
    } else {
        format!("{file}.dll")
    };
    // Loads go through the title DLL loader first: it waits for a DLL that
    // another thread is still initialising, as the Windows loader lock does.
    if load {
        match runtime::load_title_dll(&file) {
            Ok(Some(base)) => return Some(base as *mut c_void),
            Ok(None) => {}
            // Not the host: it would load the unpatched DLL from the title's folder.
            Err(error) => {
                tracing::error!(dll = file, %error, "title DLL: mapping failed");
                host::set_last_error(ERROR_MOD_NOT_FOUND);
                return Some(std::ptr::null_mut());
            }
        }
    }
    if let Some(base) = runtime::image_named(&file) {
        return Some(base as *mut c_void);
    }
    // DLLs the host has too are real host modules, whatever `--strict` says.
    let host_dll = HostPolicy::default().allows(&file);
    if !host_dll && let Some(m) = registry().iter().find(|m| m.serves(&file)) {
        if load {
            tracing::debug!(dll = file, "pseudo module: loaded");
        }
        return Some(handle(m));
    }
    if host_dll {
        return None;
    }
    // Any other host DLL (wininet, urlmon, ...) is beyond what we guard, and
    // the console does not have it.
    refuse(&file);
    host::set_last_error(ERROR_MOD_NOT_FOUND);
    Some(std::ptr::null_mut())
}

/// Logs a DLL name the title is refused, once.
fn refuse(file: &str) {
    static REFUSED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let file = file.to_ascii_lowercase();
    let mut refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
    if !refused.contains(&file) {
        tracing::warn!(dll = file, "host DLL: outside the host policy, refused");
        refused.push(file);
    }
}

/// The title's `main` arguments: the count and the vector the C runtime's
/// `__argc` and `__argv` would hold in a process of the title's own.
struct TitleArgs {
    argc: usize,
    argv: usize,
}

static TITLE_ARGS: std::sync::OnceLock<TitleArgs> = std::sync::OnceLock::new();

/// The title's executable and the arguments given for it. Set once, before
/// the title starts; without it the title reads ours from the host's C
/// runtime, where its first argument is our subcommand (the title compares
/// `argv[1]` alone with `-skipToIIS`, title+0x2216220).
pub fn set_title_args(exe: &std::path::Path, args: &[String]) {
    let strings: Vec<*mut std::ffi::c_char> = std::iter::once(exe.to_string_lossy().into_owned())
        .chain(args.iter().cloned())
        .filter_map(|arg| std::ffi::CString::new(arg).ok())
        .map(std::ffi::CString::into_raw)
        .collect();
    let argc = Box::leak(Box::new(strings.len() as i32));
    // The vector ends with a null pointer, as the C runtime's does.
    let vector: &'static mut [*mut std::ffi::c_char] = Box::leak(
        strings
            .into_iter()
            .chain(std::iter::once(std::ptr::null_mut()))
            .collect(),
    );
    let argv = Box::leak(Box::new(vector.as_mut_ptr()));
    let _ = TITLE_ARGS.set(TitleArgs {
        argc: std::ptr::from_mut(argc) as usize,
        argv: std::ptr::from_mut(argv) as usize,
    });
}

/// `int* __p___argc()`: the address of the title's argument count.
pub extern "C" fn __p___argc() -> *mut i32 {
    match TITLE_ARGS.get() {
        Some(args) => args.argc as *mut i32,
        None => host!("ucrtbase.dll", "__p___argc": extern "C" fn() -> *mut i32)(),
    }
}

/// `char*** __p___argv()`: the address of the title's argument vector.
pub extern "C" fn __p___argv() -> *mut *mut *mut std::ffi::c_char {
    match TITLE_ARGS.get() {
        Some(args) => args.argv as *mut *mut *mut std::ffi::c_char,
        None => {
            host!("ucrtbase.dll", "__p___argv": extern "C" fn() -> *mut *mut *mut std::ffi::c_char)()
        }
    }
}

/// `_register_thread_local_exe_atexit_callback`, which the title's C runtime
/// calls at its start with what runs the destructors of its executable's
/// thread-local objects: taken here and not handed to the host's C runtime.
/// That one keeps a single callback for the process and ends the process
/// at a second (`terminate`), and the host program's own start-up may have
/// registered one first (the build with the Tracy client does). The
/// title's is not called: it would run at the title's return from `main`,
/// where the process ends.
pub extern "C" fn _register_thread_local_exe_atexit_callback(_callback: usize) {}

const ERROR_MOD_NOT_FOUND: u32 = 126;
const ERROR_PROC_NOT_FOUND: u32 = 127;

/// The title's thread priorities, but for the lowest two, which become
/// "below normal" (ported from our AMD VIctory fork, its default since 1 Dec on an
/// RX 7900 XTX + Ryzen 7 7800X3D). Six of the title's threads run at "idle";
/// on the console they have what the rest of the title leaves of its cores.
/// A PC's processors are also wanted by other programs and by the layer's
/// own workers: with every one of them busy such a thread ran once in four
/// seconds or so, and the loading that waits for it with it (loads seen done
/// 1.1 s late on average, 4.8 s at worst). `LARP_TITLE_PRIORITIES=0`: as the
/// title sets them.
fn title_priority(asked: i32) -> i32 {
    const IDLE: i32 = -15;
    const LOWEST: i32 = -2;
    const BELOW_NORMAL: i32 = -1;
    match asked {
        IDLE..=LOWEST => BELOW_NORMAL,
        other => other,
    }
}

/// The title's "above normal" and "highest" threads normally run at
/// normal priority so the other work needed for a frame gets CPU time.
/// Compatibility mode or `LARP_TITLE_PRIORITY_CAP=0` restores the requested
/// priorities. "Time critical" (the title's audio) is always left as asked.
///
/// Asked at every call, so that `LARP_AB` naming it (diagnostics builds)
/// turns it while the title runs; the threads that have their priority
/// already are capped or given it back by [`title_priorities`].
fn title_capped() -> bool {
    larp_gpu::asked!("LARP_TITLE_PRIORITY_CAP")
}

/// The two optional measurements separate the title's requests for
/// "highest" from the ones for "above normal". They have no effect when
/// the cap is off, including in the uncapped phase of a diagnostics A/B.
#[derive(Clone, Copy)]
enum PriorityTrial {
    None,
    Highest,
    Below,
}

fn limit_priority(priority: i32, cap: bool, trial: PriorityTrial) -> i32 {
    match (cap, priority, trial) {
        (true, 1, PriorityTrial::Highest) => 1,
        (true, 2, PriorityTrial::Below) => -1,
        (true, 1..=2, _) => 0,
        _ => priority,
    }
}

fn capped(priority: i32, cap: bool) -> i32 {
    static MODE: std::sync::OnceLock<PriorityTrial> = std::sync::OnceLock::new();
    let trial = *MODE.get_or_init(|| match std::env::var("LARP_PRIORITY_TRIAL").as_deref() {
        Ok("highest") => PriorityTrial::Highest,
        Ok("below") => PriorityTrial::Below,
        _ => PriorityTrial::None,
    });
    limit_priority(priority, cap, trial)
}

/// [`title_priority`], and [`capped`] over it.
pub extern "system" fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32 {
    static AS_SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let as_set = *AS_SET.get_or_init(|| std::env::var_os("LARP_TITLE_PRIORITIES").is_some_and(|v| v == "0"));
    let asked = priority;
    let priority = if as_set { priority } else { title_priority(priority) };
    #[cfg(feature = "diagnostics")]
    keep_priority(thread, priority);
    let effective = capped(priority, title_capped());
    super::placement::requested_priority(thread, asked, effective);
    // SAFETY: the title passes a thread handle.
    unsafe { windows_sys::Win32::System::Threading::SetThreadPriority(thread, effective) }
}

/// The threads the title gave a priority, while `LARP_AB` names the cap: a
/// handle of ours on each and the priority it asked for last (after
/// [`title_priority`]), for [`title_priorities`] to cap or give back while
/// the title runs.
#[cfg(feature = "diagnostics")]
static PRIORITIES: std::sync::Mutex<Vec<(isize, i32)>> = std::sync::Mutex::new(Vec::new());

/// With `LARP_AB` naming the cap: keeps a handle on `thread` with the
/// priority the title asked for ([`PRIORITIES`]), and starts the thread that
/// caps the priorities and gives them back as the phases turn. Nothing in
/// any other run.
#[cfg(feature = "diagnostics")]
fn keep_priority(thread: *mut c_void, priority: i32) {
    use windows_sys::Win32::Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetThreadId};
    if larp_gpu::switched("LARP_TITLE_PRIORITY_CAP").is_none() {
        return;
    }
    // SAFETY: the title passes a thread handle (its own pseudo handle as a
    // rule); the copy is ours and is kept for the run.
    let ours = unsafe {
        let mut ours: HANDLE = std::ptr::null_mut();
        let process = GetCurrentProcess();
        if DuplicateHandle(process, thread, process, &mut ours, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
            return;
        }
        ours
    };
    // SAFETY: a plain query of a live handle.
    let id = unsafe { GetThreadId(ours) };
    let mut kept = PRIORITIES.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: as above.
    match kept.iter_mut().find(|(known, _)| id != 0 && unsafe { GetThreadId(*known as HANDLE) } == id) {
        Some(known) => {
            known.1 = priority;
            // SAFETY: the copy made above, not kept.
            unsafe { CloseHandle(ours) };
        }
        None => kept.push((ours as isize, priority)),
    }
    drop(kept);
    static WATCH: std::sync::Once = std::sync::Once::new();
    WATCH.call_once(|| {
        let watch = || {
            let mut applied = title_capped();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let now = title_capped();
                if now != applied {
                    applied = now;
                    let threads = title_priorities(now);
                    tracing::info!(threads, capped = now, "thread priorities: the title's capped or given back at an A/B phase's turn");
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("larp-priorities".into()).spawn(watch) {
            tracing::warn!(error = %e, "thread priorities: no thread to cap the title's and give them back; the A/B changes new calls only");
        }
    });
}

/// Puts on every thread the title gave a priority what it asked for, capped
/// when `cap` ([`capped`]). How many threads took it.
#[cfg(feature = "diagnostics")]
fn title_priorities(cap: bool) -> usize {
    use windows_sys::Win32::Foundation::HANDLE;
    let kept = PRIORITIES.lock().unwrap_or_else(|e| e.into_inner());
    kept.iter()
        // SAFETY: handles of ours on the title's threads; a thread that has
        // ended refuses, which is counted as not taken.
        .filter(|&&(thread, priority)| unsafe {
            windows_sys::Win32::System::Threading::SetThreadPriority(thread as HANDLE, capped(priority, cap)) != 0
        })
        .count()
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "kernel",
        dlls: &[
            "kernel32.dll",
            "kernelbase.dll",
            "api-ms-win-core-libraryloader-*",
            "api-ms-win-core-processthreads-*",
            "api-ms-win-core-debug-*",
            "api-ms-win-core-errorhandling-*",
            "api-ms-win-core-windowserrorreporting-*",
            "api-ms-win-crt-runtime-*",
        ],
        exports: vec![
            hle_export!(GetModuleHandleW),
            hle_export!(GetModuleHandleA),
            hle_export!(GetModuleFileNameW),
            hle_export!(GetModuleFileNameA),
            hle_export!(LoadLibraryExA),
            hle_export!(LoadLibraryExW),
            hle_export!(LoadLibraryA),
            hle_export!(LoadLibraryW),
            hle_export!(GetProcAddress),
            hle_export!(FreeLibrary),
            hle_export!(DisableThreadLibraryCalls),
            hle_export!(OutputDebugStringA),
            hle_export!(OutputDebugStringW),
            hle_export!(exit),
            hle_export!(abort),
            hle_export!(terminate),
            hle_export!(_invalid_parameter_noinfo_noreturn),
            hle_export!(TerminateProcess),
            hle_export!(SetThreadPriority),
            hle_export!(SetUnhandledExceptionFilter),
            hle_export!(WerRegisterFile),
            hle_export!(WerUnregisterFile),
            hle_export!(__p___argc),
            hle_export!(__p___argv),
            hle_export!(_register_thread_local_exe_atexit_callback),
        ],
    }
}

/// The return addresses above the caller, as `module+rva`, for logs.
#[cfg(feature = "diagnostics")]
pub(crate) fn callers() -> String {
    host::callers()
}

mod host {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{FreeLibrary, SetLastError};
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    use windows_sys::Win32::System::LibraryLoader::{
        DisableThreadLibraryCalls, GetModuleFileNameA, GetModuleFileNameW, GetModuleHandleA,
        GetModuleHandleW, GetProcAddress, LoadLibraryExA, LoadLibraryExW,
    };
    use windows_sys::Win32::System::Threading::TerminateProcess;

    unsafe extern "C" {
        #[link_name = "exit"]
        fn crt_exit(code: i32) -> !;
        #[link_name = "abort"]
        fn crt_abort() -> !;
    }

    // SAFETY (every function): forwarding the title's own arguments to the
    // host API of the same name.

    pub(super) fn get_module_handle_w(name: *const u16) -> *mut c_void {
        // SAFETY: see above.
        unsafe { GetModuleHandleW(name) }
    }

    pub(super) fn get_module_handle_a(name: *const u8) -> *mut c_void {
        // SAFETY: see above.
        unsafe { GetModuleHandleA(name) }
    }

    pub(super) fn get_module_file_name_w(module: *mut c_void, out: *mut u16, size: u32) -> u32 {
        // SAFETY: see above.
        unsafe { GetModuleFileNameW(module, out, size) }
    }

    pub(super) fn get_module_file_name_a(module: *mut c_void, out: *mut u8, size: u32) -> u32 {
        // SAFETY: see above.
        unsafe { GetModuleFileNameA(module, out, size) }
    }

    pub(super) fn set_last_error(code: u32) {
        // SAFETY: see above.
        unsafe { SetLastError(code) }
    }

    pub(super) fn load_library_ex_a(name: *const u8, file: *mut c_void, flags: u32) -> *mut c_void {
        // SAFETY: see above.
        unsafe { LoadLibraryExA(name, file, flags) }
    }

    pub(super) fn load_library_ex_w(
        name: *const u16,
        file: *mut c_void,
        flags: u32,
    ) -> *mut c_void {
        // SAFETY: see above.
        unsafe { LoadLibraryExW(name, file, flags) }
    }

    pub(super) fn get_proc_address(module: *mut c_void, name: *const u8) -> *mut c_void {
        // SAFETY: see above.
        unsafe { GetProcAddress(module, name) }.map_or(std::ptr::null_mut(), |f| f as *mut c_void)
    }

    pub(super) fn free_library(module: *mut c_void) -> i32 {
        // SAFETY: see above.
        unsafe { FreeLibrary(module) }
    }

    pub(super) fn disable_thread_library_calls(module: *mut c_void) -> i32 {
        match larp_loader::disable_thread_calls(module as usize) {
            Some(done) => i32::from(done),
            // SAFETY: see above.
            None => unsafe { DisableThreadLibraryCalls(module) },
        }
    }

    pub(super) fn exit(code: i32) -> ! {
        // SAFETY: see above.
        unsafe { crt_exit(code) }
    }

    pub(super) fn abort() -> ! {
        // SAFETY: see above.
        unsafe { crt_abort() }
    }

    pub(super) fn terminate_process(process: *mut c_void, code: u32) -> i32 {
        // SAFETY: see above.
        unsafe { TerminateProcess(process, code) }
    }

    pub(super) fn set_unhandled_exception_filter(filter: extern "system" fn(*const c_void) -> i32) {
        // SAFETY: our filter takes the exception pointers as an opaque pointer.
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(
                std::mem::transmute::<
                    extern "system" fn(*const c_void) -> i32,
                    windows_sys::Win32::System::Diagnostics::Debug::LPTOP_LEVEL_EXCEPTION_FILTER,
                >(filter),
            )
        };
    }

    pub(super) fn report_unhandled(info: *const c_void) {
        // SAFETY: the system's exception pointers, passed to the filter.
        unsafe { larp_loader::report_unhandled(info.cast()) };
    }

    pub(super) fn note_title_output(line: &str) {
        larp_loader::note_title_output(line);
    }

    /// Our caller's callers, as `module+rva`.
    pub(super) fn callers() -> String {
        let mut frames = [std::ptr::null_mut(); 12];
        // SAFETY: fills at most `frames.len()` return addresses.
        let n = unsafe {
            RtlCaptureStackBackTrace(
                2,
                frames.len() as u32,
                frames.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        let names: Vec<_> = frames[..usize::from(n)]
            .iter()
            .map(|&f| larp_loader::locate(f as usize))
            .collect();
        names.join(" < ")
    }
}

#[cfg(test)]
mod crash_report_file_tests {
    use super::{WerRegisterFile, WerUnregisterFile};
    use crate::registry::lookup;

    /// Registering and unregistering succeed without reaching the host,
    /// for every DLL name a title can import them from.
    #[test]
    fn crash_report_files_are_ours_and_succeed() {
        let path: Vec<u16> = "D:\\crash\\extra.txt\0".encode_utf16().collect();
        assert_eq!(WerRegisterFile(path.as_ptr(), 2, 0), 0);
        assert_eq!(WerRegisterFile(path.as_ptr(), 2, 0), 0, "again");
        assert_eq!(WerUnregisterFile(path.as_ptr()), 0);
        assert_eq!(WerRegisterFile(std::ptr::null(), 2, 0), 0);
        for dll in [
            "kernel32.dll",
            "KERNELBASE.dll",
            "api-ms-win-core-windowserrorreporting-l1-1-0.dll",
            "api-ms-win-core-windowserrorreporting-l1-1-1.dll",
        ] {
            assert_eq!(
                lookup(dll, "WerRegisterFile"),
                Some(WerRegisterFile as *const () as usize),
                "{dll}"
            );
            assert_eq!(
                lookup(dll, "WerUnregisterFile"),
                Some(WerUnregisterFile as *const () as usize),
                "{dll}"
            );
        }
    }
}

#[cfg(test)]
mod title_priority_tests {
    use super::{PriorityTrial, limit_priority, title_priority};

    /// The cap makes "above normal" and "highest" normal and nothing else;
    /// without it every priority is as asked.
    #[test]
    fn the_cap_takes_above_normal_and_highest_to_normal() {
        let asked = [-15, -2, -1, 0, 1, 2, 15];
        assert_eq!(asked.map(|p| limit_priority(p, true, PriorityTrial::None)), [-15, -2, -1, 0, 0, 0, 15]);
        assert_eq!(asked.map(|p| limit_priority(p, false, PriorityTrial::None)), asked);
    }

    #[test]
    fn trials_change_only_the_specified_requests_while_capped() {
        let asked = [-15, -2, -1, 0, 1, 2, 15];
        assert_eq!(asked.map(|p| limit_priority(p, true, PriorityTrial::Highest)), [-15, -2, -1, 0, 1, 0, 15]);
        assert_eq!(asked.map(|p| limit_priority(p, true, PriorityTrial::Below)), [-15, -2, -1, 0, 0, -1, 15]);
        for trial in [PriorityTrial::Highest, PriorityTrial::Below] {
            assert_eq!(asked.map(|p| limit_priority(p, false, trial)), asked);
        }
    }

    #[test]
    fn the_two_lowest_become_below_normal_and_the_rest_stay() {
        assert_eq!(title_priority(-15), -1);
        assert_eq!(title_priority(-2), -1);
        assert_eq!(title_priority(-1), -1);
        assert_eq!(title_priority(0), 0);
        assert_eq!(title_priority(2), 2);
        assert_eq!(title_priority(15), 15);
    }
}
