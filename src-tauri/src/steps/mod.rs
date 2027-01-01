//! Topgrade's steps, for choosing which ones to skip: the identifiers the
//! installed topgrade accepts in `[misc] disable` (asked from topgrade
//! itself), with names and platforms from a table generated from topgrade's
//! source (`known.rs`).

mod known;

use std::path::PathBuf;
use std::sync::Mutex;

use regex::Regex;
use serde::Serialize;

use crate::runner;
use crate::topgrade_config as config;

/// A step as topgrade's source defines it (see `scripts/gen-topgrade-steps.py`).
pub struct KnownStep {
    /// Identifier in `[misc] disable` and `--disable`.
    pub id: &'static str,
    /// Names topgrade's end-of-run summary uses for it (`Hermes Agent`).
    pub names: &'static [&'static str],
    pub linux: bool,
    pub macos: bool,
    /// Off unless named in `--only`; not worth offering.
    pub deprecated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepInfo {
    pub id: String,
    pub label: String,
    /// Other names topgrade prints for it (for search).
    pub names: Vec<String>,
    /// Found by the last dry run (Overview's sources).
    pub detected: bool,
    pub skipped: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedSteps {
    /// For display (`~/.config/topgrade.toml`).
    pub config_path: String,
    /// The config can't be read or parsed; nothing can be changed until the
    /// user fixes it.
    pub error: Option<String>,
    /// Steps topgrade supports on this OS, plus anything skipped.
    pub steps: Vec<StepInfo>,
    /// Skipped identifiers topgrade doesn't know (it refuses to start until
    /// they are removed).
    pub unknown: Vec<String>,
    /// The step list came from the installed topgrade, not the built-in table.
    pub from_topgrade: bool,
    /// `topgrade.d` or `[include]` files may skip more steps.
    pub other_files: bool,
    /// Topgrade version the built-in table comes from.
    pub table_version: &'static str,
}

/// What the login shell told us about topgrade.
#[derive(Debug, Clone, Default, PartialEq)]
struct Probe {
    xdg_config_home: Option<String>,
    /// `None` if topgrade couldn't be asked (not installed, very old).
    ids: Option<Vec<String>>,
}

static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

const BOGUS_STEP: &str = "__topgrade_gui_list_steps__";
const XDG_MARKER: &str = "<<topgrade-gui-xdg:";

/// Asks topgrade (through the login shell, like a run) for its step list:
/// an unknown `--disable` value makes it print all valid ones. Cached once
/// that worked.
fn probe() -> Probe {
    if let Some(probe) = PROBE.lock().unwrap().clone() {
        return probe;
    }
    let script = format!(
        "printf '\\n{XDG_MARKER}%s>>\\n' \"$XDG_CONFIG_HOME\"; {} --disable {BOGUS_STEP} 2>&1",
        runner::topgrade_cmd()
    );
    let probe = runner::login_shell_output(&script)
        .map(|out| parse_probe(&out))
        .unwrap_or_default();
    if probe.ids.is_some() {
        *PROBE.lock().unwrap() = Some(probe.clone());
    }
    probe
}

fn parse_probe(output: &str) -> Probe {
    let xdg = output
        .split(XDG_MARKER)
        .nth(1)
        .and_then(|rest| rest.split(">>").next())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let flat = output.split_whitespace().collect::<Vec<_>>().join(" ");
    let ids = Regex::new(r"\[possible values: ([^\]]*)\]")
        .unwrap()
        .captures(&flat)
        .map(|c| {
            c[1].split(',')
                .map(str::trim)
                .filter(|id| {
                    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                })
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|ids| !ids.is_empty());
    Probe {
        xdg_config_home: xdg,
        ids,
    }
}

fn runs_here(step: &KnownStep) -> bool {
    !step.deprecated
        && if cfg!(target_os = "macos") {
            step.macos
        } else {
            step.linux
        }
}

fn known(id: &str) -> Option<&'static KnownStep> {
    known::STEPS.iter().find(|s| s.id == id)
}

/// `custom_commands` → `Custom commands`.
fn humanize(id: &str) -> String {
    let text = id.replace('_', " ");
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The summary name if the step has one kind of name (`Brew Cask`, `Brew
/// Cask (ARM)`), else the identifier in words (`system`: `System update`,
/// `Pi-hole` → `System`).
fn label(id: &str) -> String {
    let names = known(id).map(|s| s.names).unwrap_or_default();
    match names.first() {
        Some(first) if names.iter().all(|n| words(n).starts_with(&words(first))) => {
            first.to_string()
        }
        _ => humanize(id),
    }
}

/// Lower-case words outside parentheses: `Brew Cask (ARM)` → `brew cask`.
fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut depth = 0i32;
    for c in name.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if depth == 0 && c.is_alphanumeric() => word.extend(c.to_lowercase()),
            _ if !word.is_empty() => out.push(std::mem::take(&mut word)),
            _ => {}
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Whether a step header (`Yarn Package Manager`, `macOS system update`)
/// and a summary name (`yarn`, `System update`) likely mean the same step:
/// same words, one inside the other at word boundaries, or initials
/// (`Node Package Manager` = `npm`).
fn names_match(header: &str, summary: &str) -> bool {
    let (a, b) = (words(header), words(summary));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let contains =
        |long: &[String], short: &[String]| long.windows(short.len()).any(|w| w == short);
    let initials: String = a.iter().filter_map(|w| w.chars().next()).collect();
    a == b
        || contains(&a, &b)
        || contains(&b, &a)
        || (a.len() > 1 && b.len() == 1 && initials == b[0])
}

/// Identifiers offered: the installed topgrade's (if known), else the
/// built-in table; only those that run on this OS.
fn supported(probe: &Probe) -> Vec<String> {
    match &probe.ids {
        Some(ids) => ids
            .iter()
            .filter(|id| known(id).is_none_or(runs_here))
            .cloned()
            .collect(),
        None => known::STEPS
            .iter()
            .filter(|s| runs_here(s))
            .map(|s| s.id.to_string())
            .collect(),
    }
}

fn config_path(probe: &Probe) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    config::config_path(probe.xdg_config_home.as_deref(), &home)
}

/// Everything the Settings screen shows. `detected` are the step headers of
/// the last dry run.
pub fn load(detected: &[String]) -> SkippedSteps {
    let probe = probe();
    let path = config_path(&probe);
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let dir = config::config_dir(probe.xdg_config_home.as_deref(), &home);
    let text = config::read(&path);
    let (skipped, error) = match &text {
        Ok(Some(text)) => match config::disabled(text) {
            Ok(list) => (list, None),
            Err(e) => (Vec::new(), Some(format!("{}: {e}", path.display()))),
        },
        Ok(None) => (Vec::new(), None),
        Err(e) => (Vec::new(), Some(e.clone())),
    };
    let text = text.ok().flatten();
    let mut result = catalog(&probe, detected, &skipped);
    result.config_path = match path.strip_prefix(&home) {
        Ok(rest) if !home.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    };
    result.error = error;
    result.other_files = config::has_other_files(&dir, text.as_deref());
    result
}

fn catalog(probe: &Probe, detected: &[String], skipped: &[String]) -> SkippedSteps {
    let supported = supported(probe);
    let mut steps: Vec<StepInfo> = supported
        .iter()
        .map(|id| {
            let names: Vec<String> = known(id)
                .map(|s| s.names.iter().map(|n| n.to_string()).collect())
                .unwrap_or_default();
            StepInfo {
                id: id.clone(),
                label: label(id),
                detected: detected.iter().any(|h| {
                    names.iter().any(|n| names_match(h, n)) || names_match(h, &humanize(id))
                }),
                skipped: skipped.contains(id),
                names,
            }
        })
        .collect();
    // Skipped for another OS (shared dotfiles): still shown, so it can be
    // turned back on.
    let all = probe
        .ids
        .clone()
        .unwrap_or_else(|| known::STEPS.iter().map(|s| s.id.to_string()).collect());
    for id in skipped {
        if !supported.contains(id) && all.contains(id) {
            steps.push(StepInfo {
                id: id.clone(),
                label: label(id),
                names: Vec::new(),
                detected: false,
                skipped: true,
            });
        }
    }
    steps.sort_by_key(|s| s.label.to_lowercase());
    SkippedSteps {
        config_path: String::new(),
        error: None,
        steps,
        unknown: skipped
            .iter()
            .filter(|id| !all.contains(id))
            .cloned()
            .collect(),
        from_topgrade: probe.ids.is_some(),
        other_files: false,
        table_version: known::SOURCE_VERSION,
    }
}

/// Skips `id` from now on (or stops skipping it). Only steps topgrade
/// supports can be added; anything can be removed.
pub fn set(id: &str, skip: bool, detected: &[String]) -> Result<SkippedSteps, String> {
    let probe = probe();
    if skip && !supported(&probe).iter().any(|s| s == id) {
        return Err(format!("`{id}` isn't a Topgrade step on this computer"));
    }
    config::update(&config_path(&probe), id, skip)?;
    Ok(load(detected))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepRef {
    pub id: String,
    pub label: String,
    /// Already in `[misc] disable`.
    pub skipped: bool,
}

/// The step behind a result line (`summary`, e.g. `Hermes Agent`) or, for
/// steps without one, its header (`step`). `None` if unsure.
pub fn find(summary: Option<&str>, step: &str) -> Option<StepRef> {
    let probe = probe();
    let text = config::read(&config_path(&probe))
        .ok()
        .flatten()
        .unwrap_or_default();
    let commands = config::custom_commands(&text);
    let skipped = config::disabled(&text).unwrap_or_default();
    resolve(&supported(&probe), summary, step, &commands).map(|id| StepRef {
        label: label(&id),
        skipped: skipped.contains(&id),
        id,
    })
}

fn resolve(
    supported: &[String],
    summary: Option<&str>,
    step: &str,
    commands: &[String],
) -> Option<String> {
    let offered = |id: &str| supported.iter().any(|s| s == id).then(|| id.to_string());
    if let Some(summary) = summary {
        if let Some(found) = known::STEPS.iter().find(|s| s.names.contains(&summary)) {
            return offered(found.id);
        }
        // Keys topgrade builds at run time.
        if summary.starts_with("Remote (") {
            return offered("remotes");
        }
        if summary.starts_with("Vagrant (") {
            return offered("vagrant");
        }
        if commands.iter().any(|c| c == summary) {
            return offered("custom_commands");
        }
    }
    // Only the header: accept a single clear match.
    let mut matches = supported.iter().filter(|id| {
        let names = known(id).map(|s| s.names).unwrap_or_default();
        names.iter().any(|n| words(n) == words(step)) || words(&humanize(id)) == words(step)
    });
    match (matches.next(), matches.next()) {
        (Some(id), None) => Some(id.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn hermes_agent_is_in_the_table() {
        let hermes = known("hermes_agent").expect("hermes_agent");
        assert_eq!(hermes.names, ["Hermes Agent"]);
        assert!(hermes.linux && hermes.macos);
        assert_eq!(label("hermes_agent"), "Hermes Agent");
    }

    #[test]
    fn table_has_unique_identifiers() {
        let mut seen = std::collections::HashSet::new();
        for step in known::STEPS {
            assert!(seen.insert(step.id), "duplicate {}", step.id);
            assert!(step
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        }
        assert!(known::STEPS.len() > 150);
    }

    #[test]
    fn table_knows_platforms() {
        assert!(runs_here(known("system").unwrap()));
        assert!(known("mas").unwrap().macos && !known("mas").unwrap().linux);
        assert!(known("flatpak").unwrap().linux && !known("flatpak").unwrap().macos);
        assert!(!known("winget").unwrap().linux && !known("winget").unwrap().macos);
        assert!(!runs_here(known("nix_helper").unwrap()), "deprecated");
    }

    #[test]
    fn labels() {
        assert_eq!(label("brew_cask"), "Brew Cask");
        assert_eq!(label("system"), "System");
        assert_eq!(label("shell"), "Shell");
        assert_eq!(label("custom_commands"), "Custom commands");
        assert_eq!(label("some_new_step"), "Some new step");
    }

    /// Real output of `topgrade --disable x` (topgrade 18.0.0), shortened.
    const CLAP_ERROR: &str = "error: invalid value '__topgrade_gui_list_steps__' for '--disable <STEP>...'\n  [possible values: am, adless, hermes_agent, home_manager,\n flatpak, winget, system]\n\nFor more information, try '--help'.\n";

    #[test]
    fn parses_topgrade_step_list() {
        let out = format!("motd from .zshrc\n\n{XDG_MARKER}/home/s/.xdg>>\n{CLAP_ERROR}");
        let probe = parse_probe(&out);
        assert_eq!(probe.xdg_config_home.as_deref(), Some("/home/s/.xdg"));
        assert_eq!(
            probe.ids,
            Some(ids(&[
                "am",
                "adless",
                "hermes_agent",
                "home_manager",
                "flatpak",
                "winget",
                "system"
            ]))
        );
    }

    #[test]
    fn missing_topgrade_gives_no_list() {
        let probe = parse_probe(&format!(
            "\n{XDG_MARKER}>>\nsh: topgrade: command not found\n"
        ));
        assert_eq!(probe, Probe::default());
    }

    #[test]
    fn supported_follows_installed_topgrade_and_os() {
        let probe = Probe {
            xdg_config_home: None,
            ids: Some(ids(&[
                "hermes_agent",
                "winget",
                "flatpak",
                "mas",
                "brand_new_step",
            ])),
        };
        let list = supported(&probe);
        assert!(list.contains(&"hermes_agent".to_string()));
        assert!(
            list.contains(&"brand_new_step".to_string()),
            "newer topgrade"
        );
        assert!(!list.contains(&"winget".to_string()));
        assert!(!list.contains(&"tart".to_string()), "not in this topgrade");
        let local = if cfg!(target_os = "macos") {
            "mas"
        } else {
            "flatpak"
        };
        assert!(list.contains(&local.to_string()));
        // Without topgrade, the built-in table.
        let builtin = supported(&Probe::default());
        assert!(builtin.contains(&"hermes_agent".to_string()));
        assert!(!builtin.contains(&"winget".to_string()));
    }

    #[test]
    fn catalog_marks_detected_skipped_and_unknown() {
        let probe = Probe {
            xdg_config_home: None,
            ids: Some(ids(&[
                "hermes_agent",
                "node",
                "yarn",
                "system",
                "winget",
                "go",
            ])),
        };
        let detected = ids(&[
            "macOS system update",
            "Node Package Manager",
            "Yarn Package Manager",
        ]);
        let result = catalog(
            &probe,
            &detected,
            &ids(&["hermes_agent", "winget", "typo_step"]),
        );
        let get = |id: &str| result.steps.iter().find(|s| s.id == id).cloned();
        assert!(get("hermes_agent").unwrap().skipped);
        assert!(!get("hermes_agent").unwrap().detected);
        assert!(get("system").unwrap().detected);
        assert!(get("node").unwrap().detected, "npm = Node Package Manager");
        assert!(get("yarn").unwrap().detected);
        assert!(!get("go").unwrap().detected);
        // Skipped for another OS: shown so it can be turned back on.
        assert!(get("winget").unwrap().skipped);
        assert_eq!(result.unknown, ["typo_step"]);
        assert!(result.from_topgrade);
    }

    #[test]
    fn resolves_failed_steps() {
        let supported = supported(&Probe::default());
        let r = |summary: Option<&str>, step: &str| {
            resolve(&supported, summary, step, &ids(&["Backup"]))
        };
        assert_eq!(
            r(Some("Hermes Agent"), "Hermes Agent").as_deref(),
            Some("hermes_agent")
        );
        assert_eq!(
            r(Some("npm"), "Node Package Manager").as_deref(),
            Some("node")
        );
        assert_eq!(
            r(Some("System update"), "macOS system update").as_deref(),
            Some("system")
        );
        assert_eq!(
            r(Some("Remote (pi@raspberry)"), "Remote (pi@raspberry)").as_deref(),
            Some("remotes")
        );
        assert_eq!(
            r(Some("Backup"), "Backup").as_deref(),
            Some("custom_commands")
        );
        // Header only (no summary line matched).
        assert_eq!(r(None, "Hermes Agent").as_deref(), Some("hermes_agent"));
        assert_eq!(r(None, "Something else"), None);
        // Known but not on this OS.
        let other = if cfg!(target_os = "macos") {
            "Flatpak"
        } else {
            "Mac App Store"
        };
        assert_eq!(r(Some(other), other), None);
    }

    #[test]
    fn header_and_summary_names() {
        assert!(names_match("Node Package Manager", "npm"));
        assert!(names_match("Yarn Package Manager", "yarn"));
        assert!(names_match("macOS system update", "System update"));
        assert!(names_match("Brew - Cask", "Brew Cask (ARM)"));
        assert!(!names_match("pipx", "pi"));
        assert!(!names_match("Go", "Google Cloud SDK"));
    }
}
