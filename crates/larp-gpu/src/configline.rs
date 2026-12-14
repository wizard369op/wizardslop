//! The start of a run's configuration lines (`LARP_CONFIG_LINE`, on unless
//! `0`; after our AMD VIctory fork's): every `LARP_*` variable the process was
//! given, the build it was given to, and for the variables the catalog
//! (`crate::catalog`) knows, each switch's default and whether the
//! environment sets it.
//!
//! The fault it answers: some ninety `LARP_*` names decide what the layer
//! does, their defaults live in the code, and no line of a log said what
//! was in force. Two runs meant to differ in one switch could differ in
//! three, and afterwards nothing in the log could tell. These lines are that
//! answer: written before the host makes any D3D12 object, so before a
//! device or an adapter can fail and take the log with it.
//!
//! Nothing reads them back, and no code path changes: a few `INFO` lines,
//! each starting `config:`, and `LARP_CONFIG_LINE=0` is a run without them.

use std::ffi::OsString;

use crate::catalog::{About, Reads};

/// At most this many bytes of switches on one line, the label and the log's
/// own timestamp, level and target not counted.
const LINE: usize = 600;

/// The build the run is, as the line says it.
struct Build {
    /// `diag` (the `diagnostics` feature), `debug` or `release`.
    kind: &'static str,
    /// This crate's features that change what a run does, or `none`.
    features: &'static str,
}

impl Build {
    fn current() -> Build {
        Build {
            kind: if cfg!(feature = "diagnostics") {
                "diag"
            } else if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            features: match (cfg!(feature = "diagnostics"), cfg!(feature = "aftermath")) {
                (true, true) => "aftermath,diagnostics",
                (true, false) => "diagnostics",
                (false, true) => "aftermath",
                (false, false) => "none",
            },
        }
    }
}

/// Writes the lines, unless `LARP_CONFIG_LINE=0`; once a process, whoever
/// calls. Called first thing when the host is made.
pub(crate) fn log() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("LARP_CONFIG_LINE").is_some_and(|v| v == "0") {
            return;
        }
        let env = switches(std::env::vars_os());
        let catalog: Vec<(&'static str, &'static About)> = crate::catalog::all().collect();
        for line in lines(&env, &Build::current(), &catalog) {
            tracing::info!("{}", line);
        }
    });
}

