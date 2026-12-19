//! The layer's settings for the title (`larp_game::settings`): the
//! settings file beside the saves, the values it gives put into the
//! title's settings blocks at the title's own points, and the menu over
//! the game that changes them (F10, [`input`]). The keyboard and the mouse
//! are set here too: the layer's own options of the Controls page, and
//! each action's keys (the file's `key_<action>` lines, the Keys page),
//! given to the input (`crate::modules::gameinput::keys`). The launcher
//! writes the same file.
//!
//! How a value reaches the title: at the entry of every
//! `frame_settings_mgr_apply` ([`applying`]), the block the title is about
//! to make current gets every value of ours, so the boot apply has them
//! before anything reads them. What this run puts in is fixed at the start
//! for an option that takes effect at the next start. An option that takes
//! effect while the title runs is changed the way the title's menu pages
//! change a setting: at the entry of the condition of the settings
//! manager's update ([`asking`]), which the title asks every frame, a copy
//! of the current block with the new value goes to the manager's set. The set keeps it as
//! pending, which the update then commits through the apply, or, for a
//! field of the title's restart list, as restart-pending with a frame
//! reset asked for, which the render thread commits at its next frame
//! boundary before it makes the renderer's resources again
//! (`larp_game::settings::When::Reset`).

mod file;
mod menu;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

use larp_game::hooks::SettingsManager;
use larp_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Setting, Target, When, size, size_of};

use crate::modules::gameinput::keys::{self, ACTIONS};

pub use menu::{ADD, BACK, CONFIRM, DOWN, FIRST_PERSON, LEFT, NEXT_PAGE, PREV_PAGE, RESET, RIGHT, TOGGLE, UP, input};

/// An option's value: one of its choices, or `None`, the title's own (the
/// layer's, for one of the layer's options).
type Pick = Option<usize>;

struct Opt {
    def: &'static Setting,
    /// The file's value.
    wanted: Pick,
    /// What this run puts into the title: the file's value at the start for
    /// an option that takes effect at the next start, the last one given to
    /// the title for one that takes effect at once.
    running: Pick,
    /// A change of an option that takes effect at once, waiting for the
    /// manager's next update.
    queued: Option<Pick>,
    /// The title's own value as its blocks carry it where ours is not in
    /// them (read at its first apply for every option).
    title: Option<f64>,
    /// The environment's value, when a variable fixes the option: its text
    /// and the number.
    env: Option<(String, f64)>,
}

