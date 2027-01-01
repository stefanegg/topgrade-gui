//! Reads and edits the `[misc] disable` list in topgrade's own config file,
//! so runs from the app and from a terminal skip the same steps. Edits go
//! through `toml_edit`, which keeps comments, formatting and every other
//! setting; a file that doesn't parse is never written.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use toml_edit::{Array, DocumentMut, Item, Table, Value};

/// Written at the top of a config file the app has to create.
const NEW_FILE_HEADER: &str = "\
# Topgrade configuration, created by Topgrade GUI to skip steps.
# All options: https://github.com/topgrade-rs/topgrade/blob/main/config.example.toml

[misc]
";

/// Where topgrade looks for its main config, like its `ConfigFile::ensure`:
/// `topgrade.toml` or `topgrade/topgrade.toml` in the XDG config dir
/// (`$XDG_CONFIG_HOME`, else `~/.config`; also on macOS). The first existing
/// one wins; if neither exists topgrade creates the first.
pub fn config_path(xdg_config_home: Option<&str>, home: &Path) -> PathBuf {
    let dir = config_dir(xdg_config_home, home);
    let candidates = [
        dir.join("topgrade.toml"),
        dir.join("topgrade/topgrade.toml"),
    ];
    candidates
        .iter()
        .find(|p| p.exists())
        .unwrap_or(&candidates[0])
        .clone()
}

pub fn config_dir(xdg_config_home: Option<&str>, home: &Path) -> PathBuf {
    match xdg_config_home.filter(|d| Path::new(d).is_absolute()) {
        Some(dir) => PathBuf::from(dir),
        None => home.join(".config"),
    }
}

/// Whether topgrade also merges other files (`topgrade.d/*` or an
/// `[include]` section), which may disable steps this app doesn't show.
pub fn has_other_files(config_dir: &Path, text: Option<&str>) -> bool {
    let dir_has_files = fs::read_dir(config_dir.join("topgrade.d"))
        .map(|entries| entries.flatten().any(|e| e.path().is_file()))
        .unwrap_or(false);
    let includes = text
        .and_then(|t| t.parse::<DocumentMut>().ok())
        .is_some_and(|doc| doc.contains_key("include"));
    dir_has_files || includes
}

/// The file's contents; `None` if it doesn't exist yet.
pub fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Couldn't read {}: {e}", path.display())),
    }
}

/// Step identifiers in `[misc] disable`, in file order.
pub fn disabled(text: &str) -> Result<Vec<String>, String> {
    let doc = parse(text)?;
    let Some(list) = disable_array(&doc)? else {
        return Ok(Vec::new());
    };
    Ok(list
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect())
}

/// Names of the user's `[commands]` (topgrade reports each under its name).
pub fn custom_commands(text: &str) -> Vec<String> {
    parse(text)
        .ok()
        .and_then(|doc| {
            doc.get("commands")
                .and_then(Item::as_table_like)
                .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
        })
        .unwrap_or_default()
}

/// `text` with `id` added to or removed from `[misc] disable`; `None` if
/// nothing changes. Everything else in the file is left as it was. An empty
/// list is removed again (unless it has a comment), so turning a step off
/// and on restores the file.
pub fn set_disabled(text: &str, id: &str, disable: bool) -> Result<Option<String>, String> {
    let mut doc = parse(text)?;
    let current = disable_array(&doc)?.map(|a| a.iter().any(|v| v.as_str() == Some(id)));
    if current.unwrap_or(false) == disable {
        return Ok(None);
    }

    if !doc.contains_key("misc") {
        doc.insert("misc", Item::Table(Table::new()));
    }
    let misc = doc
        .get_mut("misc")
        .and_then(Item::as_table_like_mut)
        .ok_or("`misc` in topgrade's config isn't a table")?;
    if disable {
        match misc.get_mut("disable").and_then(Item::as_array_mut) {
            Some(list) => {
                list.push(id);
                tidy(list);
            }
            None => {
                misc.insert("disable", Item::Value(Value::Array(Array::from_iter([id]))));
            }
        }
    } else {
        let key_comment = misc
            .key("disable")
            .and_then(|k| k.leaf_decor().prefix())
            .and_then(|p| p.as_str())
            .is_some_and(|p| p.contains('#'));
        if let Some(list) = misc.get_mut("disable").and_then(Item::as_array_mut) {
            list.retain(|v| v.as_str() != Some(id));
            let value_comment = list
                .decor()
                .suffix()
                .and_then(|s| s.as_str())
                .is_some_and(|s| s.contains('#'));
            // Drop an empty list, unless that would take a comment with it.
            if list.is_empty() && !key_comment && !value_comment {
                misc.remove("disable");
            } else {
                tidy(list);
            }
        }
    }
    Ok(Some(doc.to_string()))
}

