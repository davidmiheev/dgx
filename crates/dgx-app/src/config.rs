//! The config file (step 5.2, decision 0005 in `docs/decisions/`): start
//! options in TOML, which `dgraphx` reads from the user's config directory
//! ([`default_path`]) unless `--config` names another file or `--no-config`
//! none. Its keys are the start flags' names, and flags given override them:
//!
//! ```toml
//! size = "1024x768"
//! 2d = true
//! variant = 1
//! nodes = 12                # or nodes-at = [-2, 0, 1.5], the inner nodes
//! spacing = "chebyshev"
//! segment = [-4, 6]
//! keys = "x Return"         # pressed first, then script's steps
//! script = "start.txt"      # paths are from the file's directory
//! data = "cube.txt"
//!
//! [set]                     # what `i` edits
//! f = "sin(x)/x"
//! iters = 200
//! ```
//!
//! Values are checked as their flags are ([`crate::options`]), and an error
//! names the line and column. What depends on other keys or on the flags
//! (the variant's mode, the nodes inside the segment) is checked once they
//! are merged.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml::Spanned;

use crate::editor::Target;
use crate::options;
use crate::script::Step;
use crate::state::Spacing;

/// The start options a config file gives; `None` and empty where it gives
/// none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// `size`.
    pub size: Option<(usize, usize)>,
    /// `2d`.
    pub two_d: Option<bool>,
    /// `variant`, 0 to 7; checked against the mode once merged.
    pub variant: Option<i64>,
    /// `nodes`.
    pub nodes: Option<usize>,
    /// `spacing`.
    pub spacing: Option<Spacing>,
    /// `nodes-at`, as given; checked against the segment once merged.
    pub nodes_at: Option<Vec<f64>>,
    /// `segment`.
    pub segment: Option<(f64, f64)>,
    /// `[set]`, by name.
    pub sets: Vec<(Target, String)>,
    /// `keys`, then `script`'s steps.
    pub steps: Vec<Step>,
    /// `data`, from the file's directory.
    pub data: Option<PathBuf>,
}

/// Where `dgraphx` looks for its config file: `dgraphx/config.toml` in
/// `%APPDATA%` on Windows; elsewhere in `$XDG_CONFIG_HOME` if set, else in
/// `~/Library/Application Support` on macOS and `~/.config` on other
/// systems. Relative directories are ignored, as the XDG spec asks. `None`
/// without a home.
pub fn default_path() -> Option<PathBuf> {
    default_path_from(cfg!(windows), cfg!(target_os = "macos"), |name| {
        std::env::var_os(name)
    })
}

fn default_path_from(
    windows: bool,
    macos: bool,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let absolute = |name| var(name).map(PathBuf::from).filter(|dir| dir.is_absolute());
    let dir = if windows {
        absolute("APPDATA")?
    } else if let Some(dir) = absolute("XDG_CONFIG_HOME") {
        dir
    } else {
        let home = absolute("HOME")?;
        if macos {
            home.join("Library").join("Application Support")
        } else {
            home.join(".config")
        }
    };
    Some(dir.join("dgraphx").join("config.toml"))
}

/// Read the config file at `path`. The error says why, without the path.
pub fn load(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path).map_err(|err| format!("cannot read it: {err}"))?;
    parse(&text, path.parent().unwrap_or(Path::new("")))
}

/// The keys of a config file, as TOML gives them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    size: Option<Spanned<String>>,
    #[serde(rename = "2d")]
    two_d: Option<bool>,
    variant: Option<Spanned<i64>>,
    nodes: Option<Spanned<i64>>,
    spacing: Option<Spanned<String>>,
    #[serde(rename = "nodes-at")]
    nodes_at: Option<Spanned<Vec<f64>>>,
    segment: Option<Spanned<Vec<f64>>>,
    #[serde(default)]
    set: BTreeMap<String, Spanned<Text>>,
    keys: Option<Spanned<String>>,
    script: Option<Spanned<String>>,
    data: Option<String>,
}

