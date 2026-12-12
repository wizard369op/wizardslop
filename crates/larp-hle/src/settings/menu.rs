//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A, B, X, Y and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Insert, Delete, Tab and the page keys
//! (`crate::modules::gameinput` gives the buttons held at each of its polls,
//! and every key and mouse button down). While it is open, and until
//! everything is let go after it closes, the title is given no pad,
//! keyboard or mouse input. The Keys page waits for a key to give an
//! action. Drawn by `larp_gpu::overlay`.

use std::time::{Duration, Instant};

use larp_game::settings::{Page, Target, When};
use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use super::{Pick, QUEUED, State, file, save, state};
use crate::modules::gameinput::keys::{self, ACTIONS, Layout, Mode};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// An option, or an action's keys, back to the default.
pub const RESET: u32 = 0x200;
/// Another key for an action (the Keys page).
pub const ADD: u32 = 0x400;

/// Escape, which leaves the wait for a key.
const ESCAPE: u8 = 0x1B;
/// The longest an action's keys are shown in the value column.
const KEYS_WIDTH: usize = (WHEN_AT - VALUE_AT - 2) as usize;
/// Not the menu's: F7 switches the `first_person` option, menu open or not.
pub const FIRST_PERSON: u32 = 0x800;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

const COLUMNS: u16 = 76;
/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 14;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 34;
const WHEN_AT: u16 = 60;
/// Rows of the selected option's description.
const ABOUT_ROWS: usize = 2;
/// Rows of when its change takes effect.
const EFFECT_ROWS: usize = 2;

/// The wait for a key for an action (the Keys page).
struct Capture {
    /// By index into [`ACTIONS`].
    action: usize,
    /// The key goes with the action's keys, not in place of them.
    add: bool,
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per page: the row the cursor is on and the first one shown.
    cursor: [usize; PAGES.len()],
    top: [usize; PAGES.len()],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default).
    edit: Option<usize>,
    /// What was held at the last poll.
    held: u32,
    /// The keys, mouse buttons and wheel notches down at the last poll:
    /// only a key pressed after it is taken for an action.
    down: Vec<u8>,
    capture: Option<Capture>,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next panel (a refused change).
    note: Option<String>,
}

const PAGES: [Page; 4] = [Page::Picture, Page::Controls, Page::Keys, Page::Untested];
const PAGE_NAMES: [&str; 4] = ["Picture", "Controls", "Keys", "Untested"];

/// The options of page `page`, by index into the state's.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    (0..s.opts.len())
        .filter(|&i| s.opts[i].def.page == PAGES[page])
        .collect()
}

/// The Keys page's rows: the actions of the layout in force, by index
/// into [`ACTIONS`], then `None`, every key of the layout back to its
/// default.
fn key_rows(layout: Layout) -> Vec<Option<usize>> {
    (0..ACTIONS.len())
        .filter(|&i| ACTIONS[i].layout == layout)
        .map(Some)
        .chain([None])
        .collect()
}

/// The rows of page `page`.
fn rows_on(s: &State, page: usize) -> usize {
    if PAGES[page] == Page::Keys {
        key_rows(keys::controls().layout).len()
    } else {
        on_page(s, page).len()
    }
}

/// Where `pick` stands in an option's picks: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// The menu's share of a poll of the input: `held`, the actions held now,
/// whether anything at all is pressed, and the keys, mouse buttons and
/// wheel notches down (virtual keys; `keys::WHEEL_UP` and `keys::WHEEL_DOWN`
/// for a notch). True if the title is to get no input from this poll.
pub fn input(held: u32, anything: bool, down: &[u8]) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson)
    {
        // Its choices are off, on.
        change(s, o, Some(usize::from(!crate::firstperson::on())));
        if s.menu.open {
            show(s);
        }
    }
    let new: Vec<u8> = down.iter().copied().filter(|k| !s.menu.down.contains(k)).collect();
    s.menu.down.clear();
    s.menu.down.extend_from_slice(down);
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            s.menu.swallow = false;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    if s.menu.capture.is_some() {
        if pressed & BACK != 0 || new.contains(&ESCAPE) || !new.is_empty() {
            take_key(s, pressed, &new);
            show(s);
        }
        return true;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
        if s.menu.open {
            show(s);
        }
    }
    true
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.capture = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = true;
    overlay::hide();
}