/// Adds or removes `id` in the config at `path` (creating the file if
/// needed). Returns the new list. Fails without writing if the file can't be
/// parsed.
pub fn update(path: &Path, id: &str, disable: bool) -> Result<Vec<String>, String> {
    // One read-modify-write at a time (Settings and a run's results).
    static WRITING: Mutex<()> = Mutex::new(());
    let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let existing = read(path)?;
    let text = existing.as_deref().unwrap_or(NEW_FILE_HEADER);
    let Some(new_text) = set_disabled(text, id, disable).map_err(|e| describe(path, &e))? else {
        return disabled(text);
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Couldn't create {}: {e}", parent.display()))?;
    }
    // Follows a symlinked config (dotfile managers) instead of replacing it.
    fs::write(path, &new_text).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    disabled(&new_text)
}

/// "Topgrade's config file … can't be read: <reason>" for the UI.
pub fn describe(path: &Path, error: &str) -> String {
    format!(
        "{} can't be read, so it was left unchanged: {error}",
        path.display()
    )
}

fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| e.to_string())
}

/// `[misc] disable`, if present; an error if it isn't a list of strings
/// (topgrade would refuse such a file too).
fn disable_array(doc: &DocumentMut) -> Result<Option<&Array>, String> {
    let Some(misc) = doc.get("misc") else {
        return Ok(None);
    };
    let misc = misc.as_table_like().ok_or("`misc` isn't a table")?;
    let Some(item) = misc.get("disable") else {
        return Ok(None);
    };
    let list = item
        .as_array()
        .ok_or("`disable` in `[misc]` isn't a list")?;
    if list.iter().any(|v| v.as_str().is_none()) {
        return Err("`disable` in `[misc]` contains something other than step names".into());
    }
    Ok(Some(list))
}

