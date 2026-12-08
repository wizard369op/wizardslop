//! Media Foundation is the host's (`mfplat.dll`, `mfreadwrite.dll` pass
//! through), except where a URL is opened: the host's would fetch `http`,
//! `rtsp` and other URLs over the network, past `modules::net`. Titles get
//! a source resolver proxy that opens local files only, with paths on our
//! virtual drives rewritten to their host folders, and forwards everything
//! else to the host's resolver; a source reader or a sink writer made from
//! a URL, and a file byte stream, have their URL or path checked and
//! rewritten the same way.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use super::files;
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
/// What Media Foundation answers for a URL scheme it has no handler for.
const UNSUPPORTED_SCHEME: HRESULT = 0xC00D_36C3_u32 as i32;

const IID_IUNKNOWN: [u8; 16] = guid(0x0000_0000, 0x0000, 0x0000, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_RESOLVER: [u8; 16] = guid(
    0xFBE5_A32D,
    0xA497,
    0x4B61,
    [0xBB, 0x85, 0x97, 0xB1, 0xA8, 0x48, 0xA6, 0xE3],
);

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6],
        d[7],
    ]
}

// The URL rule.

/// Where a resolver may read `url` from: `Ok` with the NUL-terminated
/// string to hand to the host, or `Err((scheme, host))` for anything that
/// is not a local file.
fn local(url: &[u16]) -> Result<Vec<u16>, (String, String)> {
    let text = String::from_utf16_lossy(url);
    let drive = |s: &str| {
        let b = s.as_bytes();
        b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
    };
    let host_of = |rest: &str| rest.split(['/', '\\']).next().unwrap_or("").to_string();
    let path = if let Some(rest) = text.strip_prefix(r"\\?\") {
        if !drive(rest) {
            return Err(("unc".into(), host_of(rest.trim_start_matches("UNC\\"))));
        }
        text.clone()
    } else if let Some(remote) = remote_path(&text) {
        return Err(("unc".into(), remote));
    } else if drive(&text) {
        text.clone()
    } else if let Some((scheme, rest)) = text.split_once(':').filter(|(s, _)| {
        s.len() > 1
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
    }) {
        let scheme = scheme.to_ascii_lowercase();
        let authority = rest.strip_prefix("//");
        if scheme != "file" {
            return Err((scheme, authority.map(host_of).unwrap_or_default()));
        }
        let path = match authority {
            Some(rest) => {
                let host = host_of(rest);
                if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                    return Err((scheme, host));
                }
                &rest[host.len()..]
            }
            None => rest,
        };
        let decoded = percent_decode(path).replace('/', "\\");
        // The path after the authority starts with one separator
        // (`file:///C:/..`); two make it a share (`file:////server/share`),
        // as does an NT prefix.
        if let Some(remote) = remote_path(&decoded) {
            return Err(("unc".into(), remote));
        }
        let path = decoded.trim_start_matches('\\').to_string();
        if !drive(&path) {
            // A local file without a drive: the host is given the decoded
            // path, not the URL, so it cannot read it differently.
            return Ok(with_nul(&decoded.encode_utf16().collect::<Vec<_>>()));
        }
        path
    } else {
        // A relative path, or one from the current drive's root.
        if let Some(remote) = remote_path(&text) {
            return Err(("unc".into(), remote));
        }
        return Ok(with_nul(url));
    };
    let wide: Vec<u16> = path.encode_utf16().collect();
    Ok(files::translate(&wide).unwrap_or_else(|| with_nul(&wide)))
}

