//! `LARP_AUDIO_DUMP=<folder>`: what the XMA decoder writes into each
//! context's output ring, as WAV files on a local disk, to count clicks and
//! dropouts offline. A measuring tool; off unless the switch is set.
//!
//! * `xma-<slot>-<channels>ch-<rate>.wav`: everything decoded into that
//!   context's ring, voice after voice (16-bit PCM). The header's sizes are
//!   brought up to date once a second, so a run that is stopped hard loses
//!   at most a second; a reader goes by the file's length.
//! * `markers.csv`: `ms,event,voice,slot,channels,rate,pos,ahead,detail`:
//!   `pos` is the frame (one sample per channel) of the slot's file written
//!   last when the event came, and `ahead` the frames decoded but not yet
//!   written then, so the event falls at `pos + ahead`: `start` (a voice enabled; `carry` when it went on from
//!   an overlap buffer), `end` (its input ran out: what became of its tail),
//!   `straddle` (a frame crossing into the other input buffer), `bad` (a
//!   frame that did not decode) and `stop` (the voice disabled).
//! * `mix.wav`: this process's own audio output as the PC plays it, where
//!   Windows can capture one process's output (`mixcapture`).
//!
//! At most `LARP_AUDIO_DUMP_MB` (3072 when not given) megabytes of voice
//! audio are written. The folder must be on this PC: a share is refused.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// One dumped voice: which file its samples go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Track {
    voice: u32,
    slot: u32,
    channels: u16,
    rate: u32,
}

impl Track {
    fn key(self) -> (u32, u16, u32) {
        (self.slot, self.channels, self.rate)
    }
}

enum Message {
    Samples(Track, Vec<i16>),
    Mark { track: Track, ms: u64, event: &'static str, ahead: usize, detail: String },
}

struct Dump {
    tx: Sender<Message>,
    since: Instant,
}

/// The folder asked for, when it is one on this PC.
fn local_folder(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let sep = |c: char| c == '\\' || c == '/';
    let mut chars = value.chars();
    let shared = matches!((chars.next(), chars.next()), (Some(a), Some(b)) if sep(a) && sep(b));
    (!value.is_empty() && !shared && !value.contains("://")).then(|| PathBuf::from(value))
}

fn dump() -> Option<&'static Dump> {
    static DUMP: OnceLock<Option<Dump>> = OnceLock::new();
    DUMP.get_or_init(|| {
        let value = std::env::var("LARP_AUDIO_DUMP").ok()?;
        let Some(dir) = local_folder(&value) else {
            tracing::warn!(value, "LARP_AUDIO_DUMP: not a folder on this PC; nothing is dumped");
            return None;
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!(dir = %dir.display(), %e, "LARP_AUDIO_DUMP: no folder; nothing is dumped");
            return None;
        }
        let megabytes = std::env::var("LARP_AUDIO_DUMP_MB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(3072);
        let mut writer = Writer::new(&dir, megabytes << 20).ok()?;
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("larp audio dump".into())
            .spawn(move || writer.run(rx))
            .ok()?;
        #[cfg(windows)]
        super::mixcapture::start(&dir);
        tracing::info!(dir = %dir.display(), megabytes, "LARP_AUDIO_DUMP: voice output and mix written here");
        Some(Dump { tx, since: Instant::now() })
    })
    .as_ref()
}

/// A voice enabled on `slot`: its track, when dumping.
pub(crate) fn start(slot: u32, channels: usize, rate: u32, detail: &str) -> Option<Track> {
    static VOICES: AtomicU32 = AtomicU32::new(0);
    dump()?;
    let track = Track {
        voice: VOICES.fetch_add(1, Ordering::Relaxed),
        slot,
        channels: channels as u16,
        rate,
    };
    mark(Some(track), "start", 0, detail);
    Some(track)
}

/// A block written to the voice's ring (16-bit little-endian samples).
pub(crate) fn samples(track: Option<Track>, block: &[u8]) {
    let (Some(track), Some(dump)) = (track, dump()) else {
        return;
    };
    let samples = block.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    let _ = dump.tx.send(Message::Samples(track, samples));
}

/// Something that happened to the voice, `ahead` frames (decoded, not yet
/// written) past the current end of its file.
pub(crate) fn mark(track: Option<Track>, event: &'static str, ahead: usize, detail: impl Into<String>) {
    let (Some(track), Some(dump)) = (track, dump()) else {
        return;
    };
    let ms = dump.since.elapsed().as_millis() as u64;
    let _ = dump.tx.send(Message::Mark { track, ms, event, ahead, detail: detail.into() });
}

/// One WAV file being written.
struct Wav {
    file: BufWriter<File>,
    frames: u64,
    channels: u16,
}

impl Wav {
    fn create(path: &Path, channels: u16, rate: u32) -> std::io::Result<Wav> {
        let mut file = BufWriter::with_capacity(1 << 16, File::create(path)?);
        file.write_all(&wav_header(channels, rate, 0))?;
        Ok(Wav { file, frames: 0, channels })
    }

    fn data_bytes(&self) -> u64 {
        self.frames * u64::from(self.channels) * 2
    }

