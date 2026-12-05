//! Diagnostics: switches that change while the title runs, so that one run
//! measures both sides in the same scene (ported from our AMD VIctory fork; its
//! menu mode and panel are left out).
//!
//! `LARP_AB=<seconds>,<switch>[,<switch>..]` (up to 8 switches): every so
//! many seconds, at a present, the next phase begins; switch number n is on
//! in the phases whose number has bit n, so that all combinations come one
//! after another, again and again. Each phase's frame times are logged at
//! its end (the frames of its first second left out). A switch named here
//! does not go by its own variable any more.
//!
//! `LARP_AB=screen<seconds>,<switch>[,..]` (up to 11 switches; `screen`
//! alone: 30 s): the switches on and off by the rows of a 12-run
//! Plackett-Burman design, [`Mode::Screen`].
//!
//! Only a switch read through `crate::asked!` or `crate::asked_on!` changes
//! with the phases (`crate::switch`); the catalog says which are
//! (`crate::catalog`), and a name it does not know as one is warned about
//! at the first present, since its phases would compare the title with
//! itself.
//!
//! The phase line's text is our AMD VIctory fork's, so its parsers read a larp
//! log: our fit script (each switch's effect with its error) and
//! our phase-line script (any number of the periodic lines by phase).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// What `LARP_AB` asks for.
#[derive(Debug, PartialEq)]
enum Mode {
    /// A new phase every so many seconds, every combination in turn.
    Timed(f64),
    /// A new phase every so many seconds, the switches on and off by the rows
    /// of a 12-run Plackett-Burman design (`LARP_AB=screen30,...`, up to 11
    /// switches): every switch is on in 6 of each 12 phases and off in the
    /// other 6, and any two agree in exactly 6, so each switch's effect is
    /// fitted from all the phases (main effects; two switches' interaction is
    /// not separated). Any 12 phases in a row are a whole design.
    Screen(f64),
}

struct Asked {
    mode: Mode,
    switches: Vec<String>,
}

/// The most switches the timed mode takes: 256 combinations.
const TIMED_SWITCHES: usize = 8;

/// The most switches screen mode takes: the columns of a 12-run design.
const SCREEN_SWITCHES: usize = 11;

/// The generator row of the 12-run Plackett-Burman design; the other rows
/// are its cyclic shifts, and the twelfth has every switch off.
const PB12: [bool; 11] = [
    true, true, false, true, true, true, false, false, false, true, false,
];

/// The switches on in phase `number` of a screen of `n` switches. Every
/// second round of twelve is the first's mirror (a foldover): within one
/// round a switch's effect carries the other switches' two-way interactions;
/// over the 24 it is clear of them.
fn screen_bits(number: u64, n: usize) -> u32 {
    let n = n.min(SCREEN_SWITCHES);
    let row = (number % 12) as usize;
    let bits = if row == 11 {
        0
    } else {
        (0..n)
            .filter(|&j| PB12[(j + 11 - row) % 11])
            .fold(0, |bits, j| bits | (1 << j))
    };
    if (number / 12) % 2 == 1 {
        !bits & ((1u32 << n) - 1)
    } else {
        bits
    }
}

/// The switches on in phase `number`.
fn phase_bits(asked: &Asked, number: u64) -> u32 {
    match asked.mode {
        Mode::Timed(_) => (number % (1 << asked.switches.len())) as u32,
        Mode::Screen(_) => screen_bits(number, asked.switches.len()),
    }
}

fn parse(text: &str) -> Option<Asked> {
    let mut parts = text.split(',').map(str::trim);
    let first = parts.next()?;
    let (mode, most) = if let Some(rest) = first.strip_prefix("screen") {
        let seconds = if rest.is_empty() {
            30.0
        } else {
            rest.parse::<f64>().ok().filter(|s| *s > 1.0)?
        };
        (Mode::Screen(seconds), SCREEN_SWITCHES)
    } else {
        (
            Mode::Timed(first.parse::<f64>().ok().filter(|s| *s > 1.0)?),
            TIMED_SWITCHES,
        )
    };
    let switches: Vec<String> = parts
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    (!switches.is_empty() && switches.len() <= most).then_some(Asked { mode, switches })
}

