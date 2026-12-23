//! Replay the golden table in a live `hx` and report drift.
//!
//! Every case of `src/helix/simulator/tests/hx_goldens.toml` is typed into a
//! local `hx` running in tmux (an 80x26 terminal, an empty configuration), and
//! the resulting document is compared with the recorded one. The simulator is
//! not involved: this checks that the table still says what `hx` does, so it
//! is the drift check to run when the pinned `helix-core` changes.
//!
//! With `--scenarios` the cases are the bundled scenarios instead: each one
//! whose setup is a single cursor moves there with keys, types its solution and
//! compares `hx` with the simulator. A difference that
//! `hx_known_divergences.toml` does not list fails the run, and so does a
//! listed scenario that no longer differs.
//!
//! Needs `hx` and `tmux` on `PATH`. The sessions run on a private tmux server
//! with no configuration, so the user's own server does not affect a run. CI
//! runs both modes against a pinned `hx` (`.github/workflows/hx-differential.yml`).
//!
//! Run with: `cargo run --example hx_differential [-- [--scenarios | --write] [--filter TEXT]]`
//!
//! `--write` replaces the recorded text of every replayed case with what `hx`
//! produced and rewrites the table.

use helix_core::Rope;
use helix_trainer::config::ScenarioLoader;
use helix_trainer::config::scenarios::{CursorSpec, Scenario};
use helix_trainer::helix::goldens::{GoldenCase, GoldenTable, KnownDivergences, Probe, Verdict};
use helix_trainer::helix::{AnyModeSimulator, Language, Pos};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread::sleep;
use std::time::Duration;

const TABLE: &str = "src/helix/simulator/tests/hx_goldens.toml";
const ALLOWLIST: &str = "src/helix/simulator/tests/hx_known_divergences.toml";
const HEADER: &str = "# Cases recorded from hx 25.07.1 (see examples/hx_differential.rs).\n\
# Regenerate the expected text with `cargo run --example hx_differential -- --write`.\n\n";
const SETTLE: Duration = Duration::from_millis(60);

/// One thing to send to tmux.
enum Send {
    /// Text typed as it is.
    Literal(String),
    /// A named tmux key such as `Escape` or `C-w`.
    Named(String),
}

/// Prompt commands: the key opens a prompt that the rest of the string fills.
fn prompt_split(key: &str) -> Option<(&str, &str)> {
    ["/", "?", "s", "S", "K", "Alt-K", ":"]
        .iter()
        .find_map(|prompt| {
            let rest = key.strip_prefix(prompt)?;
            let rest = if *prompt == ":" {
                rest
            } else {
                rest.strip_prefix(' ')?
            };
            (!rest.is_empty()).then_some((*prompt, rest))
        })
}

fn named(key: &str) -> Option<String> {
    let simple = match key {
        "Escape" => "Escape",
        "Backspace" => "BSpace",
        "Alt-Backspace" => "M-BSpace",
        "Delete" => "DC",
        "Left" => "Left",
        "Right" => "Right",
        "Up" => "Up",
        "Down" => "Down",
        "\t" => "Tab",
        "\n" => "Enter",
        _ => "",
    };
    if !simple.is_empty() {
        return Some(simple.to_string());
    }
    let (prefix, rest) = key.split_once('-')?;
    let mut chars = rest.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return None;
    };
    match prefix {
        "Ctrl" => Some(format!("C-{ch}")),
        "Alt" => Some(format!("M-{ch}")),
        _ => None,
    }
}

fn sends(key: &str) -> Vec<Send> {
    if let Some(name) = named(key) {
        return vec![Send::Named(name)];
    }
    match prompt_split(key) {
        Some((prompt, text)) => {
            let mut out = sends(prompt);
            out.push(Send::Literal(text.to_string()));
            out.push(Send::Named("Enter".to_string()));
            out
        }
        None => key
            .chars()
            .map(|ch| Send::Literal(ch.to_string()))
            .collect(),
    }
}

/// A tmux server of this process alone, killed on drop.
struct TmuxServer {
    socket: String,
}

impl TmuxServer {
    const SESSION: &str = "hx";

