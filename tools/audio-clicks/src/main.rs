//! Counts clicks, cut-offs and dropouts in a `LARP_AUDIO_DUMP` folder.
//!
//! `audio-clicks <folder>...` reads each folder's `xma-*.wav` files (each
//! context's ring output, voice after voice), `markers.csv` (where voices
//! start and stop, where their input ran out, where a frame crossed input
//! buffers), and `mix.wav`/`mix.csv` (the process's own output) when there,
//! and prints per-minute rates, then one tab-separated line per folder.
//!
//! What is counted (samples scaled to -1..1, per channel):
//! * a click: a second difference `|x[n] - 2x[n-1] + x[n-2]|` above both
//!   `CLICK_FLOOR` (`MIX_CLICK_FLOOR` on the mix) and `CLICK_RATIO` times its neighbourhood's mean (256
//!   frames around it, itself left out), at most one per 32 frames; sorted
//!   into `onset` (out of silence), `cut` (into silence), `step` (the level
//!   on the two sides differs: a DC step) and `spike` (the rest); and by the
//!   nearest marker within 256 frames;
//! * a dropout: 64 frames or more of exact zeros inside a voice, with sound
//!   on both sides;
//! * an input end: where a voice ran out of input. What it plays up to the
//!   silence after it ends on a sample whose size is the jump heard; above
//!   `CUT_LEVEL` it is an abrupt end.
//!
//! Voices are never joined to each other: a file is cut at every `start`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const CLICK_FLOOR: f32 = 0.03;
/// The mix is quieter than a voice at full scale (about -37 dBFS RMS in a
/// spin), so its floor is lower.
const MIX_CLICK_FLOOR: f32 = 0.005;
const CLICK_RATIO: f32 = 12.0;
const WINDOW: usize = 128;
const REFRACTORY: usize = 32;
const SILENT_RUN: usize = 32;
const DROPOUT: usize = 64;
const ACTIVE_RMS: f32 = 0.001;
const CUT_LEVEL: f32 = 0.01;
const NEAR: usize = 256;

struct Wav {
    channels: usize,
    rate: u32,
    /// Interleaved, scaled to -1..1.
    samples: Vec<f32>,
    /// Per frame, how many frames of exact zeros start there.
    zeros: Vec<u32>,
}

impl Wav {
    fn read(path: &Path) -> Option<Wav> {
        let bytes = std::fs::read(path).ok()?;
        if bytes.len() < 44 || &bytes[..4] != b"RIFF" {
            return None;
        }
        let channels = usize::from(u16::from_le_bytes([bytes[22], bytes[23]])).max(1);
        let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        // The header's sizes may lag (a run stopped hard): go by the length.
        let data = &bytes[44..];
        let frames = data.len() / 2 / channels;
        let samples = data[..frames * channels * 2]
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
            .collect();
        Some(Wav::new(channels, rate, samples))
    }

    fn new(channels: usize, rate: u32, samples: Vec<f32>) -> Wav {
        let frames = samples.len() / channels;
        let mut zeros = vec![0u32; frames + 1];
        for f in (0..frames).rev() {
            if samples[f * channels..(f + 1) * channels].iter().all(|&s| s == 0.0) {
                zeros[f] = zeros[f + 1] + 1;
            }
        }
        Wav { channels, rate, samples, zeros }
    }

    fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }

    fn at(&self, frame: usize, channel: usize) -> f32 {
        self.samples[frame * self.channels + channel]
    }

    fn silent(&self, frame: usize) -> bool {
        self.zeros[frame] > 0
    }

    /// Whether `from..to` (clamped) is all exact zeros.
    fn silent_run(&self, from: usize, to: usize) -> bool {
        let to = to.min(self.frames());
        from >= to || self.zeros[from] as usize >= to - from
    }

    fn rms(&self, from: usize, to: usize) -> f32 {
        let to = to.min(self.frames());
        if from >= to {
            return 0.0;
        }
        let sum: f64 = self.samples[from * self.channels..to * self.channels].iter().map(|&s| f64::from(s * s)).sum();
        (sum / ((to - from) * self.channels) as f64).sqrt() as f32
    }

    fn mean(&self, from: usize, to: usize, channel: usize) -> f32 {
        let to = to.min(self.frames());
        if from >= to {
            return 0.0;
        }
        (from..to).map(|f| self.at(f, channel)).sum::<f32>() / (to - from) as f32
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
enum Kind {
    Onset,
    Cut,
    Step,
    Spike,
}

/// Clicks in frames `from..to` of `wav`: (frame, kind).
fn clicks(wav: &Wav, from: usize, to: usize, floor: f32) -> Vec<(usize, Kind)> {
    let to = to.min(wav.frames());
    if to < from + 3 {
        return Vec::new();
    }
    let len = to - from;
    // Per frame, the largest second difference over the channels.
    let mut e = vec![0f32; len];
    for i in 2..len {
        let f = from + i;
        e[i] = (0..wav.channels)
            .map(|c| (wav.at(f, c) - 2.0 * wav.at(f - 1, c) + wav.at(f - 2, c)).abs())
            .fold(0.0, f32::max);
    }
    let mut prefix = vec![0f64; len + 1];
    for i in 0..len {
        prefix[i + 1] = prefix[i] + f64::from(e[i]);
    }
    let mut out: Vec<(usize, Kind)> = Vec::new();
    let mut last: Option<usize> = None;
    for i in 2..len {
        if e[i] < floor {
            continue;
        }
        let (a, b) = (i.saturating_sub(WINDOW), (i + WINDOW + 1).min(len));
        let (x, y) = (i.saturating_sub(2), (i + 3).min(len));
        let sum = (prefix[b] - prefix[a]) - (prefix[y] - prefix[x]);
        let count = (b - a) - (y - x);
        let local = if count > 0 { (sum / count as f64) as f32 } else { 0.0 };
        if e[i] < CLICK_RATIO * local {
            continue;
        }
        if last.is_some_and(|l| i - l < REFRACTORY) {
            continue;
        }
        last = Some(i);
        let f = from + i;
        let kind = if f >= from + SILENT_RUN && wav.silent_run(f - SILENT_RUN, f - 1) {
            Kind::Onset
        } else if wav.silent_run(f, (f + SILENT_RUN).min(to)) {
            Kind::Cut
        } else {
            let jump = (0..wav.channels).map(|c| (wav.at(f, c) - wav.at(f - 1, c)).abs()).fold(0.0, f32::max);
            let step = (0..wav.channels)
                .map(|c| (wav.mean(f, f + 64, c) - wav.mean(f.saturating_sub(64), f, c)).abs())
                .fold(0.0, f32::max);
            if step > 0.02 && step > 0.5 * jump { Kind::Step } else { Kind::Spike }
        };
        out.push((f, kind));
    }
    out
}

/// Dropouts in `from..to`: (frame, length).
fn dropouts(wav: &Wav, from: usize, to: usize) -> Vec<(usize, usize)> {
    let to = to.min(wav.frames());
    let mut out = Vec::new();
    let mut f = from;
    while f < to {
        if !wav.silent(f) {
            f += 1;
            continue;
        }
        let start = f;
        while f < to && wav.silent(f) {
            f += 1;
        }
        let len = f - start;
        if len >= DROPOUT
            && f < to
            && wav.rms(start.saturating_sub(256).max(from), start) > ACTIVE_RMS
            && wav.rms(f, (f + 256).min(to)) > ACTIVE_RMS
        {
            out.push((start, len));
        }
    }
    out
}

struct Marker {
    ms: u64,
    event: String,
    voice: u32,
    file: (u32, u16, u32),
    at: usize,
    detail: String,
}

fn read_markers(dir: &Path) -> Vec<Marker> {
    let Ok(text) = std::fs::read_to_string(dir.join("markers.csv")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 9 {
            continue;
        }
        let num = |i: usize| f[i].parse::<u64>().ok();
        let (Some(ms), Some(voice), Some(slot), Some(ch), Some(rate), Some(pos), Some(ahead)) =
            (num(0), num(2), num(3), num(4), num(5), num(6), num(7))
        else {
            continue;
        };
        out.push(Marker {
            ms,
            event: f[1].to_string(),
            voice: voice as u32,
            file: (slot as u32, ch as u16, rate as u32),
            at: (pos + ahead) as usize,
            detail: f[8..].join(","),
        });
    }
    out
}

#[derive(Default)]
struct Totals {
    minutes: f64,
    voices: usize,
    voice_seconds: f64,
    clicks: HashMap<Kind, usize>,
    near: HashMap<&'static str, usize>,
    dropouts: usize,
    dropout_ms: f64,
    dropouts_near: HashMap<&'static str, usize>,
    ends: HashMap<String, usize>,
    abrupt_ends: HashMap<String, usize>,
    end_jumps: Vec<f32>,
    straddles: HashMap<String, usize>,
    bad_frames: usize,
    mix_minutes: f64,
    mix_clicks: HashMap<Kind, usize>,
    mix_dropouts: usize,
    mix_gaps: usize,
}

fn near_kind(markers: &[&Marker], frame: usize) -> &'static str {
    let mut best: Option<(usize, &str)> = None;
    for m in markers {
        let d = m.at.abs_diff(frame);
        if d <= NEAR && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, m.event.as_str()));
        }
    }
    match best.map(|b| b.1) {
        Some("start") => "start",
        Some("end") => "end",
        Some("straddle") => "straddle",
        Some("bad") => "bad",
        Some("stop") => "stop",
        _ => "none",
    }
}

