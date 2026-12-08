//! The debug help library (`dbghelp.dll`) is the host's: titles load it by
//! name to write a minidump of themselves when they crash. Its symbol
//! search, though, reaches the network when a search path names a symbol
//! server (`srv*..`, `symsrv*..`, an `http` URL or a share), and with no
//! path it takes one from the PC's `_NT_SYMBOL_PATH`, which developers
//! often point at a public symbol server. A console has no symbol servers:
//! a title that sets up symbol search gets a path of local folders only.
//! Minidumps are unchanged.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use crate::{HleModule, hle_export};

/// The host's `dbghelp.dll` export `$name`, of type `$ty`.
macro_rules! dbghelp {
    ($name:literal: $ty:ty) => {{
        static F: OnceLock<Option<usize>> = OnceLock::new();
        // SAFETY: the host's export of that name, of this type.
        F.get_or_init(|| crate::host::function("dbghelp.dll", $name))
            .map(|f| unsafe { std::mem::transmute::<usize, $ty>(f) })
    }};
}

/// Whether one entry of a search path (between `;`) stays on this PC: no
/// symbol server or cache chain (`*`), no URL, no share (two leading
/// separators, either kind) and no NT prefix (`\??\`, which can name a
/// share too).
fn local_entry(entry: &[u32]) -> bool {
    let is = |c: u32, ch: char| c == ch as u32;
    let sep = |c: u32| is(c, '\\') || is(c, '/');
    let trimmed: Vec<u32> = {
        let start = entry.iter().position(|&c| !is(c, ' ')).unwrap_or(entry.len());
        let end = entry.iter().rposition(|&c| !is(c, ' ')).map_or(start, |e| e + 1);
        entry[start..end.max(start)].to_vec()
    };
    let e = &trimmed[..];
    !e.is_empty()
        && !e.iter().any(|&c| is(c, '*'))
        && !e.windows(3).any(|w| is(w[0], ':') && sep(w[1]) && sep(w[2]))
        && !(e.len() >= 2 && sep(e[0]) && sep(e[1]))
        && !(e.len() >= 4 && sep(e[0]) && is(e[1], '?') && is(e[2], '?') && sep(e[3]))
}

/// `path` with every entry that could leave the PC taken out, `;` between
/// those kept (characters as `u32`: narrow or wide). Never empty: with
/// nothing kept it is the current folder (`.`), as the library could read
/// an empty path as "none" and take the PC's symbol path instead.
fn local_only<T: Copy + Into<u32> + From<u8>>(path: &[T]) -> Vec<T> {
    let mut out = Vec::with_capacity(path.len());
    for entry in path.split(|&c| c.into() == u32::from(b';')) {
        let wide: Vec<u32> = entry.iter().map(|&c| c.into()).collect();
        if local_entry(&wide) {
            if !out.is_empty() {
                out.push(T::from(b';'));
            }
            out.extend_from_slice(entry);
        }
    }
    if out.is_empty() {
        out.push(T::from(b'.'));
    }
    out
}

/// The library's secure mode (`SYMOPT_SECURE`): it fetches nothing across
/// the machine's boundary, whatever path or server a later call names
/// (`SymFindFileInPath`, the symbol server functions). It cannot be turned
/// off once on, and it changes nothing for minidumps or local symbols.
fn secure() {
    const SYMOPT_SECURE: u32 = 0x0004_0000;
    let get = dbghelp!("SymGetOptions": extern "system" fn() -> u32);
    let set = dbghelp!("SymSetOptions": extern "system" fn(u32) -> u32);
    if let (Some(get), Some(set)) = (get, set) {
        set(get() | SYMOPT_SECURE);
    }
}

/// What the library would search with no path given (the current folder,
/// then `_NT_SYMBOL_PATH` and `_NT_ALTERNATE_SYMBOL_PATH`), local entries
/// only, NUL-terminated.
fn default_path() -> Vec<u16> {
    let mut all: Vec<u16> = ".".encode_utf16().collect();
    for name in ["_NT_SYMBOL_PATH", "_NT_ALTERNATE_SYMBOL_PATH"] {
        if let Some(value) = std::env::var_os(name) {
            all.push(u16::from(b';'));
            all.extend(std::os::windows::ffi::OsStrExt::encode_wide(value.as_os_str()));
        }
    }
    let mut path = local_only(&all);
    path.push(0);
    path
}

fn narrow_path(path: *const c_char) -> Vec<u8> {
    // SAFETY: the title passes a NUL-terminated string.
    let mut out = local_only(unsafe { CStr::from_ptr(path) }.to_bytes());
    out.push(0);
    out
}

fn wide_path(path: *const u16) -> Vec<u16> {
    // SAFETY: the title passes a NUL-terminated string.
    let mut out = local_only(unsafe {
        let len = (0..).take_while(|&i| *path.add(i) != 0).count();
        std::slice::from_raw_parts(path, len)
    });
    out.push(0);
    out
}

fn note(path: &str) {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| tracing::info!(path, "title: symbol search set up, local folders only"));
}

type InitW = extern "system" fn(*mut c_void, *const u16, i32) -> i32;
type InitA = extern "system" fn(*mut c_void, *const c_char, i32) -> i32;
type SetW = extern "system" fn(*mut c_void, *const u16) -> i32;
type SetA = extern "system" fn(*mut c_void, *const c_char) -> i32;