/// The host a path without a drive could reach off the machine, if it
/// names one: a share (`\\server`, `//server`) or an NT path
/// (`\??\UNC\server`, `\??\GLOBALROOT\..`); an NT prefix is local only
/// before a drive letter.
/// Either separator counts, mixed too (`\/server`), as Windows reads them.
fn remote_path(path: &str) -> Option<String> {
    let path = path.replace('/', "\\");
    let first = |rest: &str| rest.split('\\').next().unwrap_or("").to_string();
    if let Some(rest) = path.strip_prefix(r"\\") {
        return Some(first(rest));
    }
    let rest = path.strip_prefix(r"\??\")?;
    let b = rest.as_bytes();
    let local = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    (!local).then(|| first(rest.strip_prefix("UNC\\").unwrap_or(rest)))
}

fn with_nul(s: &[u16]) -> Vec<u16> {
    s.iter().copied().chain([0]).collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (b[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The URL to give the host, or the refusal (logged once per scheme and
/// host).
fn checked(url: *const u16) -> Result<Vec<u16>, HRESULT> {
    if url.is_null() {
        return Err(E_POINTER);
    }
    // SAFETY: a NUL-terminated wide string from the title.
    let len = (0..)
        .take_while(|&i| unsafe { url.add(i).read() } != 0)
        .count();
    // SAFETY: as above, `len` characters before the NUL.
    let wide = unsafe { std::slice::from_raw_parts(url, len) };
    local(wide).map_err(|(scheme, host)| {
        static REFUSED: Mutex<Option<HashSet<(String, String)>>> = Mutex::new(None);
        let mut refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
        if refused
            .get_or_insert_with(HashSet::new)
            .insert((scheme.clone(), host.clone()))
        {
            tracing::warn!(
                scheme,
                host,
                "media: refused a URL that is not a local file"
            );
        }
        UNSUPPORTED_SCHEME
    })
}

// The proxy resolver.

/// The host's resolver, called through its method table.
#[repr(C)]
struct Host {
    vtable: *const usize,
}

impl Host {
    /// Method `n` of the host object, typed by the caller.
    unsafe fn method<F: Copy>(this: *mut Host, n: usize) -> F {
        // SAFETY: the caller names the slot's real signature; `this` is the
        // host's live resolver.
        unsafe { std::mem::transmute_copy(&*(*this).vtable.add(n)) }
    }
}

#[repr(C)]
pub struct Resolver {
    vtable: &'static Methods,
    host: *mut Host,
    refs: AtomicU32,
}

type Unknown = *mut c_void;

#[repr(C)]
struct Methods {
    query_interface:
        extern "system" fn(*mut Resolver, *const [u8; 16], *mut *mut c_void) -> HRESULT,
    add_ref: extern "system" fn(*mut Resolver) -> u32,
    release: extern "system" fn(*mut Resolver) -> u32,
    create_from_url: extern "system" fn(
        *mut Resolver,
        *const u16,
        u32,
        Unknown,
        *mut u32,
        *mut Unknown,
    ) -> HRESULT,
    create_from_stream: extern "system" fn(
        *mut Resolver,
        Unknown,
        *const u16,
        u32,
        Unknown,
        *mut u32,
        *mut Unknown,
    ) -> HRESULT,
    begin_from_url: extern "system" fn(
        *mut Resolver,
        *const u16,
        u32,
        Unknown,
        *mut Unknown,
        Unknown,
        Unknown,
    ) -> HRESULT,
    end_from_url: extern "system" fn(*mut Resolver, Unknown, *mut u32, *mut Unknown) -> HRESULT,
    begin_from_stream: extern "system" fn(
        *mut Resolver,
        Unknown,
        *const u16,
        u32,
        Unknown,
        *mut Unknown,
        Unknown,
        Unknown,
    ) -> HRESULT,
    end_from_stream: extern "system" fn(*mut Resolver, Unknown, *mut u32, *mut Unknown) -> HRESULT,
    cancel: extern "system" fn(*mut Resolver, Unknown) -> HRESULT,
}

static METHODS: Methods = Methods {
    query_interface,
    add_ref,
    release,
    create_from_url,
    create_from_stream,
    begin_from_url,
    end_from_url,
    begin_from_stream,
    end_from_stream,
    cancel,
};

fn host(this: *mut Resolver) -> *mut Host {
    // SAFETY: title code calls methods on a proxy we made, alive until its
    // last release.
    unsafe { (*this).host }
}

/// Only the resolver's own interfaces: anything else could hand out the
/// host object unguarded.
extern "system" fn query_interface(
    this: *mut Resolver,
    iid: *const [u8; 16],
    out: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    let iid = unsafe { *iid };
    let found = iid == IID_IUNKNOWN || iid == IID_RESOLVER;
    // SAFETY: checked non-null.
    unsafe {
        out.write(if found {
            this.cast()
        } else {
            std::ptr::null_mut()
        })
    };
    if !found {
        return E_NOINTERFACE;
    }
    add_ref(this);
    S_OK
}

extern "system" fn add_ref(this: *mut Resolver) -> u32 {
    // SAFETY: as in `host`.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "system" fn release(this: *mut Resolver) -> u32 {
    // SAFETY: as in `host`.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: made by `MFCreateSourceResolver`; this was the last
        // reference, to the proxy and to the host object it holds.
        let proxy = unsafe { Box::from_raw(this) };
        // SAFETY: slot 2 is `Release`.
        let release: extern "system" fn(*mut Host) -> u32 = unsafe { Host::method(proxy.host, 2) };
        release(proxy.host);
    }
    left
}

extern "system" fn create_from_url(
    this: *mut Resolver,
    url: *const u16,
    flags: u32,
    props: Unknown,
    kind: *mut u32,
    object: *mut Unknown,
) -> HRESULT {
    let url = match checked(url) {
        Ok(url) => url,
        Err(error) => {
            if !object.is_null() {
                // SAFETY: the title's out parameter.
                unsafe { object.write(std::ptr::null_mut()) };
            }
            return error;
        }
    };
    let host = host(this);
    // SAFETY: slot 3 is `CreateObjectFromURL`.
    let f: extern "system" fn(
        *mut Host,
        *const u16,
        u32,
        Unknown,
        *mut u32,
        *mut Unknown,
    ) -> HRESULT = unsafe { Host::method(host, 3) };
    f(host, url.as_ptr(), flags, props, kind, object)
}

extern "system" fn begin_from_url(
    this: *mut Resolver,
    url: *const u16,
    flags: u32,
    props: Unknown,
    cookie: *mut Unknown,
    callback: Unknown,
    state: Unknown,
) -> HRESULT {
    let url = match checked(url) {
        Ok(url) => url,
        Err(error) => return error,
    };
    let host = host(this);
    // SAFETY: slot 5 is `BeginCreateObjectFromURL`.
    let f: extern "system" fn(
        *mut Host,
        *const u16,
        u32,
        Unknown,
        *mut Unknown,
        Unknown,
        Unknown,
    ) -> HRESULT = unsafe { Host::method(host, 5) };
    f(host, url.as_ptr(), flags, props, cookie, callback, state)
}

extern "system" fn create_from_stream(
    this: *mut Resolver,
    stream: Unknown,
    url: *const u16,
    flags: u32,
    props: Unknown,
    kind: *mut u32,
    object: *mut Unknown,
) -> HRESULT {
    let host = host(this);
    // SAFETY: slot 4 is `CreateObjectFromByteStream`; the URL is only a
    // hint for picking a handler.
    let f: extern "system" fn(
        *mut Host,
        Unknown,
        *const u16,
        u32,
        Unknown,
        *mut u32,
        *mut Unknown,
    ) -> HRESULT = unsafe { Host::method(host, 4) };
    f(host, stream, url, flags, props, kind, object)
}

extern "system" fn end_from_url(
    this: *mut Resolver,
    result: Unknown,
    kind: *mut u32,
    object: *mut Unknown,
) -> HRESULT {
    let host = host(this);
    // SAFETY: slot 6 is `EndCreateObjectFromURL`.
    let f: extern "system" fn(*mut Host, Unknown, *mut u32, *mut Unknown) -> HRESULT =
        unsafe { Host::method(host, 6) };
    f(host, result, kind, object)
}

#[allow(clippy::too_many_arguments)]
extern "system" fn begin_from_stream(
    this: *mut Resolver,
    stream: Unknown,
    url: *const u16,
    flags: u32,
    props: Unknown,
    cookie: *mut Unknown,
    callback: Unknown,
    state: Unknown,
) -> HRESULT {
    let host = host(this);
    // SAFETY: slot 7 is `BeginCreateObjectFromByteStream`.
    let f: extern "system" fn(
        *mut Host,
        Unknown,
        *const u16,
        u32,
        Unknown,
        *mut Unknown,
        Unknown,
        Unknown,
    ) -> HRESULT = unsafe { Host::method(host, 7) };
    f(host, stream, url, flags, props, cookie, callback, state)
}

extern "system" fn end_from_stream(
    this: *mut Resolver,
    result: Unknown,
    kind: *mut u32,
    object: *mut Unknown,
) -> HRESULT {
    let host = host(this);
    // SAFETY: slot 8 is `EndCreateObjectFromByteStream`.
    let f: extern "system" fn(*mut Host, Unknown, *mut u32, *mut Unknown) -> HRESULT =
        unsafe { Host::method(host, 8) };
    f(host, result, kind, object)
}

extern "system" fn cancel(this: *mut Resolver, cookie: Unknown) -> HRESULT {
    let host = host(this);
    // SAFETY: slot 9 is `CancelObjectCreation`.
    let f: extern "system" fn(*mut Host, Unknown) -> HRESULT = unsafe { Host::method(host, 9) };
    f(host, cookie)
}

/// The host's resolver behind our proxy.
pub extern "system" fn MFCreateSourceResolver(out: *mut *mut Resolver) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    static CREATE: OnceLock<Option<usize>> = OnceLock::new();
    let Some(create) =
        *CREATE.get_or_init(|| crate::host::function("mfplat.dll", "MFCreateSourceResolver"))
    else {
        return UNSUPPORTED_SCHEME;
    };
    // SAFETY: the host's `MFCreateSourceResolver(IMFSourceResolver**)`.
    let create: extern "system" fn(*mut *mut Host) -> HRESULT =
        unsafe { std::mem::transmute(create) };
    let mut host = std::ptr::null_mut();
    let hr = create(&mut host);
    if hr < 0 || host.is_null() {
        return hr;
    }
    let proxy = Box::new(Resolver {
        vtable: &METHODS,
        host,
        refs: AtomicU32::new(1),
    });
    // SAFETY: checked non-null.
    unsafe { out.write(Box::into_raw(proxy)) };
    S_OK
}

/// A source reader opens its URL with the host's own resolver, inside
/// `mfreadwrite.dll`, past our proxy: the URL is checked and rewritten here
/// as the proxy does (network URLs refused with the same error, paths on
/// our virtual drives turned into their host folders), then the host's
/// reader opens what is left.
pub extern "system" fn MFCreateSourceReaderFromURL(
    url: *const u16,
    attributes: Unknown,
    out: *mut Unknown,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let url = match checked(url) {
        Ok(url) => url,
        Err(error) => {
            // SAFETY: checked non-null; the title's out parameter.
            unsafe { out.write(std::ptr::null_mut()) };
            return error;
        }
    };
    static CREATE: OnceLock<Option<usize>> = OnceLock::new();
    let Some(create) = *CREATE
        .get_or_init(|| crate::host::function("mfreadwrite.dll", "MFCreateSourceReaderFromURL"))
    else {
        // SAFETY: as above.
        unsafe { out.write(std::ptr::null_mut()) };
        return UNSUPPORTED_SCHEME;
    };
    // SAFETY: the host's `MFCreateSourceReaderFromURL(LPCWSTR,
    // IMFAttributes*, IMFSourceReader**)`.
    let create: extern "system" fn(*const u16, Unknown, *mut Unknown) -> HRESULT =
        unsafe { std::mem::transmute(create) };
    create(url.as_ptr(), attributes, out)
}

/// The host's `dll!name`, looked up once per call site.
fn host_function(cell: &'static OnceLock<Option<usize>>, dll: &str, name: &str) -> Option<usize> {
    *cell.get_or_init(|| crate::host::function(dll, name))
}

/// A byte stream over a file: its path is checked and rewritten as the
/// resolver's URLs are (a share is refused with the same error and a null
/// stream; a path on our virtual drives opens its host folder's file).
pub extern "system" fn MFCreateFile(
    access: u32,
    open: u32,
    flags: u32,
    path: *const u16,
    out: *mut Unknown,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY (both writes): checked non-null; the title's out parameter.
    let path = match checked(path) {
        Ok(path) => path,
        Err(error) => {
            unsafe { out.write(std::ptr::null_mut()) };
            return error;
        }
    };
    static CREATE: OnceLock<Option<usize>> = OnceLock::new();
    let Some(create) = host_function(&CREATE, "mfplat.dll", "MFCreateFile") else {
        unsafe { out.write(std::ptr::null_mut()) };
        return UNSUPPORTED_SCHEME;
    };
    // SAFETY: the host's `MFCreateFile(MF_FILE_ACCESSMODE, MF_FILE_OPENMODE,
    // MF_FILE_FLAGS, LPCWSTR, IMFByteStream**)`.
    let create: extern "system" fn(u32, u32, u32, *const u16, *mut Unknown) -> HRESULT =
        unsafe { std::mem::transmute(create) };
    create(access, open, flags, path.as_ptr(), out)
}

/// See [`MFCreateFile`]; a refused path fails the call itself, so the
/// callback is never called.
pub extern "system" fn MFBeginCreateFile(
    access: u32,
    open: u32,
    flags: u32,
    path: *const u16,
    callback: Unknown,
    state: Unknown,
    cancel: *mut Unknown,
) -> HRESULT {
    let refuse = |error| {
        if !cancel.is_null() {
            // SAFETY: the title's optional out parameter.
            unsafe { cancel.write(std::ptr::null_mut()) };
        }
        error
    };
    let path = match checked(path) {
        Ok(path) => path,
        Err(error) => return refuse(error),
    };
    static BEGIN: OnceLock<Option<usize>> = OnceLock::new();
    let Some(begin) = host_function(&BEGIN, "mfplat.dll", "MFBeginCreateFile") else {
        return refuse(UNSUPPORTED_SCHEME);
    };
    // SAFETY: the host's `MFBeginCreateFile(MF_FILE_ACCESSMODE,
    // MF_FILE_OPENMODE, MF_FILE_FLAGS, LPCWSTR, IMFAsyncCallback*, IUnknown*,
    // IUnknown**)`.
    let begin: extern "system" fn(u32, u32, u32, *const u16, Unknown, Unknown, *mut Unknown) -> HRESULT =
        unsafe { std::mem::transmute(begin) };
    begin(access, open, flags, path.as_ptr(), callback, state, cancel)
}

/// A sink writer's output URL is checked and rewritten as the resolver's
/// are. Without a URL (writing to a byte stream the title made) it is
/// handed on as is.
pub extern "system" fn MFCreateSinkWriterFromURL(
    url: *const u16,
    stream: Unknown,
    attributes: Unknown,
    out: *mut Unknown,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let url = if url.is_null() {
        None
    } else {
        match checked(url) {
            Ok(url) => Some(url),
            Err(error) => {
                // SAFETY: checked non-null; the title's out parameter.
                unsafe { out.write(std::ptr::null_mut()) };
                return error;
            }
        }
    };
    static CREATE: OnceLock<Option<usize>> = OnceLock::new();
    let Some(create) = host_function(&CREATE, "mfreadwrite.dll", "MFCreateSinkWriterFromURL") else {
        // SAFETY: as above.
        unsafe { out.write(std::ptr::null_mut()) };
        return UNSUPPORTED_SCHEME;
    };
    // SAFETY: the host's `MFCreateSinkWriterFromURL(LPCWSTR, IMFByteStream*,
    // IMFAttributes*, IMFSinkWriter**)`.
    let create: extern "system" fn(*const u16, Unknown, Unknown, *mut Unknown) -> HRESULT =
        unsafe { std::mem::transmute(create) };
    create(url.as_ref().map_or(std::ptr::null(), |u| u.as_ptr()), stream, attributes, out)
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "media",
        dlls: &["mfplat.dll", "mfreadwrite.dll"],
        exports: vec![
            hle_export!(MFCreateSourceResolver),
            hle_export!(MFCreateSourceReaderFromURL),
            hle_export!(MFCreateFile),
            hle_export!(MFBeginCreateFile),
            hle_export!(MFCreateSinkWriterFromURL),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn check(s: &str) -> Result<String, HRESULT> {
        checked(wide(s).as_ptr()).map(|w| String::from_utf16_lossy(&w[..w.len() - 1]))
    }

    #[test]
    fn network_urls_are_refused_as_the_resolver_refuses_them() {
        for url in [
            "http://example.com/a.mp4",
            "HTTPS://example.com/a.mp4",
            "rtsp://10.0.0.1/stream",
            "mms://example.com/x",
            "file://server/share/a.mp4",
            r"\\server\share\a.mp4",
            "//server/share/a.mp4",
            r"\\?\UNC\server\share\a.mp4",
            // A share behind an empty authority, encoded or not.
            "file:////server/share/a.mp4",
            "file://///server/share/a.mp4",
            "file:///%5C%5Cserver/share/a.mp4",
            "file://localhost//server/share/a.mp4",
            r"file:\\server\share\a.mp4",
            // NT paths to a share.
            r"\??\UNC\server\share\a.mp4",
            r"\??\GLOBALROOT\Device\Mup\server\share\a.mp4",
            // Mixed separators.
            r"\/server/share/a.mp4",
            r"/\server\share\a.mp4",
            r"/??\UNC\server\share\a.mp4",
            r"file:///\/server/share/a.mp4",
            "file:///%2F%5Cserver/share/a.mp4",
            "file:///%3F%3F/UNC/server/share/a.mp4",
        ] {
            assert_eq!(check(url), Err(UNSUPPORTED_SCHEME), "{url}");
        }
        assert_eq!(checked(std::ptr::null()), Err(E_POINTER));
    }

    #[test]
    fn local_files_pass_and_virtual_drives_are_rewritten() {
        let root = std::env::temp_dir().join("larp-media-url-test");
        let letter = files::mount(&root).expect("a free drive letter");
        let host = root.to_string_lossy().trim_end_matches('\\').to_string();
        assert_eq!(check(&format!(r"{letter}:\movies\intro.mp4")), Ok(format!(r"{host}\movies\intro.mp4")));
        assert_eq!(
            check(&format!("file:///{letter}:/movies/a%20b.mp4")),
            Ok(format!(r"{host}\movies\a b.mp4"))
        );
        assert_eq!(
            check(&format!("file://localhost/{letter}:/movies/c.mp4")),
            Ok(format!(r"{host}\movies\c.mp4"))
        );
        // Not on a virtual drive, or relative: handed on as given.
        assert_eq!(check(r"C:\Windows\a.mp4").unwrap().to_ascii_lowercase(), r"c:\windows\a.mp4");
        assert_eq!(check(r"movies\a.mp4"), Ok(r"movies\a.mp4".into()));
        assert_eq!(check(r"\movies\a.mp4"), Ok(r"\movies\a.mp4".into()));
        // A file URL without a drive reaches the host as its decoded path.
        assert_eq!(check("file:///movies/a%20b.mp4"), Ok(r"\movies\a b.mp4".into()));
        assert_eq!(check(r"\??\C:\movies\a.mp4"), Ok(r"\??\C:\movies\a.mp4".into()));
    }

    #[test]
    fn a_refused_source_reader_url_never_reaches_the_host() {
        let url = wide("http://example.com/a.mp4");
        let mut out: Unknown = 1 as Unknown;
        assert_eq!(
            MFCreateSourceReaderFromURL(url.as_ptr(), std::ptr::null_mut(), &mut out),
            UNSUPPORTED_SCHEME
        );
        assert!(out.is_null());
        assert_eq!(
            MFCreateSourceReaderFromURL(url.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut()),
            E_POINTER
        );
        assert_eq!(
            crate::registry::lookup("MFReadWrite.dll", "MFCreateSourceReaderFromURL"),
            Some(MFCreateSourceReaderFromURL as *const () as usize)
        );
    }

    /// A file byte stream or a sink writer named by a share never reaches
    /// the host; both are ours by name.
    #[test]
    fn refused_file_and_sink_writer_urls_never_reach_the_host() {
        let share = wide(r"\\server\share\out.mp4");
        let mut out: Unknown = 1 as Unknown;
        assert_eq!(MFCreateFile(1, 0, 0, share.as_ptr(), &mut out), UNSUPPORTED_SCHEME);
        assert!(out.is_null());
        assert_eq!(MFCreateFile(1, 0, 0, std::ptr::null(), &mut out), E_POINTER);
        assert_eq!(MFCreateFile(1, 0, 0, share.as_ptr(), std::ptr::null_mut()), E_POINTER);
        out = 1 as Unknown;
        assert_eq!(
            MFBeginCreateFile(1, 0, 0, share.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut out),
            UNSUPPORTED_SCHEME
        );
        assert!(out.is_null());
        assert_eq!(
            crate::registry::lookup("mfplat.dll", "MFBeginCreateFile"),
            Some(MFBeginCreateFile as *const () as usize)
        );

        let web = wide("http://example.com/out.mp4");
        out = 1 as Unknown;
        assert_eq!(
            MFCreateSinkWriterFromURL(web.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut out),
            UNSUPPORTED_SCHEME
        );
        assert!(out.is_null());
        out = 1 as Unknown;
        assert_eq!(
            MFCreateSinkWriterFromURL(share.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut out),
            UNSUPPORTED_SCHEME
        );
        assert!(out.is_null());
        assert_eq!(
            crate::registry::lookup("MFPlat.DLL", "MFCreateFile"),
            Some(MFCreateFile as *const () as usize)
        );
        assert_eq!(
            crate::registry::lookup("mfreadwrite.dll", "MFCreateSinkWriterFromURL"),
            Some(MFCreateSinkWriterFromURL as *const () as usize)
        );
    }
}