fn analyse(dir: &Path) -> Totals {
    let mut t = Totals::default();
    let markers = read_markers(dir);
    t.minutes = markers.iter().map(|m| m.ms).max().unwrap_or(0) as f64 / 60_000.0;
    let mut by_file: HashMap<(u32, u16, u32), Vec<&Marker>> = HashMap::new();
    for m in &markers {
        by_file.entry(m.file).or_default().push(m);
        match m.event.as_str() {
            "start" => t.voices += 1,
            "straddle" => *t.straddles.entry(m.detail.clone()).or_default() += 1,
            "bad" => t.bad_frames += 1,
            _ => {}
        }
    }
    let mut files: Vec<_> = by_file.into_iter().collect();
    files.sort_by_key(|(k, _)| *k);
    for ((slot, ch, rate), marks) in files {
        let path = dir.join(format!("xma-{slot:03}-{ch}ch-{rate}.wav"));
        let Some(wav) = Wav::read(&path) else {
            continue;
        };
        t.voice_seconds += wav.frames() as f64 / f64::from(wav.rate.max(1));
        // One segment per voice: from its start to the next voice's start.
        let mut starts: Vec<(usize, u32)> =
            marks.iter().filter(|m| m.event == "start").map(|m| (m.at, m.voice)).collect();
        starts.sort_unstable();
        let mut of_voice: HashMap<u32, Vec<&Marker>> = HashMap::new();
        for m in &marks {
            of_voice.entry(m.voice).or_default().push(m);
        }
        for (i, &(from, voice)) in starts.iter().enumerate() {
            let to = starts.get(i + 1).map_or(wav.frames(), |s| s.0).min(wav.frames());
            if from >= to {
                continue;
            }
            let inside: Vec<&Marker> = of_voice.get(&voice).cloned().unwrap_or_default();
            for (f, kind) in clicks(&wav, from, to, CLICK_FLOOR) {
                *t.clicks.entry(kind).or_default() += 1;
                *t.near.entry(near_kind(&inside, f)).or_default() += 1;
            }
            for (f, len) in dropouts(&wav, from, to) {
                t.dropouts += 1;
                t.dropout_ms += len as f64 * 1000.0 / f64::from(wav.rate.max(1));
                *t.dropouts_near.entry(near_kind(&inside, f)).or_default() += 1;
            }
            for m in inside.iter().filter(|m| m.event == "end") {
                *t.ends.entry(m.detail.clone()).or_default() += 1;
                // The silence after what the voice played from here on.
                let limit = (m.at + 2048).min(to);
                let mut q = m.at;
                // The segment's end counts as silence (the next voice follows).
                while q < limit && !wav.silent_run(q, (q + SILENT_RUN).min(to)) {
                    q += 1;
                }
                if q >= limit && limit < to {
                    // Played on (refilled with no gap): not an end.
                    continue;
                }
                let jump = if q == 0 { 0.0 } else { (0..wav.channels).map(|c| wav.at(q - 1, c).abs()).fold(0.0, f32::max) };
                t.end_jumps.push(jump);
                if jump > CUT_LEVEL {
                    *t.abrupt_ends.entry(m.detail.clone()).or_default() += 1;
                }
            }
        }
    }
    if let Some(mix) = Wav::read(&dir.join("mix.wav")) {
        t.mix_minutes = mix.frames() as f64 / f64::from(mix.rate.max(1)) / 60.0;
        let gaps: Vec<usize> = std::fs::read_to_string(dir.join("mix.csv"))
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter_map(|l| l.split(',').nth(2)?.parse().ok())
            .collect();
        t.mix_gaps = gaps.len();
        for (f, kind) in clicks(&mix, 0, mix.frames(), MIX_CLICK_FLOOR) {
            if gaps.iter().any(|&g| g.abs_diff(f) <= 64) {
                continue;
            }
            *t.mix_clicks.entry(kind).or_default() += 1;
        }
        t.mix_dropouts =
            dropouts(&mix, 0, mix.frames()).iter().filter(|(f, _)| !gaps.iter().any(|&g| g.abs_diff(*f) <= 64)).count();
    }
    t
}