    fn new() -> Self {
        Self {
            socket: format!("hxdiff{}", std::process::id()),
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("tmux");
        command.args(["-L", &self.socket, "-f", "/dev/null"]);
        command
    }

    fn run(&self, args: &[&str]) -> Result<(), String> {
        let status = self
            .command()
            .args(args)
            .status()
            .map_err(|error| format!("tmux: {error}"))?;
        status
            .success()
            .ok_or_else(|| format!("tmux {args:?} failed"))
    }

    fn send(&self, what: &Send) -> Result<(), String> {
        match what {
            Send::Literal(text) => self.run(&[
                "send-keys",
                "-t",
                Self::SESSION,
                "-l",
                "--",
                &argument(text),
            ]),
            Send::Named(name) => self.run(&["send-keys", "-t", Self::SESSION, &argument(name)]),
        }?;
        sleep(SETTLE);
        Ok(())
    }
}

impl Drop for TmuxServer {
    fn drop(&mut self) {
        // A server whose last session has ended is already gone, and `output` hides that
        if let Err(error) = self.command().arg("kill-server").output() {
            eprintln!("tmux: {error}");
        }
    }
}

/// `key` as one tmux argument: an unescaped trailing `;` ends a tmux command.
fn argument(key: &str) -> String {
    match key.strip_suffix(';') {
        Some(head) => format!("{head}\\;"),
        None => key.to_string(),
    }
}

/// `path` as one single-quoted shell word.
fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

fn extension(language: Language) -> &'static str {
    match language {
        Language::Rs => "rs",
        Language::Md => "md",
        Language::Py => "py",
    }
}

/// Where cases are typed: the server running `hx` and the directory of its files.
struct Rig {
    tmux: TmuxServer,
    scratch: tempfile::TempDir,
}

/// Type the case into `hx` and return the file it saved.
fn run_in_hx(case: &GoldenCase, rig: &Rig) -> Result<String, String> {
    let scratch = rig.scratch.path();
    let tmux = &rig.tmux;
    let file = scratch.join(format!("case.{}", extension(case.language)));
    let config = scratch.join("empty.toml");
    std::fs::write(&file, &case.text).map_err(|error| error.to_string())?;
    std::fs::write(&config, "").map_err(|error| error.to_string())?;
    let directory = scratch
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", scratch.display()))?;
    let command = format!(
        "hx -c {} {} 2>/dev/null",
        shell_quote(&config),
        shell_quote(&file)
    );
    tmux.run(&[
        "new-session",
        "-d",
        "-s",
        TmuxServer::SESSION,
        "-c",
        directory,
        "-x",
        "80",
        "-y",
        "26",
        &command,
    ])?;
    let result = (|| {
        sleep(Duration::from_millis(800));
        for setup in [
            ":set-option auto-format false",
            ":set-option insert-final-newline false",
        ] {
            tmux.send(&Send::Literal(setup.to_string()))?;
            tmux.send(&Send::Named("Enter".to_string()))?;
        }
        for key in &case.keys {
            for what in sends(key) {
                tmux.send(&what)?;
            }
        }
        sleep(Duration::from_millis(400));
        for key in case.probe.keys() {
            for what in sends(key) {
                tmux.send(&what)?;
            }
        }
        sleep(Duration::from_millis(300));
        for command in [":w!", ":q!"] {
            tmux.send(&Send::Literal(command.to_string()))?;
            tmux.send(&Send::Named("Enter".to_string()))?;
            sleep(Duration::from_millis(300));
        }
        std::fs::read_to_string(&file).map_err(|error| error.to_string())
    })();
    // The session is usually gone with `:q!`; `output` keeps tmux quiet about it.
    if let Err(error) = tmux
        .command()
        .args(["kill-session", "-t", TmuxServer::SESSION])
        .output()
    {
        eprintln!("tmux: {error}");
    }
    result
}

/// The keys that move a freshly opened document to `cursor`.
fn setup_keys(cursor: Pos) -> Vec<String> {
    let mut keys = vec!["gg".to_string()];
    if cursor.row() > 0 {
        keys.push(format!("{}j", cursor.row()));
    }
    keys.push("gh".to_string());
    if cursor.col() > 0 {
        keys.push(format!("{}l", cursor.col()));
    }
    keys
}

/// `scenario` as a case still without its expected text, or `None` when its
/// setup is not a single cursor.
fn scenario_case(scenario: &Scenario) -> Option<Result<GoldenCase, String>> {
    let CursorSpec::Point(cursor) = scenario.setup.cursor else {
        return None;
    };
    let mut case = GoldenCase {
        id: scenario.id.to_string(),
        text: scenario.setup.file_content.clone(),
        language: scenario.setup.language_or_default(),
        keys: setup_keys(cursor),
        probe: Probe::Selection,
        expected: String::new(),
    };
    Some(check_setup(&case, cursor).map(|()| {
        case.keys.extend(scenario.solution.commands.iter().cloned());
        case
    }))
}

/// Fail unless the setup keys of `case` put the simulator's cursor on `cursor`.
fn check_setup(case: &GoldenCase, cursor: Pos) -> Result<(), String> {
    let mut sim = AnyModeSimulator::new(case.text.clone()).with_language(case.language);
    for key in &case.keys {
        sim.execute_command(key)
            .map_err(|error| format!("setup key {key}: {error}"))?;
    }
    let rope = Rope::from(case.text.as_str());
    let wanted = rope
        .try_line_to_char(cursor.row())
        .map_err(|error| error.to_string())?
        + cursor.col();
    let actual = sim.to_snapshot().block_cursor();
    (actual == wanted)
        .ok_or_else(|| format!("setup keys reach char {actual}, the scenario says {wanted}"))
}