/// The `LARP_*` variables of `vars`, their names as they were given and
/// their values, sorted by name. The case is not part of a name on Windows:
/// a variable set as `larp_x` is read as `LARP_X`, and is logged as it was
/// set, once.
fn switches(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = vars
        .filter(|(name, _)| is_switch(&name.to_string_lossy()))
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect();
    found.sort_by(|a, b| {
        a.0.to_ascii_uppercase()
            .cmp(&b.0.to_ascii_uppercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    found.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    found
}

/// Whether `name` is one of ours: `LARP_` in any case, and a name after it.
fn is_switch(name: &str) -> bool {
    name.len() > 5 && name.is_char_boundary(5) && name[..5].eq_ignore_ascii_case("LARP_")
}

/// Whether `value` makes a switch on, as it is read (`None` for a variable
/// that holds a value and is no switch).
fn is_on(reads: Reads, value: &str) -> Option<bool> {
    match reads {
        Reads::Asked | Reads::One => Some(value == "1"),
        Reads::AskedOn | Reads::Zero => Some(value != "0"),
        Reads::NotZero => Some(!matches!(value.trim(), "" | "0")),
        Reads::Set => Some(true),
        Reads::Value => None,
    }
}

/// The lines, each starting `config: `. Given what to say, so a test can hold
/// the text without a process's environment.
fn lines(env: &[(String, String)], build: &Build, catalog: &[(&str, &About)]) -> Vec<String> {
    let mut lines = vec![format!(
        "config: build {} features={}",
        build.kind, build.features
    )];
    if env.is_empty() {
        lines.push(
            "config: env no LARP_* variable is set: every switch is at its own default".to_owned(),
        );
    } else {
        lines.push(format!(
            "config: env {} LARP_* variable{} set",
            env.len(),
            if env.len() == 1 { " is" } else { "s are" }
        ));
        let tokens: Vec<String> = env
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        lines.extend(chunked("config: env", &tokens));
    }
    // The catalog's variables: each switch's default, and for one the
    // environment sets, whether its value turns it over. A switch set at all
    // is on whatever it holds (`LARP_D3D12_DEBUG=0` is the debug layer on):
    // the line says `on`, not what the value seems to say.
    let (mut default_off, mut default_on, mut set) = (Vec::new(), Vec::new(), Vec::new());
    let mut automatic = Vec::new();
    for (name, about) in catalog {
        let variable = format!("LARP_{name}");
        match env
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&variable))
        {
            Some((_, value)) if about.tuning.is_some() => {
                set.push(format!("{variable}={value} default=auto (ignored in compatibility mode)"));
            }
            None if about.tuning.is_some() => automatic.push((*name).to_owned()),
            Some((_, value)) => set.push(match is_on(about.reads, value) {
                Some(on) => format!(
                    "{variable}={value} default={} now={} {}",
                    about.default,
                    if on { "on" } else { "off" },
                    if on == (about.default == "on") {
                        "as-default"
                    } else {
                        "overrides"
                    }
                ),
                None => format!("{variable}={value} default=[{}]", about.default),
            }),
            None if about.reads == Reads::Value => {}
            None if about.default == "on" => default_on.push((*name).to_owned()),
            None => default_off.push((*name).to_owned()),
        }
    }
    let unknown: Vec<String> = env
        .iter()
        .filter(|(name, _)| {
            !catalog
                .iter()
                .any(|(known, _)| name[5..].eq_ignore_ascii_case(known))
        })
        .map(|(name, _)| name.clone())
        .collect();
    if set.is_empty() {
        lines.push(format!(
            "config: catalog {} variables: none of them set by the environment",
            catalog.len()
        ));
    } else {
        lines.push(format!(
            "config: catalog {} variables: {} set by the environment",
            catalog.len(),
            set.len()
        ));
        lines.extend(chunked("config: catalog set", &set));
    }
    // A name the layer does not read: a typing error, or a switch of another build.
    lines.extend(chunked("config: catalog does not know", &unknown));
    // Each switch's default, so a name that is not in `set` is known to be at it.
    lines.extend(chunked("config: catalog default off", &default_off));
    lines.extend(chunked("config: catalog default on", &default_on));
    lines.extend(chunked("config: catalog automatic", &automatic));
    lines
}

/// `items` packed into lines that start with `label`, at most [`LINE`] bytes
/// each, in the order given (a line holds at least one item, however long).
fn chunked(label: &str, items: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::from(label);
    for item in items {
        if line.len() > label.len() && line.len() + 1 + item.len() > LINE {
            lines.push(std::mem::take(&mut line));
            line.push_str(label);
        }
        line.push(' ');
        line.push_str(item);
    }
    if line.len() > label.len() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(env: &[(&str, &str)]) -> Vec<(String, String)> {
        switches(
            env.iter()
                .map(|(name, value)| (OsString::from(*name), OsString::from(*value))),
        )
    }

    /// The build a test pretends to be: nothing here reads this process's.
    fn build() -> Build {
        Build {
            kind: "diag",
            features: "diagnostics",
        }
    }

    const fn about(default: &'static str, reads: Reads) -> About {
        About {
            text: "",
            tuning: None,
            default,
            reads,
        }
    }

    #[test]
    fn only_larp_variables_are_kept_and_they_are_in_name_order() {
        let env = owned(&[
            ("LARP_ONE_QUEUE", "0"),
            ("RUST_LOG", "info"),
            ("larp_cores", "free"),
            ("LARP_AB", "30,LARP_AB_NOOP"),
            ("LARPING", "no"),
            ("LARP_", "empty name"),
        ]);
        // `LARP_` alone names nothing, `LARPING` is not one.
        let names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["LARP_AB", "larp_cores", "LARP_ONE_QUEUE"]);
    }

    #[test]
    fn a_case_variant_of_a_name_is_logged_once() {
        let env = owned(&[("LARP_X", "1"), ("larp_x", "1")]);
        assert_eq!(env.len(), 1, "{env:?}");
    }

    #[test]
    fn the_lines_name_the_build_and_every_variable_given() {
        let env = owned(&[("LARP_B", "2"), ("LARP_A", "1")]);
        let lines = lines(&env, &build(), &[]);
        assert_eq!(lines[0], "config: build diag features=diagnostics");
        assert_eq!(lines[1], "config: env 2 LARP_* variables are set");
        // Sorted, so two runs are compared by reading one line against one line.
        assert_eq!(lines[2], "config: env LARP_A=1 LARP_B=2");
        // Neither is a name the layer reads.
        assert_eq!(lines[4], "config: catalog does not know LARP_A LARP_B");
    }

    #[test]
    fn no_variable_says_so_instead_of_nothing() {
        let lines = lines(&[], &build(), &[]);
        assert!(
            lines[1].starts_with("config: env no LARP_* variable is set"),
            "{}",
            lines[1]
        );
        assert!(lines.iter().all(|line| line.starts_with("config: ")));
    }

    #[test]
    fn the_catalog_gives_each_switches_default_and_whether_it_was_set() {
        let (queue, priorities, noop, rate) = (
            about("off", Reads::One),
            about("on", Reads::Zero),
            about("off", Reads::Asked),
            about("the saved setting", Reads::Value),
        );
        let catalog = [
            ("AB_NOOP", &noop),
            ("FRAME_RATE", &rate),
            ("ONE_QUEUE", &queue),
            ("TITLE_PRIORITIES", &priorities),
        ];
        let env = owned(&[
            ("LARP_FRAME_RATE", "60"),
            ("LARP_ONE_QUEUE", "1"),
            ("LARP_TITLE_PRIORITIES", "0"),
        ]);
        let text = lines(&env, &build(), &catalog).join("\n");
        // Set by the environment: its value, its default, and that the value
        // turns a default-off switch on.
        assert!(
            text.contains("LARP_ONE_QUEUE=1 default=off now=on overrides"),
            "{text}"
        );
        assert!(
            text.contains("LARP_TITLE_PRIORITIES=0 default=on now=off overrides"),
            "{text}"
        );
        // A value: what it holds, and what is in force without it.
        assert!(
            text.contains("LARP_FRAME_RATE=60 default=[the saved setting]"),
            "{text}"
        );
        assert!(
            text.contains("config: catalog 4 variables: 3 set by the environment"),
            "{text}"
        );
        // Not set: its default alone; one that is set is not in the default lists.
        assert!(
            text.contains("config: catalog default off AB_NOOP"),
            "{text}"
        );
        assert!(
            !text.contains("default off AB_NOOP ONE_QUEUE")
                && !text.contains("config: catalog default on"),
            "{text}"
        );
        assert!(!text.contains("does not know"), "{text}");
    }

    #[test]
    fn a_switch_set_to_its_defaults_own_value_does_not_override_it() {
        let (queue, priorities) = (about("off", Reads::One), about("on", Reads::Zero));
        let catalog = [("ONE_QUEUE", &queue), ("TITLE_PRIORITIES", &priorities)];
        let env = owned(&[("LARP_ONE_QUEUE", "0"), ("LARP_TITLE_PRIORITIES", "1")]);
        let text = lines(&env, &build(), &catalog).join("\n");
        assert!(
            text.contains("LARP_ONE_QUEUE=0 default=off now=off as-default"),
            "{text}"
        );
        assert!(
            text.contains("LARP_TITLE_PRIORITIES=1 default=on now=on as-default"),
            "{text}"
        );
    }

    /// The trap the line is for: a switch that is on when set at all.
    #[test]
    fn a_switch_read_as_set_is_on_with_zero_too() {
        let (debug, times) = (about("off", Reads::Set), about("off", Reads::NotZero));
        let catalog = [("CARD_TIMES", &times), ("D3D12_DEBUG", &debug)];
        let env = owned(&[("LARP_CARD_TIMES", "0"), ("LARP_D3D12_DEBUG", "0")]);
        let text = lines(&env, &build(), &catalog).join("\n");
        assert!(
            text.contains("LARP_D3D12_DEBUG=0 default=off now=on overrides"),
            "{text}"
        );
        assert!(
            text.contains("LARP_CARD_TIMES=0 default=off now=off as-default"),
            "{text}"
        );
        assert_eq!(is_on(Reads::Asked, "true"), Some(false));
        assert_eq!(is_on(Reads::AskedOn, ""), Some(true));
    }

    #[test]
    fn long_lists_are_cut_into_lines_that_keep_every_item_once_and_in_order() {
        let env: Vec<(String, String)> = (0..200)
            .map(|i| (format!("LARP_X{i:03}"), "1".to_owned()))
            .collect();
        let lines = lines(&env, &build(), &[]);
        let listed: Vec<&str> = lines
            .iter()
            .filter(|line| line.starts_with("config: env LARP_"))
            .flat_map(|line| line.split_whitespace().skip(2))
            .collect();
        assert_eq!(listed.len(), env.len());
        assert_eq!(listed[0], "LARP_X000=1");
        assert_eq!(listed[199], "LARP_X199=1");
        for line in &lines {
            assert!(line.len() <= LINE + 30, "{} bytes: {line}", line.len());
        }
        assert!(
            lines.len() > 2,
            "200 switches on one line would be unreadable"
        );
    }

    /// The real catalog, and a spin's environment: the example the report
    /// quotes. Every name our spin script sets is one the catalog knows.
    #[test]
    fn example() {
        let catalog: Vec<(&str, &About)> = crate::catalog::all().collect();
        let env = owned(&[
            ("LARP_AB", "30,LARP_AB_NOOP"),
            ("LARP_CACHE_DIR", r"E:\cache"),
            ("LARP_DATA_DIR", r"E:\data"),
            ("LARP_FRAME_RATE", "60"),
            ("LARP_INPUT_SCRIPT", r"E:\runs\spin.pad.txt"),
            ("LARP_LOG", "info"),
            ("LARP_PLAIN_SAVES", "1"),
            ("LARP_SHADER_REPLACE", r"E:\shader-replace"),
        ]);
        let example = lines(&env, &build(), &catalog);
        for line in &example {
            println!("{line}");
        }
        assert!(example.iter().all(|line| line.starts_with("config: ")));
        assert!(
            !example.iter().any(|line| line.contains("does not know")),
            "{example:?}"
        );
        assert!(
            example
                .iter()
                .any(|line| line.contains("LARP_PLAIN_SAVES=1 default=off now=on overrides"))
        );
        let off: Vec<&str> = example
            .iter()
            .filter_map(|line| line.strip_prefix("config: catalog default off "))
            .flat_map(str::split_whitespace)
            .collect();
        assert!(
            off.contains(&"AB_NOOP")
                && off.contains(&"COMPATIBILITY")
                && off.contains(&"RX_7900_XT_TUNING")
                && !off.contains(&"TITLE_PRIORITY_CAP")
                && !off.contains(&"PLAIN_SAVES"),
            "{off:?}"
        );
        let automatic: Vec<&str> = example
            .iter()
            .filter_map(|line| line.strip_prefix("config: catalog automatic "))
            .flat_map(str::split_whitespace)
            .collect();
        assert_eq!(automatic.len(), 18);
        assert!(automatic.contains(&"TITLE_PRIORITY_CAP") && automatic.contains(&"RAW_MAX"));
        let on = example
            .iter()
            .find(|line| line.starts_with("config: catalog default on"))
            .unwrap();
        assert_eq!(
            on,
            "config: catalog default on ALIAS_SYNC BYTE_OFFSET_VIEWS CONFIG_LINE DSP_CONVOLVE EARLY_DEPTH FAST_HEAP_TABLES FG_HUDLESS FG_HUDLESS_LAYOUT FG_PACE_MADE FG_PRESENT_QUEUE FOLD_SENDS GEOMETRY_WHOLE IME_DETACH JOIN_EDGES KEEP_DRAWN_PIPELINES LOOP_EXIT OPT_COPY_BATCH OPT_LIST_REUSE OPT_RELEASE_HELD OPT_VIEW_MIRROR PIPELINE_BLOBS RAY_TRACING REFLEX_SLEEP TITLE_PRIORITIES TITLE_WATCHDOG"
        );
    }
}