impl Opt {
    /// The number this run writes, if any.
    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
    }

    /// When a change takes effect in this run. One of the layer's own
    /// options does not go through the title's settings manager.
    fn when(&self, live: bool) -> When {
        match self.def.when {
            When::Now | When::Reset if !live && self.def.target.in_block() => {
                When::Start("no hook of the condition of the settings manager's update")
            }
            When::Reset if matches!(self.def.target, Target::Upscaler | Target::UpscalerScale) && !larp_gpu::dlss::live() => {
                When::Start("none of DLSS, FSR and XeSS is there, or no hook of the title's frame reset")
            }
            w => w,
        }
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(ours) = self.def.target.layer_default() => format!("default ({ours})"),
            None if self.def.key == "taa" && larp_gpu::dlss::external_active() && !keep_game_taa() => {
                "default (0)".to_owned()
            }
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    /// A number as its choice's text if one has it.
    fn number(&self, v: f64) -> String {
        if let Some(c) = self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            return c.text.to_owned();
        }
        if let Target::OutputSize { .. } = self.def.target {
            let (w, h) = size_of(v);
            return format!("{w}x{h}");
        }
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    /// Per action of [`ACTIONS`]: the file's keys for it, `None` for its
    /// default. Given to the input at once when changed.
    binds: Vec<Option<Vec<u8>>>,
    menu: menu::Menu,
    /// The title's settings manager as the hooks found it, and whether its
    /// update is hooked (changes at once).
    manager: Option<&'static SettingsManager>,
    live: bool,
    /// The title's first apply was seen.
    applied: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// A change waits for the manager's update: the one thing the update's
/// hook reads while none does.
static QUEUED: AtomicBool = AtomicBool::new(false);

/// Opt-in (`LARP_KEEP_GAME_TAA=1`) to keep the title's own TAA pass enabled
/// when DLSS or FSR is active instead of bypassing it.
fn keep_game_taa() -> bool {
    static KEEP: OnceLock<bool> = OnceLock::new();
    *KEEP.get_or_init(|| {
        std::env::var("LARP_KEEP_GAME_TAA").is_ok_and(|v| {
            let trimmed = v.trim();
            trimmed == "1"
                || trimmed.eq_ignore_ascii_case("true")
                || trimmed.eq_ignore_ascii_case("on")
                || trimmed.eq_ignore_ascii_case("yes")
        })
    })
}

fn effective_block_value(
    key: &str,
    explicit: Option<f64>,
    external_upscaler_active: bool,
    keep_taa: bool,
) -> Option<f64> {
    if explicit.is_some() {
        return explicit;
    }
    if key == "taa" && external_upscaler_active && !keep_taa {
        return Some(0.0);
    }
    None
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn output_size_alias(text: &str) -> &str {
    let t = text.trim();
    if t.eq_ignore_ascii_case("4k") || t.eq_ignore_ascii_case("2160p") {
        "3840x2160"
    } else if t.eq_ignore_ascii_case("1440p") {
        "2560x1440"
    } else if t.eq_ignore_ascii_case("1080p") {
        "1920x1080"
    } else if t.eq_ignore_ascii_case("936p") {
        "1664x936"
    } else if t.eq_ignore_ascii_case("720p") {
        "1280x720"
    } else {
        t
    }
}

/// `text` as an output size if it is the native ultrawide size `taken` at
/// the start: never one that was not taken (no switch, a Series S, another
/// build, or a size of the title's own).
fn native_output_size(text: &str, taken: Option<(u32, u32)>) -> Option<f64> {
    let wanted = larp_gpu::ultrawide::parse_size(text)?;
    (Some(wanted) == taken).then(|| size(wanted.0, wanted.1))
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    let lookup = if matches!(s.target, Target::OutputSize { .. }) {
        output_size_alias(value)
    } else {
        value
    };
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(lookup))
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .map(Some)
}

/// The environment's value for `s`, if a variable fixes it.
fn env(s: &Setting) -> Option<(String, f64)> {
    let var = s.env?;
    let text = std::env::var(var).ok()?;
    match env_value(s, &text) {
        Some(v) => Some((text.trim().to_owned(), v)),
        None => {
            tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
            None
        }
    }
}

fn env_value(s: &Setting, text: &str) -> Option<f64> {
    match s.target {
        // One of the option's own values, by its text (as the catalog
        // says), or a part from 0.33 to 1.
        Target::UpscalerScale => match s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())) {
            Some(c) => Some(c.value),
            None => text.trim().parse::<f64>().ok().filter(|v| (0.33..=1.0).contains(v)),
        },
        // The workload experiments each allow one choice. Keep the
        // file and menu's full choice lists independent of those limits.
        Target::Field { .. } => match s.env? {
            "LARP_LOD_SCALE" => text.trim().parse::<f64>().ok().filter(|&v| v == 0.75),
            "LARP_REFLECTION_QUALITY" | "LARP_GI_QUALITY" | "LARP_SUN_SHADOW_QUALITY"
            | "LARP_LOCAL_SHADOW_QUALITY" | "LARP_VOLUMETRIC_LIGHTING" if text.trim().eq_ignore_ascii_case("low") => {
                s.choices.iter().find(|c| c.text == "low").map(|c| c.value)
            }
            "LARP_FRAME_RATE" => text
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|r| (1..=1000).contains(r))
                .map(f64::from),
            _ => None,
        },
        // One of the option's own values, by its text, or its number; off
        // also leaves the title's upscaler unhooked
        // (`larp_gpu::dlss::wanted`).
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            "3" => Some(3.0),
            "4" if s.target == Target::FrameGenerator => Some(4.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A strength from 0 to 1, or off.
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        // One of the option's own values, by its text.
        Target::Reflex => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The same, or the variable's numbers: 0 none, 1 or 2 one picture
        // to each frame, 3 two, 4 three.
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the title's sizes, by its text (`2560x1440`) or shorthand
        // (`1440p`); or the native ultrawide size taken at the start
        // (`larp_gpu::ultrawide::accept`), and only that one.
        Target::OutputSize { .. } => {
            let key = output_size_alias(text);
            s.choices
                .iter()
                .find(|c| c.text.eq_ignore_ascii_case(key))
                .map(|c| c.value)
                .or_else(|| native_output_size(key, larp_gpu::ultrawide::asked()))
        }
        // The levels down, 0 to 2 (0 or 1 for a switch), or one of the
        // option's own values.
        Target::TextureDetail | Target::FirstPerson => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" if s.target == Target::TextureDetail => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // `pc` or `pad`; `auto`, `off` or `on`.
        Target::KeysLayout | Target::VehicleCamera => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // `0`, `off` turn it off; `1`, `on` on.
        Target::MouseLook | Target::RawMouse | Target::MouseInvert => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A factor from 0.05 to 10 (the menu offers 0.25 to 3).
        Target::MouseSensitivity => text.trim().parse::<f64>().ok().filter(|v| (0.05..=10.0).contains(v)),
        // Milliseconds from 0 (at once, or `off`) to 2000.
        Target::SteerEase | Target::ThrottleEase => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=2000.0).contains(v)),
        },
        // One of the option's own values, by its text, or upstream larp's
        // other names for them.
        Target::ButtonPrompts => larp_game::prompts::Choice::parse(text).map(|c| c.value()),
    }
}