/// The simulator's and `hx`'s text for `case`, `Ok` when both ran.
fn replay_both(case: &GoldenCase, rig: &Rig) -> Result<(String, String), String> {
    let simulated = case
        .simulate()
        .map_err(|error| format!("simulator: {error}"))?;
    Ok((simulated, run_in_hx(case, rig)?))
}

fn run_scenarios(filter: Option<&str>, rig: &Rig) -> Result<(), String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(ALLOWLIST);
    let source = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let known = KnownDivergences::parse(&source)
        .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
    let scenarios = ScenarioLoader::new()
        .load_from_embedded("en")
        .map_err(|error| format!("cannot load the scenarios: {error}"))?;

    let mut replayed = Vec::new();
    let mut failures = 0_usize;
    let mut skipped = 0_usize;
    for scenario in &scenarios {
        if filter.is_some_and(|text| !scenario.id.to_string().contains(text)) {
            continue;
        }
        let Some(case) = scenario_case(scenario) else {
            skipped += 1;
            println!("skip   {}: the setup is not a single cursor", scenario.id);
            continue;
        };
        replayed.push(scenario.id.clone());
        let (simulated, actual) = match case.and_then(|case| replay_both(&case, rig)) {
            Ok(texts) => texts,
            Err(error) => {
                failures += 1;
                println!("ERROR  {}: {error}", scenario.id);
                continue;
            }
        };
        let verdict = known.judge(&scenario.id, simulated == actual);
        failures += usize::from(verdict.is_failure());
        match verdict {
            Verdict::Agrees => println!("ok     {}", scenario.id),
            Verdict::Known(entry) => {
                println!("known  {} ({}): {}", scenario.id, entry.issue, entry.reason);
            }
            Verdict::Unexplained => println!(
                "DIFF   {}\n  simulator: {simulated:?}\n  hx:        {actual:?}",
                scenario.id
            ),
            Verdict::Stale(_) => println!("STALE  {}: listed, but it agrees", scenario.id),
        }
    }
    if filter.is_none() {
        for entry in known.unmatched(&replayed) {
            failures += 1;
            println!("STALE  {}: listed, but not a replayed scenario", entry.id);
        }
    }
    println!("{} replayed, {skipped} skipped", replayed.len());
    (failures == 0).ok_or_else(|| format!("{failures} scenario(s) failed"))
}

fn run_table(filter: Option<&str>, write: bool, rig: &Rig) -> Result<(), String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(TABLE);
    let source = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let mut table = GoldenTable::parse(&source)
        .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;

    let mut drift = 0_usize;
    for case in &mut table.cases {
        if filter.is_some_and(|text| !case.id.contains(text)) {
            continue;
        }
        match run_in_hx(case, rig) {
            Ok(actual) if actual == case.expected => println!("ok     {}", case.id),
            Ok(actual) => {
                drift += 1;
                println!(
                    "DRIFT  {}\n  recorded: {:?}\n  hx:       {:?}",
                    case.id, case.expected, actual
                );
                if write {
                    case.expected = actual;
                }
            }
            Err(error) => {
                drift += 1;
                println!("ERROR  {}: {error}", case.id);
            }
        }
    }

    if write {
        let text = table
            .render()
            .map_err(|error| format!("cannot render the table: {error}"))?;
        std::fs::write(&path, format!("{HEADER}{text}"))
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        println!("table written");
        return Ok(());
    }
    (drift == 0).ok_or_else(|| format!("{drift} case(s) drifted"))
}

/// Which cases a run replays.
enum Mode {
    /// The golden table against its recorded text.
    Table { write: bool },
    /// The bundled scenarios against the simulator.
    Scenarios,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let mode = match (has("--scenarios"), has("--write")) {
        (true, true) => {
            eprintln!("--write records the golden table and does not go with --scenarios");
            return ExitCode::FAILURE;
        }
        (true, false) => Mode::Scenarios,
        (false, write) => Mode::Table { write },
    };
    let filter = args
        .iter()
        .position(|arg| arg == "--filter")
        .and_then(|at| args.get(at + 1))
        .map(String::as_str);
    let rig = match tempfile::tempdir() {
        Ok(scratch) => Rig {
            tmux: TmuxServer::new(),
            scratch,
        },
        Err(error) => {
            eprintln!("cannot create a temporary directory: {error}");
            return ExitCode::FAILURE;
        }
    };
    let result = match mode {
        Mode::Table { write } => run_table(filter, write, &rig),
        Mode::Scenarios => run_scenarios(filter, &rig),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