fn act_on(s: &mut State, act: u32) {
    s.menu.note = None;
    let page = s.menu.page;
    let len = rows_on(s, page);
    let at = s.menu.cursor[page].min(len.saturating_sub(1));
    if let Some(e) = s.menu.edit {
        let Some(&o) = on_page(s, page).get(at) else {
            s.menu.edit = None;
            return;
        };
        let n = s.opts[o].def.choices.len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & RESET != 0 {
            s.menu.edit = Some(0);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 && len > 0 {
        s.menu.cursor[page] = (at + len - 1) % len;
    } else if act & DOWN != 0 && len > 0 {
        s.menu.cursor[page] = (at + 1) % len;
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGES.len() - 1) % PAGES.len();
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGES.len();
    } else if act & BACK != 0 {
        close(s);
        return;
    } else if PAGES[page] == Page::Keys {
        act_on_keys(s, at, act);
    } else if let Some(&o) = on_page(s, page).get(at) {
        let fixed = s.opts[o].def.env.filter(|_| s.opts[o].env.is_some());
        if act & (CONFIRM | RESET) != 0
            && let Some(var) = fixed
        {
            s.menu.note = Some(format!("Fixed by {var} in the environment: not changed here."));
        } else if act & CONFIRM != 0 {
            s.menu.edit = Some(index(s.opts[o].wanted));
        } else if act & RESET != 0 {
            change(s, o, None);
        }
    }
    // The cursor's row stays in view.
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

/// The Keys page's share of `act`, on its row `at`.
fn act_on_keys(s: &mut State, at: usize, act: u32) {
    let layout = keys::controls().layout;
    match key_rows(layout).get(at).copied().flatten() {
        Some(i) if act & (CONFIRM | ADD) != 0 => {
            s.menu.capture = Some(Capture {
                action: i,
                add: act & CONFIRM == 0,
            });
        }
        Some(i) if act & RESET != 0 => {
            if s.binds[i].is_some() {
                set_keys(s, i, None);
                write(s);
            }
        }
        None if act & (CONFIRM | RESET) != 0 => {
            let changed: Vec<usize> = (0..ACTIONS.len())
                .filter(|&i| ACTIONS[i].layout == layout && s.binds[i].is_some())
                .collect();
            for &i in &changed {
                set_keys(s, i, None);
            }
            s.menu.note = Some(if changed.is_empty() {
                "Every key is on its default already.".to_owned()
            } else {
                format!("{} back to the default keys; {}", plural(changed.len(), "action"), write(s))
            });
        }
        _ => {}
    }
}

fn plural(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// The wait for a key ends: with the first key or button pressed after it
/// began, or with Escape or a pad's B (nothing changed).
fn take_key(s: &mut State, pressed: u32, new: &[u8]) {
    let Some(c) = s.menu.capture.take() else { return };
    s.menu.repeat = None;
    if new.contains(&ESCAPE) || (pressed & BACK != 0 && new.is_empty()) {
        return;
    }
    let Some(&vk) = new.iter().find(|&&k| !keys::reserved(k)) else {
        s.menu.note = Some("F9 and F10 are the layer's keys: choose another.".to_owned());
        s.menu.capture = Some(c);
        return;
    };
    let mut to = if c.add { keys::controls().keys_of(c.action).to_vec() } else { Vec::new() };
    if !to.contains(&vk) {
        to.push(vk);
    }
    set_keys(s, c.action, Some(to));
    let also: Vec<&str> = keys::controls().also(c.action, vk).into_iter().map(|j| ACTIONS[j].label).collect();
    let saved = write(s);
    s.menu.note = Some(if also.is_empty() {
        saved
    } else {
        format!("{} is also: {}.", keys::key_shown(vk), also.join(", "))
    });
}

/// Action `i`'s keys become `to` (`None` the default; keys equal to the
/// default are the default): in the file's text and in force at once.
/// [`write`] saves the file.
fn set_keys(s: &mut State, i: usize, to: Option<Vec<u8>>) {
    let a = &ACTIONS[i];
    let to = to.filter(|k| k.as_slice() != a.keys);
    if s.binds[i] == to {
        return;
    }
    let was = keys::write_keys(s.binds[i].as_deref().unwrap_or(a.keys));
    s.binds[i].clone_from(&to);
    let text = to.as_deref().map_or_else(|| "default".to_owned(), keys::write_keys);
    s.file.set(&format!("key_{}", a.id), &text, Page::Keys);
    keys::update(|c| c.binds.clone_from(&s.binds));
    println!(
        "settings       menu: key_{} {was} -> {}, at once",
        a.id,
        keys::write_keys(to.as_deref().unwrap_or(a.keys))
    );
}

/// The file written as it stands; what became of it, for the menu.
fn write(s: &State) -> String {
    match save(&s.path, &s.file.text()) {
        Ok(()) => "Written to the settings file.".to_owned(),
        Err(e) => {
            println!("settings       not written to {} ({e})", s.path.display());
            format!("Not written to the settings file ({e}).")
        }
    }
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
    if def.target == Target::Upscaler
        && s.live
        && let Some(taa) = s.opts.iter_mut().find(|opt| opt.def.key == "taa")
        && taa.wanted.is_none()
        && taa.running.is_none()
        && taa.env.is_none()
    {
        taa.queued = Some(None);
        QUEUED.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// Words of `text` in lines of at most `width` characters.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span {
        column,
        text: text.into(),
        tone,
    }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => ("now", Tone::Now),
        When::Reset => ("now, resets", Tone::Now),
        When::Start(_) => ("next start", Tone::Later),
    }
}

/// The panel for the menu as it stands, shown from the next present.
fn show(s: &State) {
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    let mut title = vec![span(1, "Settings", Tone::Heading)];
    // The page names, right-aligned.
    let names = PAGE_NAMES.iter().map(|n| n.len() as u16 + 2).sum::<u16>() + 2 * (PAGE_NAMES.len() as u16 - 1);
    let mut column = COLUMNS - 1 - names;
    for (i, name) in PAGE_NAMES.iter().enumerate() {
        let tone = if i == page { Tone::Value } else { Tone::Dim };
        let text = if i == page {
            format!("[{name}]")
        } else {
            format!(" {name} ")
        };
        let width = text.len() as u16 + 2;
        title.push(span(column, text, tone));
        column += width;
    }
    rows.push(row(Band::Title, title));
    if PAGES[page] == Page::Keys {
        show_keys(s, rows);
        return;
    }
    let about_page = match PAGES[page] {
        Page::Picture => "Read in the title's code.",
        Page::Untested => "Read by the title; their effect on this host is not known.",
        Page::Controls => "The keyboard and the mouse; the keys are on the next page.",
        Page::Keys => "",
    };
    rows.push(row(
        Band::Plain,
        vec![
            span(1, about_page, Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    for slot in 0..VISIBLE {
        let Some(&o) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let opt = &s.opts[o];
        let selected = top + slot == at;
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let mut spans = vec![span(LABEL_AT, opt.def.label, label_tone)];
        match (&opt.env, s.menu.edit.filter(|_| selected)) {
            (Some((text, _)), _) => {
                spans.push(span(VALUE_AT, text.clone(), Tone::Fixed));
                spans.push(span(WHEN_AT, "environment", Tone::Fixed));
            }
            (None, Some(e)) => {
                spans.push(span(
                    VALUE_AT,
                    format!("< {} >", opt.text(pick(e))),
                    Tone::Value,
                ));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, w, t));
            }
            (None, None) => {
                spans.push(span(VALUE_AT, opt.text(opt.wanted), Tone::Value));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, w, t));
            }
        }
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }
    rows.push(rule());
    let selected = list.get(at).map(|&o| &s.opts[o]);
    let mut about = selected.map_or_else(Vec::new, |o| wrap(o.def.about, (COLUMNS - 2) as usize));
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    let (effect, effect_tone, state_line) = match selected {
        Some(o) => match (&o.env, o.def.env) {
            (Some((text, _)), Some(var)) => (
                format!("Fixed by {var}={text} in the environment; the file's value is not used."),
                Tone::Fixed,
                String::new(),
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) {
                    Tone::Now
                } else {
                    Tone::Later
                };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    format!("This run: {}.", o.text(o.running))
                } else {
                    super::ours_status(o.def.target)
                };
                (file::when(when), tone, running)
            }
        },
        None => (String::new(), Tone::Dim, String::new()),
    };
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, effect_tone)]));
    }
    let line = s.menu.note.clone().unwrap_or(state_line);
    rows.push(row(Band::Plain, vec![span(1, line, Tone::Later)]));
    if s.manager.is_none() && selected.is_some_and(|o| o.def.target.in_block()) {
        let last = rows.len() - 1;
        rows[last] = row(
            Band::Plain,
            vec![span(
                1,
                "No hooks for this build: the title's settings are not changed.",
                Tone::Fixed,
            )],
        );
    }
    rows.push(rule());
    let hints = if s.menu.edit.is_some() {
        "Left/Right choose   A/Enter set   Y/Del default   B/Esc cancel"
    } else {
        "Up/Down move   Left/Right page   A/Enter change   B/Esc close   F10 hide"
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    overlay::show(Panel {
        columns: COLUMNS,
        rows,
    });
}