fn asked() -> Option<&'static Asked> {
    static ASKED: OnceLock<Option<Asked>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let text = std::env::var("LARP_AB").ok()?;
            let Some(asked) = parse(&text) else {
                tracing::warn!(
                    "A/B: LARP_AB={text} is not <seconds>,<switch>[,..] (seconds above 1, 1 to {TIMED_SWITCHES} \
                     switches) nor screen[<seconds>],<switch>[,..] (1 to {SCREEN_SWITCHES} switches); no switch changes"
                );
                return None;
            };
            // The first phase's switches are in force from the first ask on.
            STATE.store(phase_bits(&asked, 0), Relaxed);
            Some(asked)
        })
        .as_ref()
}

/// The switches' values now: bit n, switch n is on.
static STATE: AtomicU32 = AtomicU32::new(0);

/// Whether `switch` is on now, if it is one of those that change; `None`
/// sends the switch to its own variable.
pub(crate) fn pick(switch: &str) -> Option<bool> {
    bit(switch).map(settled)
}

/// The number of `switch` among those that change.
pub(crate) fn bit(switch: &str) -> Option<u32> {
    Some(asked()?.switches.iter().position(|s| named(s, switch))? as u32)
}

/// Whether the A/B's entry `entry` is `switch`: the name itself, or a bundle
/// that names it among others (`LARP_A+LARP_B`: one bit for all of them, so
/// a bundle's sum is measured in one run, with whatever they do to one
/// another).
fn named(entry: &str, switch: &str) -> bool {
    parts(entry).any(|part| part == switch)
}

/// The switches an entry of `LARP_AB` names: itself, or a bundle's parts.
fn parts(entry: &str) -> impl Iterator<Item = &str> {
    entry
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

/// Whether the switch of that number is on in the phase under way.
pub(crate) fn settled(bit: u32) -> bool {
    STATE.load(Relaxed) >> bit & 1 != 0
}

/// What the run has seen of the phase under way.
struct Phase {
    started: std::time::Instant,
    number: u64,
    began: std::time::Instant,
    last: std::time::Instant,
    drawn: u64,
    frames: Vec<f32>,
    draws: u64,
    /// The process's processor time (user + kernel, microseconds) when its
    /// frames began to count: the phase line gives the processor time a
    /// frame took, which a frame rate held at a cap does not show.
    cpu: Option<u64>,
}

static PHASE: Mutex<Option<Phase>> = Mutex::new(None);

/// The process's processor time so far, user and kernel, in microseconds.
fn process_cpu() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    // (A FILETIME counts 100 ns.)
    let micros =
        |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) / 10;
    micros(user) + micros(kernel)
}

/// The frames' mean, median and nine tenths.
fn summary(frames: &mut [f32]) -> (f32, f32, f32) {
    if frames.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mean = frames.iter().sum::<f32>() / frames.len() as f32;
    frames.sort_by(f32::total_cmp);
    (
        mean,
        frames[frames.len() / 2],
        frames[frames.len() * 9 / 10],
    )
}

/// The phase a present at `now` belongs to, if it is another than the one
/// under way.
fn next_phase(asked: &Asked, p: &Phase, now: std::time::Instant) -> Option<u64> {
    let (Mode::Timed(seconds) | Mode::Screen(seconds)) = asked.mode;
    let number = ((now - p.started).as_secs_f64() / seconds) as u64;
    (number != p.number).then_some(number)
}

/// What a phase's line says.
struct Ended<'a> {
    number: u64,
    /// The switches that were on in it, a bit each.
    bits: u32,
    /// Their names, in `LARP_AB`'s order.
    on: &'a [&'a str],
    frames: usize,
    mean: f32,
    median: f32,
    p90: f32,
    /// Draws run on the host over the counted frames.
    draws: u64,
    /// The process's processor time over the counted frames, in ms.
    cpu_ms: f64,
    /// The counted frames' times, summed, in ms.
    wall_ms: f32,
}