/// One-line lists get uniform spacing after an edit; multi-line ones (maybe
/// with comments) are left as the user wrote them.
fn tidy(list: &mut Array) {
    if !list.to_string().contains('\n') {
        list.fmt();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"# My topgrade settings
[misc]
# Don't ask for confirmation
assume_yes = true # yes, really

# Steps that never work here
disable = ["emacs", "vim"]

[git]
# Repos to pull
repos = ["~/src/*"]
"#;

    #[test]
    fn reads_the_disable_list() {
        assert_eq!(disabled(SAMPLE).unwrap(), ["emacs", "vim"]);
        assert_eq!(disabled("").unwrap(), Vec::<String>::new());
        assert_eq!(
            disabled("[misc]\nassume_yes = true\n").unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn adding_keeps_comments_and_other_settings() {
        let out = set_disabled(SAMPLE, "hermes_agent", true).unwrap().unwrap();
        assert_eq!(
            out,
            SAMPLE.replace(
                r#"disable = ["emacs", "vim"]"#,
                r#"disable = ["emacs", "vim", "hermes_agent"]"#
            )
        );
    }

    #[test]
    fn comment_after_the_list_is_kept() {
        let text = "[misc]\ndisable = [\"self_update\"] # managed elsewhere\nask_retry = true\n";
        let added = set_disabled(text, "hermes_agent", true).unwrap().unwrap();
        assert_eq!(
            added,
            "[misc]\ndisable = [\"self_update\", \"hermes_agent\"] # managed elsewhere\nask_retry = true\n"
        );
        assert_eq!(
            set_disabled(&added, "hermes_agent", false)
                .unwrap()
                .unwrap(),
            text
        );
    }

    #[test]
    fn removing_keeps_comments_and_other_settings() {
        let out = set_disabled(SAMPLE, "emacs", false).unwrap().unwrap();
        assert_eq!(
            out,
            SAMPLE.replace(r#"disable = ["emacs", "vim"]"#, r#"disable = ["vim"]"#)
        );
    }

    #[test]
    fn off_and_on_again_restores_the_file() {
        let text = "# Comment\n[misc]\nassume_yes = true\n\n[git]\nrepos = []\n";
        let off = set_disabled(text, "hermes_agent", true).unwrap().unwrap();
        assert_eq!(
            off,
            "# Comment\n[misc]\nassume_yes = true\ndisable = [\"hermes_agent\"]\n\n[git]\nrepos = []\n"
        );
        let on = set_disabled(&off, "hermes_agent", false).unwrap().unwrap();
        assert_eq!(on, text);
    }

    #[test]
    fn adds_a_misc_section_when_missing() {
        let text = "# Only git settings\n[git]\nrepos = []\n";
        let out = set_disabled(text, "hermes_agent", true).unwrap().unwrap();
        assert!(out.starts_with(text), "{out}");
        assert_eq!(disabled(&out).unwrap(), ["hermes_agent"]);
    }

    #[test]
    fn emptied_list_with_comments_stays() {
        let out = set_disabled(SAMPLE, "emacs", false).unwrap().unwrap();
        let out = set_disabled(&out, "vim", false).unwrap().unwrap();
        assert_eq!(
            out,
            SAMPLE.replace(r#"disable = ["emacs", "vim"]"#, "disable = []")
        );
        let text = "[misc]\ndisable = [\"vim\"] # broken here\n";
        let out = set_disabled(text, "vim", false).unwrap().unwrap();
        assert_eq!(out, "[misc]\ndisable = [] # broken here\n");
    }

    #[test]
    fn commented_out_example_section_gets_the_list() {
        // Topgrade's generated config has `[misc]` with every option commented out.
        let text = "[misc]\n# disable = [\"system\", \"emacs\"]\n\n# Run these steps first\n# first = [\"chezmoi\"]\n";
        let out = set_disabled(text, "hermes_agent", true).unwrap().unwrap();
        assert_eq!(
            out,
            "[misc]\ndisable = [\"hermes_agent\"]\n# disable = [\"system\", \"emacs\"]\n\n# Run these steps first\n# first = [\"chezmoi\"]\n"
        );
    }

    #[test]
    fn multi_line_lists_keep_their_layout() {
        let text =
            "[misc]\ndisable = [\n    # broken on this Mac\n    \"emacs\",\n    \"vim\",\n]\n";
        let out = set_disabled(text, "vim", false).unwrap().unwrap();
        assert_eq!(
            out,
            "[misc]\ndisable = [\n    # broken on this Mac\n    \"emacs\",\n]\n"
        );
    }

    #[test]
    fn lists_custom_commands() {
        let text = "[commands]\n\"Backup\" = \"restic backup\"\nDotfiles = \"git pull\"\n";
        assert_eq!(custom_commands(text), ["Backup", "Dotfiles"]);
        assert!(custom_commands(SAMPLE).is_empty());
    }

    #[test]
    fn no_change_when_already_in_that_state() {
        assert_eq!(set_disabled(SAMPLE, "vim", true).unwrap(), None);
        assert_eq!(set_disabled(SAMPLE, "hermes_agent", false).unwrap(), None);
    }

    #[test]
    fn invalid_config_is_an_error() {
        for bad in [
            "[misc\ndisable = [\"vim\"]\n",
            "[misc]\ndisable = \"vim\"\n",
            "[misc]\ndisable = [1]\n",
            "misc = 3\n",
        ] {
            assert!(disabled(bad).is_err(), "{bad}");
            assert!(set_disabled(bad, "hermes_agent", true).is_err(), "{bad}");
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("topgrade-gui-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn invalid_file_is_left_untouched() {
        let dir = temp_dir("config-invalid");
        let path = dir.join("topgrade.toml");
        let bad = "# half-edited\n[misc\ndisable = [\"vim\"]\n";
        fs::write(&path, bad).unwrap();
        let err = update(&path, "hermes_agent", true).unwrap_err();
        assert!(err.contains("left unchanged"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_writes_the_file() {
        let dir = temp_dir("config-update");
        let path = dir.join("topgrade.toml");
        fs::write(&path, SAMPLE).unwrap();
        assert_eq!(
            update(&path, "hermes_agent", true).unwrap(),
            ["emacs", "vim", "hermes_agent"]
        );
        assert_eq!(
            update(&path, "hermes_agent", false).unwrap(),
            ["emacs", "vim"]
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), SAMPLE);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_creates_a_missing_file() {
        let dir = temp_dir("config-create");
        let path = dir.join("nested/topgrade.toml");
        assert_eq!(
            update(&path, "hermes_agent", true).unwrap(),
            ["hermes_agent"]
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# Topgrade configuration"), "{text}");
        assert!(
            text.ends_with("[misc]\ndisable = [\"hermes_agent\"]\n"),
            "{text}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn config_location_matches_topgrade() {
        let dir = temp_dir("config-path");
        let home = dir.join("home");
        assert_eq!(config_path(None, &home), home.join(".config/topgrade.toml"));
        // Relative XDG_CONFIG_HOME is ignored, as the XDG spec says.
        assert_eq!(
            config_path(Some("rel"), &home),
            home.join(".config/topgrade.toml")
        );
        let xdg = dir.join("xdg");
        fs::create_dir_all(xdg.join("topgrade")).unwrap();
        fs::write(xdg.join("topgrade/topgrade.toml"), "").unwrap();
        assert_eq!(
            config_path(xdg.to_str(), &home),
            xdg.join("topgrade/topgrade.toml")
        );
        fs::write(xdg.join("topgrade.toml"), "").unwrap();
        assert_eq!(config_path(xdg.to_str(), &home), xdg.join("topgrade.toml"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn notices_other_config_files() {
        let dir = temp_dir("config-other");
        assert!(!has_other_files(&dir, Some(SAMPLE)));
        assert!(has_other_files(
            &dir,
            Some("[include]\npaths = [\"~/x.toml\"]\n")
        ));
        fs::create_dir_all(dir.join("topgrade.d")).unwrap();
        assert!(!has_other_files(&dir, None));
        fs::write(dir.join("topgrade.d/work.toml"), "").unwrap();
        assert!(has_other_files(&dir, None));
        fs::remove_dir_all(&dir).unwrap();
    }
}