/// What a mode is called on the Keys page.
fn mode_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Foot => "on foot",
        Mode::Vehicle => "in a vehicle",
        Mode::Both => "shared",
        Mode::Aiming => "aiming",
        Mode::Driving => "driving",
        Mode::Flying => "flying",
        Mode::Map => "map",
    }
}

/// `text` cut to `width` characters.
fn fit(text: String, width: usize) -> String {
    if text.chars().count() <= width {
        return text;
    }
    let mut cut: String = text.chars().take(width - 3).collect();
    cut.push_str("...");
    cut
}

/// The rest of the Keys page's panel, after its title row: the same rows
/// as the other pages', so the panel keeps its size.
fn show_keys(s: &State, mut rows: Vec<Row>) {
    let page = s.menu.page;
    let c = keys::controls();
    let list = key_rows(c.layout);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let about_page = match c.layout {
        Layout::Pc => "Keyboard and mouse keys of the PC layout.",
        Layout::Pad => "Keyboard keys of the pad layout: each key a pad button.",
    };
    rows.push(row(
        Band::Plain,
        vec![
            span(1, about_page, Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    let waiting = s.menu.capture.as_ref();
    for slot in 0..VISIBLE {
        let Some(&r) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let spans = match r {
            Some(i) => {
                let a = &ACTIONS[i];
                let mut spans = vec![span(LABEL_AT, a.label, label_tone)];
                match waiting.filter(|w| w.action == i) {
                    Some(w) => spans.push(span(
                        VALUE_AT,
                        if w.add { "< another key >" } else { "< press a key >" },
                        Tone::Value,
                    )),
                    None => {
                        let changed = s.binds[i].is_some();
                        let shown = fit(keys::keys_shown(c.keys_of(i)), KEYS_WIDTH);
                        spans.push(span(VALUE_AT, shown, if changed { Tone::Now } else { Tone::Value }));
                    }
                }
                if a.layout == Layout::Pc {
                    spans.push(span(WHEN_AT, mode_text(a.mode), Tone::Dim));
                }
                spans
            }
            None => vec![span(LABEL_AT, "Every key back to its default", label_tone)],
        };
        rows.push(row(if selected { Band::Selected } else { Band::Plain }, spans));
    }
    rows.push(rule());
    let (about, effect) = match list.get(at).copied().flatten() {
        Some(i) => {
            let a = &ACTIONS[i];
            let mut about = format!("Default: {}.", keys::keys_shown(a.keys));
            let shared: Vec<String> = c
                .keys_of(i)
                .iter()
                .filter_map(|&vk| {
                    let also = c.also(i, vk);
                    (!also.is_empty()).then(|| {
                        let labels: Vec<&str> = also.iter().map(|&j| ACTIONS[j].label).collect();
                        format!("{} is also: {}.", keys::key_shown(vk), labels.join(", "))
                    })
                })
                .collect();
            if !shared.is_empty() {
                about.push(' ');
                about.push_str(&shared.join(" "));
            }
            (about, file::when(When::Now))
        }
        None => (
            format!(
                "Every action of the {} layout on its default keys again.",
                if c.layout == Layout::Pc { "PC" } else { "pad" }
            ),
            "Takes effect at once. The other layout's keys stay as they are.".to_owned(),
        ),
    };
    let mut about = wrap(&about, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Now)]));
    }
    let line = s.menu.note.clone().unwrap_or_else(keys::status);
    rows.push(row(Band::Plain, vec![span(1, line, Tone::Later)]));
    rows.push(rule());
    let hints = match waiting {
        Some(_) => "Press a key or a mouse button   Esc/B cancel   F9, F10 are the layer's",
        None => "Up/Down move   A/Enter set   X/Ins add   Y/Del default   B/Esc close",
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    overlay::show(Panel {
        columns: COLUMNS,
        rows,
    });
}