    /// Brings the header's sizes up to the samples written so far.
    fn patch(&mut self) -> std::io::Result<()> {
        let data = self.data_bytes().min(u64::from(u32::MAX - 36)) as u32;
        self.file.flush()?;
        let file = self.file.get_mut();
        file.seek(SeekFrom::Start(4))?;
        file.write_all(&(36 + data).to_le_bytes())?;
        file.seek(SeekFrom::Start(40))?;
        file.write_all(&data.to_le_bytes())?;
        file.seek(SeekFrom::End(0))?;
        Ok(())
    }
}

/// A 44-byte header of 16-bit PCM with `data` bytes of samples.
pub(crate) fn wav_header(channels: u16, rate: u32, data: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let block = channels * 2;
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36u32.saturating_add(data)).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * u32::from(block)).to_le_bytes());
    h[32..34].copy_from_slice(&block.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// The dump thread's files.
struct Writer {
    dir: PathBuf,
    cap: u64,
    written: u64,
    wavs: HashMap<(u32, u16, u32), Option<Wav>>,
    markers: BufWriter<File>,
    patched: Instant,
}

/// More files than this and further slots are not dumped.
const MAX_FILES: usize = 512;

impl Writer {
    fn new(dir: &Path, cap: u64) -> std::io::Result<Writer> {
        let mut markers = BufWriter::new(File::create(dir.join("markers.csv"))?);
        writeln!(markers, "ms,event,voice,slot,channels,rate,pos,ahead,detail")?;
        Ok(Writer {
            dir: dir.to_path_buf(),
            cap,
            written: 0,
            wavs: HashMap::new(),
            markers,
            patched: Instant::now(),
        })
    }

    fn wav(&mut self, track: Track) -> Option<&mut Wav> {
        let full = self.wavs.len() >= MAX_FILES;
        let dir = &self.dir;
        self.wavs
            .entry(track.key())
            .or_insert_with(|| {
                (!full)
                    .then(|| {
                        let name = format!("xma-{:03}-{}ch-{}.wav", track.slot, track.channels, track.rate);
                        Wav::create(&dir.join(name), track.channels, track.rate).ok()
                    })
                    .flatten()
            })
            .as_mut()
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Samples(track, samples) => {
                if self.written >= self.cap {
                    return;
                }
                let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
                let Some(wav) = self.wav(track) else {
                    return;
                };
                if wav.file.write_all(&bytes).is_ok() {
                    wav.frames += (samples.len() / usize::from(track.channels.max(1))) as u64;
                    self.written += bytes.len() as u64;
                }
            }
            Message::Mark { track, ms, event, ahead, detail } => {
                let pos = self.wav(track).map_or(0, |w| w.frames);
                let _ = writeln!(
                    self.markers,
                    "{ms},{event},{},{},{},{},{pos},{ahead},{detail}",
                    track.voice, track.slot, track.channels, track.rate
                );
            }
        }
    }

    fn patch(&mut self) {
        for wav in self.wavs.values_mut().flatten() {
            let _ = wav.patch();
        }
        let _ = self.markers.flush();
        self.patched = Instant::now();
    }

    fn run(&mut self, rx: Receiver<Message>) {
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.patched.elapsed() >= Duration::from_secs(1) {
                self.patch();
            }
        }
        self.patch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_on_this_pc() {
        assert!(local_folder(r"D:\audio\dump").is_some());
        assert!(local_folder("dump").is_some());
        for refused in [r"\\server\share", "//server/share", r"\/server\s", "file://server/s", " ", ""] {
            assert!(local_folder(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn voices_land_in_their_slots_file_with_markers_at_their_frames() {
        let dir = std::env::temp_dir().join(format!("larp-audiodump-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut writer = Writer::new(&dir, 1 << 20).unwrap();
        let a = Track { voice: 0, slot: 3, channels: 2, rate: 48_000 };
        let b = Track { voice: 1, slot: 3, channels: 2, rate: 48_000 };
        let mark = |track, event| Message::Mark { track, ms: 5, event, ahead: 1, detail: String::new() };
        writer.handle(mark(a, "start"));
        writer.handle(Message::Samples(a, vec![1, -1, 2, -2]));
        writer.handle(mark(a, "end"));
        writer.handle(mark(b, "start"));
        writer.handle(Message::Samples(b, vec![7; 6]));
        writer.patch();
        let wav = std::fs::read(dir.join("xma-003-2ch-48000.wav")).unwrap();
        assert_eq!(wav.len(), 44 + 10 * 2);
        assert_eq!(&wav[..44], &wav_header(2, 48_000, 20));
        assert_eq!(i16::from_le_bytes([wav[46], wav[47]]), -1);
        let markers = std::fs::read_to_string(dir.join("markers.csv")).unwrap();
        let lines: Vec<&str> = markers.lines().collect();
        assert_eq!(lines[1], "5,start,0,3,2,48000,0,1,");
        assert_eq!(lines[2], "5,end,0,3,2,48000,2,1,");
        assert_eq!(lines[3], "5,start,1,3,2,48000,2,1,");
        drop(writer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_past_the_cap() {
        let dir = std::env::temp_dir().join(format!("larp-audiodump-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut writer = Writer::new(&dir, 8).unwrap();
        let t = Track { voice: 0, slot: 0, channels: 1, rate: 24_000 };
        writer.handle(Message::Samples(t, vec![1; 4]));
        writer.handle(Message::Samples(t, vec![1; 4]));
        writer.patch();
        assert_eq!(std::fs::read(dir.join("xma-000-1ch-24000.wav")).unwrap().len(), 44 + 8);
        drop(writer);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