/// Gives the layer the value of one of its own options that takes effect
/// while the title runs (`None`: its default); nothing for the others.
fn ours(target: Target, value: Option<f64>) {
    use larp_gpu::reflex::{self, Mode};
    match target {
        Target::Reflex => reflex::set(match value {
            Some(0.0) => Mode::Off,
            Some(2.0) => Mode::Boost,
            _ => Mode::On,
        }),
        Target::FrameGeneration => {
            larp_gpu::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => larp_gpu::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::UpscalerScale => larp_gpu::dlss::ask_scale(value.unwrap_or(larp_gpu::dlss::DEFAULT_SCALE)),
        Target::Sharpening => larp_gpu::sharpen::ask(value.unwrap_or(0.0)),
        Target::FrameGenerator => larp_gpu::dlssfg::ask_generator(value.map(|v| v as u32)),
        Target::TextureDetail => larp_gpu::cardmem::ask_texture_drop(value.unwrap_or(0.0) as u32),
        Target::KeysLayout => keys::update(|c| {
            c.layout = if value == Some(1.0) { keys::Layout::Pad } else { keys::Layout::Pc };
        }),
        Target::MouseLook => keys::update(|c| c.mouse_look = value != Some(0.0)),
        Target::RawMouse => keys::update(|c| c.raw_look = value != Some(0.0)),
        Target::VehicleCamera => crate::modules::gameinput::camera::set_recentring(value.unwrap_or(0.0) as u8),
        Target::MouseSensitivity => keys::update(|c| c.sensitivity = value.unwrap_or(1.0) as f32),
        Target::MouseInvert => keys::update(|c| c.invert = value == Some(1.0)),
        Target::SteerEase => keys::update(|c| c.steer_ms = value.unwrap_or(200.0) as u32),
        Target::ThrottleEase => keys::update(|c| c.throttle_ms = value.unwrap_or(0.0) as u32),
        // Read once at the start, before the hook is placed (`button_prompts`).
        Target::ButtonPrompts => {}
        Target::FirstPerson => crate::firstperson::set(value == Some(1.0)),
        Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

/// How one of the layer's own options stands, where it can say: a line
/// for the menu, empty with nothing to say.
fn ours_status(target: Target) -> String {
    match target {
        Target::Reflex => larp_gpu::reflex::status(),
        Target::FrameGeneration => larp_gpu::dlssfg::status(),
        Target::Upscaler | Target::UpscalerScale => larp_gpu::dlss::status(),
        Target::Sharpening => larp_gpu::sharpen::status(),
        Target::FrameGenerator => larp_gpu::dlssfg::status(),
        Target::TextureDetail => larp_gpu::cardmem::texture_drop_status(),
        Target::KeysLayout => keys::status(),
        Target::ButtonPrompts => larp_game::prompts::status(),
        Target::RawMouse => crate::modules::gameinput::camera::status(),
        Target::VehicleCamera => crate::modules::gameinput::camera::recentring_status(),
        Target::MouseLook
        | Target::MouseSensitivity
        | Target::MouseInvert
        | Target::SteerEase
        | Target::ThrottleEase
        | Target::FirstPerson
        | Target::Field { .. }
        | Target::OutputSize { .. } => String::new(),
    }
}

/// The settings file's keys that are the layer's own and no option of the
/// menu: `larp run` reads them before the title starts ([`layer_value`]).
pub const LAYER_KEYS: &[&str] = &["pipeline_cache_dir", "keep_graphics_pipelines"];

/// The value of one of the layer's own keys ([`LAYER_KEYS`]) in the
/// settings file at `settings`, as written (its last line); none without
/// the file or the key.
pub fn layer_value(settings: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(settings).ok()?;
    layer_value_in(&text, key)
}

fn layer_value_in(text: &str, key: &str) -> Option<String> {
    let file = file::File::parse(text);
    let mut value = None;
    for e in file.entries() {
        if e.key == key {
            value = Some(e.value.to_owned());
        }
    }
    value
}

#[cfg(test)]
mod layer_tests {
    use super::{LAYER_KEYS, SETTINGS, file, layer_value_in};

    #[test]
    fn a_layer_key_is_read_as_written_whatever_its_section() {
        let text = "[picture]\nresolution = default\n\n[layer]\npipeline_cache_dir = D:\\larp cache\\pipelines ; mine\n";
        assert_eq!(layer_value_in(text, "pipeline_cache_dir").as_deref(), Some(r"D:\larp cache\pipelines"));
    }

    #[test]
    fn the_last_line_of_a_layer_key_counts_and_a_missing_key_is_none() {
        let text = "pipeline_cache_dir = D:\\a\npipeline_cache_dir = default\n";
        assert_eq!(layer_value_in(text, "pipeline_cache_dir").as_deref(), Some("default"));
        assert_eq!(layer_value_in("[picture]\n", "pipeline_cache_dir"), None);
    }

    #[test]
    fn layer_keys_are_no_menu_options_and_the_default_file_has_each() {
        let text = file::default_text();
        for key in LAYER_KEYS {
            assert!(SETTINGS.iter().all(|s| s.key != *key), "{key} is also an option");
            assert_eq!(layer_value_in(&text, key).as_deref(), Some("default"), "{key}");
        }
    }
}

/// Writes the file's text, through a new file put in its place.
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// The output size this run asks the title for, from `LARP_RESOLUTION` or
/// the settings file; `None` leaves the title's own.
pub fn requested_resolution() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    s.opts
        .iter()
        .find(|o| matches!(o.def.target, Target::OutputSize { .. }))
        .and_then(Opt::written)
        .map(size_of)
}

/// The button prompts this run is asked for, from `LARP_PROMPTS` or the
/// settings file (automatic when neither says), and which of them said it.
/// Call after [`load`].
pub fn button_prompts() -> (larp_game::prompts::Choice, &'static str) {
    use larp_game::prompts::Choice;
    let guard = state();
    let Some(o) = guard
        .as_ref()
        .and_then(|s| s.opts.iter().find(|o| o.def.target == Target::ButtonPrompts))
    else {
        return (Choice::Auto, "default");
    };
    let from = if o.env.is_some() {
        "LARP_PROMPTS"
    } else if o.running.is_some() {
        "settings"
    } else {
        "default"
    };
    (o.written().and_then(Choice::from_value).unwrap_or(Choice::Auto), from)
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs.
pub fn load(path: PathBuf) {
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!(
                    "settings       {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS
        .iter()
        .map(|def| Opt {
            def,
            wanted: None,
            running: None,
            queued: None,
            title: None,
            env: env(def),
        })
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    let mut binds: Vec<Option<Vec<u8>>> = vec![None; ACTIONS.len()];
    for e in file.entries() {
        // Read by `larp run` before the title starts.
        if LAYER_KEYS.contains(&e.key) {
            continue;
        }
        if let Some(i) = keys::action_of_key(e.key) {
            match keys::parse_keys(e.value) {
                Some(b) => binds[i] = b,
                None => tracing::warn!(
                    "settings: {} line {}: `{}` is not a list of keys for {} (default, none, or key names such as \
                     `Shift, X`; F9 and F10 are the layer's), ignored",
                    path.display(),
                    e.line,
                    e.value,
                    e.key
                ),
            }
            continue;
        }
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        match parse(o.def, e.value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    for o in &mut opts {
        o.running = o.wanted;
        ours(o.def.target, o.written());
    }
    keys::update(|c| c.binds.clone_from(&binds));
    let changed: Vec<String> = binds
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.as_ref().map(|k| format!("{}={}", ACTIONS[i].id, keys::write_keys(k))))
        .collect();
    println!(
        "keys           {}",
        if changed.is_empty() {
            "every action on its default keys".to_owned()
        } else {
            format!("off their defaults: {}", changed.join(", "))
        }
    );
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    println!(
        "settings       {}: {}{}",
        path.display(),
        if set.is_empty() {
            "every option at default (the title's own values)".to_owned()
        } else {
            format!(
                "{} of {} options set: {}",
                set.len(),
                opts.len(),
                set.join(", ")
            )
        },
        if fixed.is_empty() {
            String::new()
        } else {
            format!("; fixed by the environment: {}", fixed.join(", "))
        }
    );
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        if let Some(value) = o.written() {
            let (width, height) = size_of(value);
            larp_gpu::set_present_size(width, height);
        }
        let given = match (&o.env, o.running) {
            (Some((_, v)), _) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            (None, Some(i)) => format!("{} from {}", o.def.choices[i].text, path.display()),
            (None, None) => "the title's own, its saved setting".to_owned(),
        };
        println!("resolution     the title's output size this run: {given}");
    }
    *state() = Some(State {
        path,
        file,
        opts,
        binds,
        menu: menu::Menu::default(),
        manager: None,
        live: false,
        applied: false,
    });
}

/// The title's settings manager is hooked: its apply always, its update's
/// condition if `live` (else every change waits for the next start).
pub fn hooked(manager: &'static SettingsManager, live: bool) {
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        larp_gpu::on_report(count::report);
    }
}

/// Diagnostics: what the hooks of the manager's update and of its condition
/// saw since the last report, so a run's log says whether a change made in
/// the menu was given, held by a flag of the manager ([`asking`] gives
/// nothing while either is set), and committed by an update.
#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use larp_game::hooks::SettingsManager;

    /// The manager's offsets, read at every entry without the state's lock.
    pub(super) static TABLE: OnceLock<&'static SettingsManager> = OnceLock::new();
    /// Updates entered, and times the update's condition was asked.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    /// Of them, with the pending flag set and with the restart flag set at
    /// entry, whether or not a change of ours waited.
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    /// Of them, with a change of ours waiting, and of those held by a flag.
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    /// Sets of ours given, and of those the title took as no change.
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    /// At the update's entry.
    ///
    /// # Safety
    /// As [`super::updating`].
    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        // SAFETY: the manager's flag bytes (the caller; offsets of the table).
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    /// The report's line: when the update ran or a change of ours waits.
    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` must be a settings block of [`BLOCK_SIZE`] bytes.
unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read`], and the block writable.
unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

/// The value an option has in a settings block; `None` for one of the
/// layer's own options.
///
/// # Safety
/// As [`read`].
unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::KeysLayout
            | Target::MouseLook
            | Target::RawMouse
            | Target::VehicleCamera
            | Target::MouseSensitivity
            | Target::MouseInvert
            | Target::SteerEase
            | Target::ThrottleEase
            | Target::ButtonPrompts
            | Target::FirstPerson => None,
        }
    }
}