fn per_min(n: usize, minutes: f64) -> f64 {
    if minutes > 0.0 { n as f64 / minutes } else { 0.0 }
}

fn percentile(values: &[f32], p: f64) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn main() {
    let dirs: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if dirs.is_empty() {
        eprintln!("usage: audio-clicks <LARP_AUDIO_DUMP folder>...");
        std::process::exit(64);
    }
    let mut rows = Vec::new();
    for dir in &dirs {
        let t = analyse(dir);
        let m = t.minutes;
        let all: usize = t.clicks.values().sum();
        let get = |h: &HashMap<Kind, usize>, k| h.get(&k).copied().unwrap_or(0);
        let ends: usize = t.ends.values().sum();
        let abrupt: usize = t.abrupt_ends.values().sum();
        println!("{}", dir.display());
        println!(
            "  {m:.2} min, {} voices, {:.0} s of voice audio, {} frames that did not decode",
            t.voices, t.voice_seconds, t.bad_frames
        );
        println!(
            "  clicks {all} ({:.1}/min): onset {}, cut {}, step {}, spike {}; nearest marker {:?}",
            per_min(all, m),
            get(&t.clicks, Kind::Onset),
            get(&t.clicks, Kind::Cut),
            get(&t.clicks, Kind::Step),
            get(&t.clicks, Kind::Spike),
            sorted(&t.near)
        );
        println!(
            "  dropouts {} ({:.1}/min, {:.0} ms in all); nearest marker {:?}",
            t.dropouts,
            per_min(t.dropouts, m),
            t.dropout_ms,
            sorted(&t.dropouts_near)
        );
        println!(
            "  input ends {ends} {:?}; abrupt (last sample over {CUT_LEVEL}) {abrupt} ({:.1}/min) {:?}; last sample median {:.4}, p95 {:.4}",
            sorted(&t.ends),
            per_min(abrupt, m),
            sorted(&t.abrupt_ends),
            percentile(&t.end_jumps, 0.5),
            percentile(&t.end_jumps, 0.95)
        );
        println!("  frames crossing input buffers {:?}", sorted(&t.straddles));
        let mix_all: usize = t.mix_clicks.values().sum();
        if t.mix_minutes > 0.0 {
            println!(
                "  mix: {:.2} min, clicks {mix_all} ({:.1}/min: onset {}, cut {}, step {}, spike {}), dropouts {} ({:.1}/min), capture gaps {}",
                t.mix_minutes,
                per_min(mix_all, t.mix_minutes),
                get(&t.mix_clicks, Kind::Onset),
                get(&t.mix_clicks, Kind::Cut),
                get(&t.mix_clicks, Kind::Step),
                get(&t.mix_clicks, Kind::Spike),
                t.mix_dropouts,
                per_min(t.mix_dropouts, t.mix_minutes),
                t.mix_gaps
            );
        }
        rows.push(format!(
            "{}\t{m:.2}\t{}\t{all}\t{:.1}\t{}\t{:.1}\t{}\t{abrupt}\t{:.1}\t{:.4}\t{}\t{}\t{mix_all}\t{:.1}\t{}\t{:.1}",
            dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            t.voices,
            per_min(all, m),
            t.dropouts,
            per_min(t.dropouts, m),
            ends,
            per_min(abrupt, m),
            percentile(&t.end_jumps, 0.5),
            t.straddles.get("dropped").copied().unwrap_or(0),
            t.straddles.get("joined").copied().unwrap_or(0),
            per_min(mix_all, t.mix_minutes),
            t.mix_dropouts,
            per_min(t.mix_dropouts, t.mix_minutes),
        ));
    }
    println!(
        "\nrun\tmin\tvoices\tclicks\tclicks/min\tdropouts\tdropouts/min\tinput ends\tabrupt ends\tabrupt/min\tend sample median\tstraddles dropped\tjoined\tmix clicks\tmix clicks/min\tmix dropouts\tmix dropouts/min"
    );
    for row in rows {
        println!("{row}");
    }
}