/// A `[set]` value: text, or a number for `iters` and constant expressions.
#[derive(Deserialize)]
#[serde(untagged)]
enum Text {
    String(String),
    Integer(i64),
    Float(f64),
}

impl Text {
    fn into_string(self) -> String {
        match self {
            Text::String(text) => text,
            Text::Integer(n) => n.to_string(),
            Text::Float(x) => x.to_string(),
        }
    }
}

/// The start options in `text`, a config file in `dir` (where its relative
/// paths start).
pub fn parse(text: &str, dir: &Path) -> Result<Config, String> {
    // `line L, column C: ...`, both from 1.
    let at = |span: Range<usize>, message: String| {
        let before = &text[..span.start.min(text.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        format!("line {line}, column {column}: {message}")
    };
    let raw: Raw = toml::from_str(text).map_err(|err| match err.span() {
        Some(span) => at(span, err.message().trim().to_owned()),
        None => err.message().trim().to_owned(),
    })?;
    // Check a spanned value; the error names the key at its value.
    fn check<T, U>(
        value: Option<Spanned<T>>,
        key: &str,
        at: &impl Fn(Range<usize>, String) -> String,
        f: impl FnOnce(T) -> Result<U, String>,
    ) -> Result<Option<U>, String> {
        value
            .map(|value| {
                let span = value.span();
                f(value.into_inner()).map_err(|err| at(span, format!("{key}: {err}")))
            })
            .transpose()
    }
    if let (Some(given), true) = (&raw.nodes_at, raw.nodes.is_some() || raw.spacing.is_some()) {
        return Err(at(
            given.span(),
            "nodes-at: gives the nodes, so nodes and spacing cannot be given with it".into(),
        ));
    }
    let mut steps = check(raw.keys, "keys", &at, |keys| options::keys(&keys))?.unwrap_or_default();
    let script = check(raw.script, "script", &at, |path| {
        options::script(&dir.join(path))
    })?;
    steps.extend(script.into_iter().flatten());
    let mut sets = Vec::new();
    for (name, text) in raw.set {
        let span = text.span();
        let set = options::set(&name, &text.into_inner().into_string())
            .map_err(|err| at(span, format!("set.{name}: {err}")))?;
        sets.push(set);
    }
    Ok(Config {
        size: check(raw.size, "size", &at, |size| options::size(&size))?,
        two_d: raw.two_d,
        variant: check(raw.variant, "variant", &at, |n| match n {
            0..=7 => Ok(n),
            _ => Err("expected 0 to 7 in 3D, 0 to 5 in 2D".into()),
        })?,
        nodes: check(raw.nodes, "nodes", &at, options::nodes)?,
        spacing: check(raw.spacing, "spacing", &at, |s| options::spacing(&s))?,
        nodes_at: check(raw.nodes_at, "nodes-at", &at, |nodes| {
            // Checked against the segment once merged; here, what needs none.
            options::given((f64::MIN, f64::MAX), &nodes).map(|_| nodes)
        })?,
        segment: check(raw.segment, "segment", &at, |ends| options::segment(&ends))?,
        sets,
        steps,
        data: raw.data.map(|path| dir.join(path)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::Key;
    use dgx_expr::Slot;

    fn parse(text: &str) -> Result<Config, String> {
        super::parse(text, Path::new("/home/me/.config/dgraphx"))
    }

    #[test]
    fn every_key() {
        let text = r#"
            size = "640x480"
            2d = true
            variant = 2
            nodes = 12
            spacing = "chebyshev"
            segment = [-4, 6.5]
            keys = "x Return"
            data = "cube.txt"

            [set]
            f = "sin(x)/x"
            iters = 200
            u = 2.5
        "#;
        let config = parse(text).unwrap();
        let key = |key| Step::Key { key, count: 1 };
        let expected = Config {
            size: Some((640, 480)),
            two_d: Some(true),
            variant: Some(2),
            nodes: Some(12),
            spacing: Some(Spacing::Chebyshev),
            nodes_at: None,
            segment: Some((-4.0, 6.5)),
            sets: vec![
                (Target::Expr(Slot::F), "sin(x)/x".into()),
                (Target::Iters, "200".into()),
                (Target::Expr(Slot::U), "2.5".into()),
            ],
            steps: vec![key(Key::Char('x')), key(Key::Enter)],
            data: Some(PathBuf::from("/home/me/.config/dgraphx/cube.txt")),
        };
        assert_eq!(config, expected);
        assert_eq!(parse(""), Ok(Config::default()));
        let given = parse("2d = true\nnodes-at = [1, -2.5]").unwrap();
        assert_eq!(given.nodes_at, Some(vec![1.0, -2.5]));
    }

    #[test]
    fn errors_name_the_line_and_column() {
        for (text, error) in [
            ("nodez = 3", "line 1, column 1: unknown field `nodez`"),
            ("nodes = 101", "line 1, column 9: nodes: expected 2 to 100"),
            (
                "\n  size = \"64\"",
                "line 2, column 10: size: expected <width>x<height>",
            ),
            (
                "variant = 9",
                "line 1, column 11: variant: expected 0 to 7 in 3D",
            ),
            (
                "spacing = 'even'",
                "line 1, column 11: spacing: expected uniform or chebyshev",
            ),
            (
                "segment = [1]",
                "line 1, column 11: segment: expected two ends",
            ),
            (
                "nodes-at = [0, 0]",
                "line 1, column 12: nodes-at: 0 is given twice",
            ),
            (
                "nodes = 4\nnodes-at = [0]",
                "line 2, column 12: nodes-at: gives the nodes",
            ),
            (
                "keys = 'x Rigth'",
                "line 1, column 8: keys: unknown key 'Rigth'",
            ),
            (
                "script = 'none.txt'",
                "line 1, column 10: script: cannot read it: ",
            ),
            (
                "[set]\nu = 'x*z'",
                "line 2, column 5: set.u: u(x, y): unknown name 'z'",
            ),
            ("[set]\nq = '1'", "line 2, column 5: set.q: no 'q' to set"),
            (
                "2d = 'yes'",
                "line 1, column 6: invalid type: string \"yes\", expected a boolean",
            ),
            ("size = ", "line 1, column 8: "),
        ] {
            let err = parse(text).unwrap_err();
            assert!(err.starts_with(error), "{text:?}: {err}");
        }
    }

    #[test]
    fn scripts_and_data_are_found_from_the_file() {
        let dir = std::env::temp_dir().join(format!("dgraphx-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("start.txt"), "key 1\nscroll up 2\n").unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "keys = 't'\nscript = 'start.txt'\n").unwrap();
        let config = load(&path).unwrap();
        let mut expected = options::keys("t").unwrap();
        expected.extend(crate::script::parse("key 1\nscroll up 2").unwrap());
        assert_eq!(config.steps, expected);
        let missing = load(&dir.join("none.toml")).unwrap_err();
        assert!(missing.starts_with("cannot read it: "), "{missing}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_default_path_follows_each_system() {
        let env = |vars: &'static [(&str, &str)]| {
            move |name: &str| {
                vars.iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        let home = env(&[("HOME", "/home/me")]);
        let path = |p: &str| Some(PathBuf::from(p));
        assert_eq!(
            default_path_from(false, false, home),
            path("/home/me/.config/dgraphx/config.toml")
        );
        assert_eq!(
            default_path_from(false, true, home),
            path("/home/me/Library/Application Support/dgraphx/config.toml")
        );
        let xdg = env(&[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "/xdg")]);
        assert_eq!(
            default_path_from(false, true, xdg),
            path("/xdg/dgraphx/config.toml")
        );
        let relative = env(&[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "xdg")]);
        assert_eq!(
            default_path_from(false, false, relative),
            path("/home/me/.config/dgraphx/config.toml")
        );
        assert_eq!(default_path_from(false, false, env(&[])), None);
        if cfg!(windows) {
            let appdata = env(&[("APPDATA", r"C:\Users\me\AppData\Roaming")]);
            assert_eq!(
                default_path_from(true, false, appdata),
                path(r"C:\Users\me\AppData\Roaming\dgraphx\config.toml")
            );
        }
    }
}