/// Puts an option's value into a settings block; nothing for one of the
/// layer's own options.
///
/// # Safety
/// As [`write`].
unsafe fn put(block: *mut u8, target: Target, v: f64) {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = size_of(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
                // Below 3840x2160 the title's 4K interface layout (+0x638)
                // at its size (+0x63C/+0x640): the interface keeps its
                // place and scale, and the pool sized for it in
                // apps\larp hooks.rs (ui_pool_for_resolution) holds it.
                if (w, h) != (3840, 2160) {
                    write(block, 0x638, Kind::Bool, 1.0);
                    write(block, 0x63C, Kind::U32, 3840.0);
                    write(block, 0x640, Kind::U32, 2160.0);
                }
            }
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::KeysLayout
            | Target::MouseLook
            | Target::RawMouse
            | Target::VehicleCamera
            | Target::MouseSensitivity
            | Target::MouseInvert
            | Target::SteerEase
            | Target::ThrottleEase
            | Target::ButtonPrompts
            | Target::FirstPerson => {}
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: our
/// values into `block`, which the title is about to make current; the
/// title's own values read from it first where ours are not in it.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes,
/// writable, and not read by another thread meanwhile.
pub unsafe fn applying(block: *mut u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    let external_upscaler = larp_gpu::dlss::external_active();
    let keep_taa = keep_game_taa();
    let mut ours = Vec::new();
    let mut workload = Vec::new();
    for o in &mut s.opts {
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { get(block, o.def.target) }) else {
            continue;
        };
        let value = effective_block_value(o.def.key, o.written(), external_upscaler, keep_taa);
        if first && larp_gpu::cardzones::times() && o.def.env.is_some() && matches!(o.def.target, Target::Field { .. }) {
            let applied = value.unwrap_or(was);
            let change = if applied == was { String::new() } else { format!(" (was {})", o.number(was)) };
            workload.push(format!("{} {}{change}", o.def.key, o.number(applied)));
        }
        match value {
            None => o.title = Some(was),
            Some(v) => {
                if first {
                    o.title = Some(was);
                }
                // SAFETY: as above, and writable (the caller).
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("LARP_FRAME_RATE") && o.env.is_some() && was != v {
                    println!(
                        "frame rate     the title's settings held a cap of {was} frames a second: made {v} (LARP_FRAME_RATE)"
                    );
                }
            }
        }
    }
    if first {
        if !workload.is_empty() {
            println!("settings       workload at first apply (LARP_CARD_TIMES), {}", workload.join(", "));
        }
        println!(
            "settings       the title's first settings apply: {}",
            if ours.is_empty() {
                "nothing of ours in it".to_owned()
            } else {
                format!("ours put in: {}", ours.join(", "))
            }
        );
    }
}