fn sorted<K: Ord + Clone + std::fmt::Debug>(h: &HashMap<K, usize>) -> Vec<(K, usize)> {
    let mut v: Vec<_> = h.iter().map(|(k, v)| (k.clone(), *v)).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(samples: Vec<f32>) -> Wav {
        Wav::new(1, 48_000, samples)
    }

    fn sine(n: usize, amp: f32) -> Vec<f32> {
        (0..n).map(|i| amp * (i as f32 * 0.05).sin()).collect()
    }

    #[test]
    fn a_smooth_sine_has_no_clicks() {
        let w = wav(sine(4800, 0.5));
        assert!(clicks(&w, 0, w.frames(), CLICK_FLOOR).is_empty());
        assert!(dropouts(&w, 0, w.frames()).is_empty());
    }

    #[test]
    fn a_jump_in_a_sine_is_a_click_and_a_cut_to_silence_is_a_cut() {
        let mut s = sine(4800, 0.3);
        for v in &mut s[2000..2100] {
            *v += 0.4;
        }
        for v in &mut s[4000..] {
            *v = 0.0;
        }
        let w = wav(s);
        let found = clicks(&w, 0, w.frames(), CLICK_FLOOR);
        assert!(found.iter().any(|&(f, k)| f.abs_diff(2000) <= 2 && k == Kind::Step), "{found:?}");
        assert!(found.iter().any(|&(f, k)| f.abs_diff(4000) <= 2 && k == Kind::Cut), "{found:?}");
    }

    #[test]
    fn zeros_inside_sound_are_a_dropout_not_at_the_end() {
        let mut s = sine(4800, 0.3);
        for v in &mut s[1000..1512] {
            *v = 0.0;
        }
        for v in &mut s[4000..] {
            *v = 0.0;
        }
        let w = wav(s);
        assert_eq!(dropouts(&w, 0, w.frames()), vec![(1000, 512)]);
    }
}