pub extern "system" fn SymInitializeW(process: *mut c_void, path: *const u16, invade: i32) -> i32 {
    secure();
    let path = if path.is_null() { default_path() } else { wide_path(path) };
    note(&String::from_utf16_lossy(&path[..path.len() - 1]));
    dbghelp!("SymInitializeW": InitW).map_or(0, |f| f(process, path.as_ptr(), invade))
}

/// See [`SymInitializeW`]; no path is the wide default.
pub extern "system" fn SymInitialize(process: *mut c_void, path: *const c_char, invade: i32) -> i32 {
    if path.is_null() {
        return SymInitializeW(process, std::ptr::null(), invade);
    }
    secure();
    let path = narrow_path(path);
    note(&String::from_utf8_lossy(&path[..path.len() - 1]));
    dbghelp!("SymInitialize": InitA).map_or(0, |f| f(process, path.as_ptr().cast(), invade))
}

pub extern "system" fn SymSetSearchPathW(process: *mut c_void, path: *const u16) -> i32 {
    secure();
    let path = if path.is_null() { default_path() } else { wide_path(path) };
    note(&String::from_utf16_lossy(&path[..path.len() - 1]));
    dbghelp!("SymSetSearchPathW": SetW).map_or(0, |f| f(process, path.as_ptr()))
}

/// See [`SymSetSearchPathW`].
pub extern "system" fn SymSetSearchPath(process: *mut c_void, path: *const c_char) -> i32 {
    if path.is_null() {
        return SymSetSearchPathW(process, std::ptr::null());
    }
    secure();
    let path = narrow_path(path);
    note(&String::from_utf8_lossy(&path[..path.len() - 1]));
    dbghelp!("SymSetSearchPath": SetA).map_or(0, |f| f(process, path.as_ptr().cast()))
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "symbols",
        dlls: &["dbghelp.dll"],
        exports: vec![
            hle_export!(SymInitialize),
            hle_export!(SymInitializeW),
            hle_export!(SymSetSearchPath),
            hle_export!(SymSetSearchPathW),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(path: &str) -> String {
        String::from_utf8(local_only(path.as_bytes())).unwrap()
    }

    #[test]
    fn symbol_servers_urls_and_shares_are_taken_out() {
        // Nothing kept: the current folder, never an empty path.
        assert_eq!(local(r"srv*C:\sym*https://msdl.example/download/symbols"), ".");
        assert_eq!(local(r"\\server\s; ;"), ".");
        assert_eq!(local(r"C:\game;srv*C:\sym*https://s.example;D:\pdb"), r"C:\game;D:\pdb");
        assert_eq!(local(r"symsrv*symsrv.dll*C:\s*http://x;cache*C:\c;.\pdb"), r".\pdb");
        assert_eq!(local(r"\\server\symbols;\/server\s;//server/s;E:\s"), r"E:\s");
        assert_eq!(local(r"\??\UNC\server\s;http://x/s;file://server/s;F:\s"), r"F:\s");
        assert_eq!(local(r" . ; C:\a "), r" . ; C:\a ");
        assert_eq!(local(""), ".");
        let wide: Vec<u16> = r"srv*x*https://y;C:\z".encode_utf16().collect();
        assert_eq!(String::from_utf16(&local_only(&wide)).unwrap(), r"C:\z");
    }

    #[test]
    fn the_default_path_starts_here_and_is_local() {
        let path = default_path();
        assert_eq!(path.last(), Some(&0));
        let text = String::from_utf16_lossy(&path[..path.len() - 1]);
        assert!(text.starts_with('.'), "{text}");
        assert!(!text.contains('*') && !text.contains("://"), "{text}");
    }

    #[test]
    fn symbol_search_set_up_is_ours_and_minidumps_are_the_hosts() {
        for name in ["SymInitialize", "SymInitializeW", "SymSetSearchPath", "SymSetSearchPathW"] {
            assert!(crate::registry::lookup("DbgHelp.dll", name).is_some(), "{name}");
        }
        assert_eq!(crate::registry::lookup("dbghelp.dll", "MiniDumpWriteDump"), None);
    }

    /// Setting up symbol search puts this process's library into its secure
    /// mode (nothing fetched across the machine's boundary), with a local
    /// path, even when the path asked for names only a symbol server.
    #[test]
    fn symbol_search_set_up_turns_on_secure_mode() {
        const SYMOPT_SECURE: u32 = 0x0004_0000;
        let get = dbghelp!("SymGetOptions": extern "system" fn() -> u32).expect("the host's dbghelp");
        let cleanup = dbghelp!("SymCleanup": extern "system" fn(*mut c_void) -> i32).unwrap();
        // A pseudo handle of our own, not this process: nothing is invaded.
        let session = 0x7a11 as *mut c_void;
        let path: Vec<u16> = "srv*C:\\sym*https://example.invalid/symbols\0".encode_utf16().collect();
        assert_ne!(SymInitializeW(session, path.as_ptr(), 0), 0);
        assert_ne!(get() & SYMOPT_SECURE, 0);
        let mut seen = [0u16; 260];
        let get_path = dbghelp!("SymGetSearchPathW": extern "system" fn(*mut c_void, *mut u16, u32) -> i32).unwrap();
        assert_ne!(get_path(session, seen.as_mut_ptr(), seen.len() as u32), 0);
        let len = seen.iter().position(|&c| c == 0).unwrap();
        assert_eq!(String::from_utf16_lossy(&seen[..len]), ".");
        cleanup(session);
    }
}