/// The phase line. Its text is our AMD VIctory fork's, word for word:
/// our fit script and our phase-line script read it.
fn phase_line(e: &Ended) -> String {
    let frames = e.frames.max(1) as f64;
    format!(
        "A/B phase {} bits {} on [{}]: {} frames, mean {:.1} ms, median {:.1}, p90 {:.1}, {:.0} draws a frame; processor {:.1} ms a frame ({:.2} threads busy)",
        e.number,
        e.bits,
        e.on.join(" "),
        e.frames,
        e.mean,
        e.median,
        e.p90,
        e.draws as f64 / frames,
        e.cpu_ms / frames,
        e.cpu_ms / f64::from(e.wall_ms.max(1.0))
    )
}

/// Says, once, which of `LARP_AB`'s names the phases cannot turn.
fn warn_of_fixed(asked: &Asked) {
    for name in asked.switches.iter().flat_map(|entry| parts(entry)) {
        if !crate::catalog::changes(name) {
            tracing::warn!(
                "A/B: {name} is not read where it acts (crate::asked!), so LARP_AB cannot turn it: its phases compare the title with itself"
            );
        }
    }
}

/// The title's present ends on this thread. `change`: called when another
/// phase begins, before any switch changes, with what `switch` is and what it
/// will be.
pub(crate) fn presented(change: impl Fn(&str, bool, bool)) {
    let Some(asked) = asked() else {
        return;
    };
    let now = std::time::Instant::now();
    let drawn = crate::draw::drawn();
    let mut phase = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    let p = phase.get_or_insert_with(|| {
        warn_of_fixed(asked);
        Phase {
            started: now,
            number: 0,
            began: now,
            last: now,
            drawn,
            frames: Vec::new(),
            draws: 0,
            cpu: None,
        }
    });
    if (now - p.began).as_secs_f64() > 1.0 {
        if p.cpu.is_none() {
            // Counted from this present on, as the frames are.
            p.cpu = Some(process_cpu());
        } else {
            p.frames.push((now - p.last).as_secs_f32() * 1000.0);
            p.draws += drawn.saturating_sub(p.drawn);
        }
    }
    (p.last, p.drawn) = (now, drawn);
    let Some(number) = next_phase(asked, p, now) else {
        return;
    };
    let (was, will) = (phase_bits(asked, p.number), phase_bits(asked, number));
    let wall_ms: f32 = p.frames.iter().sum();
    let (mean, median, p90) = summary(&mut p.frames);
    let on: Vec<&str> = asked
        .switches
        .iter()
        .enumerate()
        .filter(|(n, _)| was >> n & 1 != 0)
        .map(|(_, s)| s.as_str())
        .collect();
    // Processor time of the whole process over the counted frames: per
    // frame, and as the number of hardware threads it kept busy.
    let cpu_ms = p
        .cpu
        .map_or(0.0, |at| process_cpu().saturating_sub(at) as f64 / 1000.0);
    tracing::info!(
        "{}",
        phase_line(&Ended {
            number: p.number,
            bits: was,
            on: &on,
            frames: p.frames.len(),
            mean,
            median,
            p90,
            draws: p.draws,
            cpu_ms,
            wall_ms,
        })
    );
    for (n, switch) in asked.switches.iter().enumerate() {
        change(switch, was >> n & 1 != 0, will >> n & 1 != 0);
    }
    STATE.store(will, Relaxed);
    (p.number, p.began, p.draws, p.cpu) = (number, now, 0, None);
    p.frames.clear();
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn phase_at(started: Instant) -> Phase {
        Phase {
            started,
            number: 0,
            began: started,
            last: started,
            drawn: 0,
            frames: Vec::new(),
            draws: 0,
            cpu: None,
        }
    }

    #[test]
    fn switches_and_seconds_are_read_and_frames_summed_up() {
        let a = parse("10, LARP_A,LARP_B").unwrap();
        assert_eq!(a.mode, Mode::Timed(10.0));
        assert_eq!(a.switches, vec!["LARP_A".to_string(), "LARP_B".to_string()]);
        assert!(parse("10").is_none());
        assert!(parse("x,LARP_A").is_none());
        assert!(parse("0,LARP_A").is_none());
        assert!(
            parse("1,LARP_A").is_none(),
            "a phase's first second is left out"
        );
        assert!(
            parse("menu,LARP_A").is_none(),
            "the menu mode is not ported"
        );
        assert!(parse("30,A,B,C,D,E,F,G,H").is_some());
        assert!(parse("30,A,B,C,D,E,F,G,H,I").is_none(), "9 switches");
        assert_eq!(summary(&mut [30.0, 10.0, 20.0]), (20.0, 20.0, 30.0));
        assert_eq!(summary(&mut []), (0.0, 0.0, 0.0));
        // (`LARP_AB` is not set in a test run: nothing changes.)
        assert_eq!(pick("LARP_NONE_SUCH"), None);
    }

    #[test]
    fn a_bundle_is_one_bit_for_each_of_its_names() {
        assert!(named("LARP_A+LARP_B", "LARP_B") && named("LARP_A", "LARP_A"));
        assert!(named("LARP_A + LARP_B", "LARP_A"));
        assert!(!named("LARP_A+LARP_B", "LARP_C") && !named("LARP_AB", "LARP_A"));
        assert_eq!(
            parts("LARP_A+LARP_B").collect::<Vec<_>>(),
            ["LARP_A", "LARP_B"]
        );
    }

    /// The screen design: each switch on in 6 of each round of 12 phases, any
    /// two agreeing in 6 (the mirrored rounds too); over a round and its
    /// mirror each switch is orthogonal to every other two's interaction.
    #[test]
    fn the_screen_is_a_plackett_burman_design_with_its_foldover() {
        for start in [0u64, 12, 24, 36] {
            let rows: Vec<u32> = (start..start + 12).map(|n| screen_bits(n, 11)).collect();
            for j in 0..11 {
                assert_eq!(
                    rows.iter().filter(|r| *r & (1 << j) != 0).count(),
                    6,
                    "switch {j}"
                );
                for k in j + 1..11 {
                    let agree = rows
                        .iter()
                        .filter(|r| (*r >> j & 1) == (*r >> k & 1))
                        .count();
                    assert_eq!(agree, 6, "switches {j} and {k}");
                }
            }
        }
        let sign = |r: u32, j: usize| if r >> j & 1 == 1 { 1i32 } else { -1 };
        let rows: Vec<u32> = (0u64..24).map(|n| screen_bits(n, 11)).collect();
        for (i, r) in rows[..12].iter().enumerate() {
            assert_eq!(rows[i + 12], !r & 0x7FF, "row {i} mirrored");
        }
        for j in 0..11 {
            for k in 0..11 {
                for l in k + 1..11 {
                    if j != k && j != l {
                        let sum: i32 = rows
                            .iter()
                            .map(|&r| sign(r, j) * sign(r, k) * sign(r, l))
                            .sum();
                        assert_eq!(sum, 0, "switch {j} and switches {k} x {l}");
                    }
                }
            }
        }
        assert_eq!(
            parse("screen30,A,B").map(|a| a.mode),
            Some(Mode::Screen(30.0))
        );
        assert_eq!(parse("screen,A").map(|a| a.mode), Some(Mode::Screen(30.0)));
        assert!(
            parse("screen,A,B,C,D,E,F,G,H,I,J,K,L").is_none(),
            "12 switches"
        );
        // A screen of fewer switches is the first columns of the same rows.
        let asked = parse("screen30,A,B,C").unwrap();
        for n in 0..24 {
            assert_eq!(phase_bits(&asked, n), screen_bits(n, 11) & 7, "phase {n}");
        }
    }

    /// The timed mode's phases: number n's bits, a new phase at each
    /// boundary and none between.
    #[test]
    fn timed_phases_take_every_combination_in_turn() {
        let asked = parse("2,A,B,C").unwrap();
        let t0 = Instant::now();
        let mut p = phase_at(t0);
        assert_eq!(
            phase_bits(&asked, 0),
            0,
            "the first phase has every switch off"
        );
        // Under the first phase's boundary: no change.
        assert!(next_phase(&asked, &p, t0 + Duration::from_secs(1)).is_none());
        for (seconds, number) in [(2, 1u64), (4, 2), (6, 3), (8, 4), (17, 8)] {
            let next = next_phase(&asked, &p, t0 + Duration::from_secs(seconds)).unwrap();
            assert_eq!(next, number);
            assert_eq!(phase_bits(&asked, next), (number % 8) as u32);
            p.number = next;
        }
        // Between boundaries nothing moves.
        assert!(next_phase(&asked, &p, t0 + Duration::from_secs(17)).is_none());
    }

    /// The line as our AMD VIctory fork writes it, to the letter.
    #[test]
    fn the_phase_line_keeps_its_text() {
        let line = phase_line(&Ended {
            number: 5,
            bits: 1,
            on: &["LARP_AB_NOOP"],
            frames: 1740,
            mean: 16.71,
            median: 16.66,
            p90: 17.04,
            draws: 1740 * 7421,
            cpu_ms: 1740.0 * 61.26,
            wall_ms: 1740.0 * 16.71,
        });
        assert_eq!(
            line,
            "A/B phase 5 bits 1 on [LARP_AB_NOOP]: 1740 frames, mean 16.7 ms, median 16.7, p90 17.0, 7421 draws a frame; processor 61.3 ms a frame (3.67 threads busy)"
        );
        // A phase with no switch on, and one with no counted frame.
        let none = Ended {
            number: 0,
            bits: 0,
            on: &[],
            frames: 0,
            mean: 0.0,
            median: 0.0,
            p90: 0.0,
            draws: 0,
            cpu_ms: 0.0,
            wall_ms: 0.0,
        };
        assert_eq!(
            phase_line(&none),
            "A/B phase 0 bits 0 on []: 0 frames, mean 0.0 ms, median 0.0, p90 0.0, 0 draws a frame; processor 0.0 ms a frame (0.00 threads busy)"
        );
    }

    /// Writes a run's worth of phase lines, as a log holds them, for the
    /// parsers (the fit script, the phase-line script with `"(\d+)
    /// draws/frame"`): a self A/B of the switch that changes nothing, 24
    /// phases of 30 s at the 60 cap, with a frame line every 5 s between.
    /// The file is `larp-ab-phase-sample.log` in the temporary folder.
    #[test]
    fn a_sample_of_phase_lines_for_the_kit() {
        use std::fmt::Write as _;
        let asked = parse("30,LARP_AB_NOOP").unwrap();
        // A small generator, the same numbers every run.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 2001) as f32 / 1000.0 - 1.0
        };
        let stamp = |s: u64| {
            format!(
                "2026-12-05T14:{:02}:{:02}.000000Z  INFO",
                10 + s / 60,
                s % 60
            )
        };
        let mut text = String::new();
        for number in 0..24u64 {
            let bits = phase_bits(&asked, number);
            let on: Vec<&str> = if bits & 1 != 0 {
                vec!["LARP_AB_NOOP"]
            } else {
                Vec::new()
            };
            let draws = (7400.0 + 150.0 * noise()) as u64;
            for line in 1..6u64 {
                let _ = writeln!(
                    text,
                    "{} larp_gpu::host: frames: 59.9 fps, 16.7 ms/frame (9.1 ms preparing: copies 1.2 ms 20.5 MB; 0.0 ms on the GPU; 0.0 ms copying back 0.0 MB), {} draws/frame; dropped per frame: 0 without a host pipeline (0 being made)",
                    stamp(number * 30 + line * 5),
                    draws + line
                );
            }
            let frames = 1740usize;
            let mean = 16.7 + 0.2 * noise();
            let cpu = 61.0 + 1.5 * noise();
            let line = phase_line(&Ended {
                number,
                bits,
                on: &on,
                frames,
                mean,
                median: mean - 0.03,
                p90: mean + 0.4 + 0.2 * noise(),
                draws: draws * frames as u64,
                cpu_ms: f64::from(cpu) * frames as f64,
                wall_ms: mean * frames as f32,
            });
            let _ = writeln!(text, "{} larp_gpu::ab: {line}", stamp((number + 1) * 30));
        }
        assert_eq!(
            text.lines().filter(|l| l.contains("A/B phase ")).count(),
            24
        );
        assert_eq!(
            text.lines()
                .filter(|l| l.contains("on [LARP_AB_NOOP]"))
                .count(),
            12
        );
        let path = std::env::temp_dir().join("larp-ab-phase-sample.log");
        std::fs::write(&path, text).unwrap();
        println!("sample: {}", path.display());
    }
}