/// At the entry of `frame_settings_mgr_update(manager)`, in a diagnostics
/// build: counted.
///
/// # Safety
/// `manager` must be the title's settings manager.
#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    // SAFETY: the caller's.
    unsafe { count::entered(manager) };
}

/// At the entry of `frame_settings_mgr_needs_update(manager)`: a change
/// waiting to take effect in this run goes to the manager's set in a copy
/// of its current block, unless the manager holds a pending or a
/// restart-pending block of its own (then at a later frame).
///
/// The place is the title's: the manager's update is a node of a job
/// graph the title begins every frame, and this function is the node's
/// condition. With the settings file idle and nothing pending it answers
/// no and the update is not entered, which is every frame of the world;
/// the update itself is no place to hand a change over. The condition is
/// asked every frame, after the frame before's run of the graph was waited
/// for and before this one's update can be queued, so the set races with
/// no update, and its answer then has the pending flag the set raised:
/// the update commits the change in the same frame. A change of the
/// restart list needs no update (`larp_game::settings::When::Reset`).
///
/// # Safety
/// `manager` must be the title's settings manager, at the entry of its
/// update's condition.
pub unsafe fn asking(manager: usize) {
    #[cfg(feature = "diagnostics")]
    count::asked();
    if !QUEUED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    // SAFETY: the manager's flag bytes (the caller; offsets of the table).
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    // Aligned as the title's own blocks; a copy the title only reads.
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    // SAFETY: the manager's current block, BLOCK_SIZE bytes; written only
    // on this thread (by the apply).
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE)
    };
    let mut given = Vec::new();
    let external_upscaler = larp_gpu::dlss::external_active();
    let keep_taa = keep_game_taa();
    for o in &mut s.opts {
        let Some(pick) = o.queued.take() else {
            continue;
        };
        o.running = pick;
        if o.def.target.in_block()
            && let Some(v) = effective_block_value(
                o.def.key,
                pick.map(|i| o.def.choices[i].value),
                external_upscaler,
                keep_taa,
            )
            .or(o.title)
        {
            // SAFETY: our copy, BLOCK_SIZE bytes.
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    QUEUED.store(false, Ordering::Release);
    drop(guard);
    if given.is_empty() {
        return;
    }
    // SAFETY: the manager's vtable and its set slot (the table); the set
    // reads the copy (frame_settings_copy into its pending block) and does
    // not keep it.
    let changed = unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 =
            std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize)
    };
    #[cfg(feature = "diagnostics")]
    count::given(changed & 1 != 0);
    println!(
        "settings       given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed & 1 != 0 {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

/// The calling thread, for the log.
fn thread() -> String {
    // SAFETY: a plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

#[cfg(test)]
mod tests {
    use larp_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Target, When, size_of};

    use super::{Opt, effective_block_value, env_value, parse, put};

    fn setting(key: &str) -> &'static larp_game::settings::Setting {
        SETTINGS.iter().find(|s| s.key == key).expect(key)
    }

    #[test]
    fn trial_values_are_specific_to_their_fields() {
        let lod = setting("lod_scale");
        let reflections = setting("reflection_quality");
        for good in ["0.75", " .75 ", "0.750"] {
            assert_eq!(env_value(lod, good), Some(0.75));
        }
        assert_eq!(env_value(reflections, " LOW "), Some(0.0));
        for bad in ["", "0", "1", "high", "0.5", "NaN", "inf", "default"] {
            assert_eq!(env_value(lod, bad), None, "{bad:?}");
            assert_eq!(env_value(reflections, bad), None, "{bad:?}");
        }
        assert_eq!(env_value(lod, "low"), None);
        assert_eq!(env_value(reflections, "0.75"), None);
        assert_eq!(env_value(setting("frame_rate"), "60"), Some(60.0));
        assert_eq!(env_value(setting("frame_rate"), "0.75"), None);
        assert_eq!(env_value(setting("upscaler_mode"), "performance"), Some(0.5));
    }

    #[test]
    fn workload_trials_write_only_the_selected_reset_field() {
        for (key, var, at) in [
            ("directional_shadow_quality", "LARP_SUN_SHADOW_QUALITY", 0x4a0),
            ("global_illumination_quality", "LARP_GI_QUALITY", 0x4a8),
            ("local_shadow_quality", "LARP_LOCAL_SHADOW_QUALITY", 0x4b8),
            ("reflection_quality", "LARP_REFLECTION_QUALITY", 0x4c4),
            ("volumetrics_lighting_quality", "LARP_VOLUMETRIC_LIGHTING", 0x5e0),
        ] {
            let s = setting(key);
            assert_eq!(s.env, Some(var));
            assert_eq!(SETTINGS.iter().filter(|o| o.env == s.env).count(), 1);
            assert_eq!(s.when, When::Reset);
            assert_eq!(s.target, Target::Field { at, kind: Kind::I32 });
            assert_eq!(env_value(s, " Low "), Some(0.0));
            for wrong in ["", "0", "off", "medium", "high", "ultra", "NaN", "0.75"] {
                assert_eq!(env_value(s, wrong), None);
            }
            let mut block = [0x55u8; BLOCK_SIZE];
            let mut expected = block;
            expected[at..at + 4].fill(0);
            for _ in 0..2 {
                // SAFETY: this test owns a whole settings block.
                unsafe { put(block.as_mut_ptr(), s.target, env_value(s, "low").unwrap()) };
                assert_eq!(block, expected);
            }
        }
    }

    #[test]
    fn trials_override_the_written_value_and_preserve_the_file_choice() {
        for (key, file, trial, value) in [
            ("lod_scale", "1", "0.75", 0.75),
            ("directional_shadow_quality", "high", "low", 0.0),
            ("global_illumination_quality", "ultra", "low", 0.0),
            ("local_shadow_quality", "medium", "low", 0.0),
            ("volumetrics_lighting_quality", "high", "low", 0.0),
            ("reflection_quality", "high", "low", 0.0),
        ] {
            let def = setting(key);
            let wanted = parse(def, file).unwrap().unwrap();
            let mut opt = Opt {
                def,
                wanted: Some(wanted),
                running: Some(wanted),
                queued: None,
                title: None,
                env: env_value(def, trial).map(|v| (trial.to_owned(), v)),
            };
            assert_eq!(opt.written(), Some(value));
            assert_eq!(opt.wanted, Some(wanted));
            opt.env = None;
            assert_eq!(opt.written(), Some(def.choices[wanted].value));
        }
    }

    #[test]
    fn output_size_parses_exact_and_shorthand_presets() {
        let res = SETTINGS
            .iter()
            .find(|s| matches!(s.target, Target::OutputSize { .. }))
            .expect("resolution setting exists");
        let parsed_dims = |raw: &str| {
            parse(res, raw)
                .flatten()
                .map(|idx| size_of(res.choices[idx].value))
        };
        assert_eq!(parsed_dims("2560x1440"), Some((2560, 1440)));
        assert_eq!(parsed_dims("1440p"), Some((2560, 1440)));
        assert_eq!(parsed_dims("1080P"), Some((1920, 1080)));
        assert_eq!(parsed_dims("936p"), Some((1664, 936)));
        assert_eq!(parsed_dims("720p"), Some((1280, 720)));
        assert_eq!(parsed_dims("4k"), Some((3840, 2160)));
        assert_eq!(parsed_dims("2160p"), Some((3840, 2160)));
        assert_eq!(parse(res, "default"), Some(None));
        assert_eq!(parse(res, "800x600"), None);
    }

    #[test]
    fn a_native_ultrawide_size_is_taken_only_as_accepted_at_the_start() {
        use super::native_output_size;
        let res = SETTINGS.iter().find(|s| matches!(s.target, Target::OutputSize { .. })).expect("resolution setting exists");
        // Not in the title's list, nor in the file or menu's choices.
        assert_eq!(parse(res, "3440x1440"), None);
        // Without a size accepted (no switch, a Series S, another build): refused.
        for size in ["3440x1440", "5120x1440", "3840x1200"] {
            assert_eq!(native_output_size(size, None), None, "{size}");
        }
        // Only the one accepted, never another or a size of the title's own.
        let taken = Some((3440, 1440));
        assert_eq!(native_output_size("3440x1440", taken).map(size_of), Some((3440, 1440)));
        assert_eq!(native_output_size("5120x1440", taken), None);
        assert_eq!(native_output_size("2560x1080", Some((2560, 1080))), None);
        assert_eq!(native_output_size("3840x2160", taken), None);
        assert_eq!(native_output_size("3840x1200", Some((3840, 1200))).map(size_of), Some((3840, 1200)));
        // The title's own sizes are unchanged by it.
        assert_eq!(env_value(res, "2560x1440").map(size_of), Some((2560, 1440)));
    }

    #[test]
    fn taa_bypass_follows_external_upscaler_and_explicit_overrides() {
        // Default TAA is bypassed to 0 when an external upscaler (DLSS/FSR) is active.
        assert_eq!(effective_block_value("taa", None, true, false), Some(0.0));
        // Title's own upscaler leaves TAA untouched so the title's default (1) applies.
        assert_eq!(effective_block_value("taa", None, false, false), None);
        // Explicit user choice (menu or options.ini) always wins over automatic bypass.
        assert_eq!(effective_block_value("taa", Some(1.0), true, false), Some(1.0));
        assert_eq!(effective_block_value("taa", Some(2.0), true, false), Some(2.0));
        // LARP_KEEP_GAME_TAA=1 opt-out preserves the title's TAA pass even with external upscaling.
        assert_eq!(effective_block_value("taa", None, true, true), None);
        // Other settings are unaffected.
        assert_eq!(effective_block_value("sharpen", None, true, false), None);
    }
}
