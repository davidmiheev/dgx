//! The start options' values, checked alike whether they come from a flag
//! or from the config file ([`crate::config`]; steps 5.1 to 5.3). Each check
//! returns the value, or why not, for the flag's or the key's error.

use std::path::Path;

use crate::editor::{self, Target};
use crate::keymap::Key;
use crate::script::{self, Step};
use crate::state::{Mode, NODE_RANGE, Spacing};

/// Longest side of a window or a frame, in pixels.
pub const MAX_SIDE: usize = 16_384;

/// Farthest a segment's end may be from 0.
pub const MAX_END: f64 = 1e6;

/// `<width>x<height>`, each 1 to [`MAX_SIDE`].
pub fn size(text: &str) -> Result<(usize, usize), String> {
    let bad = || format!("expected <width>x<height>, each 1 to {MAX_SIDE}");
    let (w, h) = text.split_once('x').ok_or_else(bad)?;
    let side = |s: &str| match s.parse::<usize>() {
        Ok(n) if (1..=MAX_SIDE).contains(&n) => Ok(n),
        _ => Err(bad()),
    };
    Ok((side(w)?, side(h)?))
}

/// A node count, within [`NODE_RANGE`].
pub fn nodes(n: i64) -> Result<usize, String> {
    let (lo, hi) = NODE_RANGE;
    match usize::try_from(n) {
        Ok(n) if (lo..=hi).contains(&n) => Ok(n),
        _ => Err(format!("expected {lo} to {hi}")),
    }
}

/// [`nodes`], from text.
pub fn parse_nodes(text: &str) -> Result<usize, String> {
    nodes(text.trim().parse().unwrap_or(-1))
}

/// `uniform` or `chebyshev`.
pub fn spacing(text: &str) -> Result<Spacing, String> {
    match text {
        "uniform" => Ok(Spacing::Uniform),
        "chebyshev" => Ok(Spacing::Chebyshev),
        _ => Err("expected uniform or chebyshev".into()),
    }
}

/// A variant of `mode`: 0 (the title screen) to its last.
pub fn variant(n: i64, mode: Mode) -> Result<u8, String> {
    let max = mode.max_variant();
    match u8::try_from(n) {
        Ok(n) if n <= max => Ok(n),
        _ => {
            let mode = match mode {
                Mode::TwoD => "2D",
                Mode::ThreeD => "3D",
            };
            Err(format!("expected 0 to {max} in {mode}"))
        }
    }
}

/// Numbers separated by commas: `-2, 0.5,3`.
pub fn numbers(text: &str) -> Result<Vec<f64>, String> {
    text.split(',')
        .map(|x| {
            let x = x.trim();
            x.parse::<f64>()
                .map_err(|_| format!("'{x}' is not a number; expected numbers separated by commas"))
        })
        .collect()
}

/// The segment `[a, b]`: `a < b`, both within [`MAX_END`] of 0.
pub fn segment(ends: &[f64]) -> Result<(f64, f64), String> {
    let [a, b] = *ends else {
        return Err(format!("expected two ends, a and b, not {}", ends.len()));
    };
    let near = |x: f64| x.is_finite() && x.abs() <= MAX_END;
    if !(near(a) && near(b)) {
        return Err(format!("expected ends within {MAX_END:e} of 0"));
    }
    if a >= b {
        return Err(format!("expected a < b, not {a} and {b}"));
    }
    Ok((a, b))
}

/// The nodes given by hand between the ends of `(a, b)`, increasing: each
/// strictly between them, none twice, at most [`NODE_RANGE`]'s top less
/// two (the ends are nodes too).
pub fn given((a, b): (f64, f64), nodes: &[f64]) -> Result<Vec<f64>, String> {
    let most = NODE_RANGE.1 - 2;
    if nodes.is_empty() {
        return Err("expected at least one node between the ends".into());
    }
    if nodes.len() > most {
        return Err(format!(
            "expected at most {most} nodes between the ends ({} in all), not {}",
            NODE_RANGE.1,
            nodes.len()
        ));
    }
    if let Some(x) = nodes.iter().find(|&&x| !(a < x && x < b)) {
        return Err(format!(
            "{x} is not strictly between the segment's ends, {a} and {b}"
        ));
    }
    let mut sorted = nodes.to_vec();
    sorted.sort_by(f64::total_cmp);
    if let Some(w) = sorted.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("{} is given twice", w[0]));
    }
    Ok(sorted)
}

/// What `--set <name>=<text>` and a config file's `[set]` take: a target of
/// the editor and text it takes.
pub fn set(name: &str, text: &str) -> Result<(Target, String), String> {
    let names = || {
        let names: Vec<&str> = Target::ALL.iter().map(|t| t.name()).collect();
        names.join(", ")
    };
    let target = Target::from_name(name.trim())
        .ok_or_else(|| format!("no '{}' to set; expected one of {}", name.trim(), names()))?;
    if text.trim().is_empty() {
        return Err(format!("{} is empty", target.label()));
    }
    editor::check(target, text).map_err(|err| format!("{}: {err}", target.label()))?;
    Ok((target, text.to_owned()))
}

/// [`set`], from `<name>=<text>`.
pub fn parse_set(text: &str) -> Result<(Target, String), String> {
    let Some((name, text)) = text.split_once('=') else {
        let names: Vec<&str> = Target::ALL.iter().map(|t| t.name()).collect();
        return Err(format!(
            "expected <name>=<text>, a name being one of {}",
            names.join(", ")
        ));
    };
    set(name, text)
}

/// Key presses, by X keysym name, separated by white space.
pub fn keys(text: &str) -> Result<Vec<Step>, String> {
    let step = |name: &str| {
        let key = Key::from_keysym(name).ok_or_else(|| {
            format!(
                "unknown key '{name}'; use X keysym names such as Right, Return, BackSpace, \
                 Control_L, plus or x"
            )
        })?;
        Ok(Step::Key { key, count: 1 })
    };
    text.split_whitespace().map(step).collect()
}

/// The steps of the scene script at `path`.
pub fn script(path: &Path) -> Result<Vec<Step>, String> {
    let text = std::fs::read_to_string(path).map_err(|err| format!("cannot read it: {err}"))?;
    script::parse(&text).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dgx_expr::Slot;

    #[test]
    fn sizes_and_counts() {
        assert_eq!(size("640x480"), Ok((640, 480)));
        for bad in ["64", "0x10", "10x", "x10", "-1x5", "99999x10"] {
            assert!(size(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_nodes(" 20"), Ok(20));
        for bad in ["1", "101", "-3", "six"] {
            assert_eq!(parse_nodes(bad), Err("expected 2 to 100".into()), "{bad}");
        }
        assert_eq!(variant(5, Mode::TwoD), Ok(5));
        assert_eq!(variant(6, Mode::TwoD), Err("expected 0 to 5 in 2D".into()));
        assert_eq!(
            variant(-1, Mode::ThreeD),
            Err("expected 0 to 7 in 3D".into())
        );
        assert_eq!(spacing("chebyshev"), Ok(Spacing::Chebyshev));
        assert!(spacing("given").is_err());
    }

    #[test]
    fn segments_and_nodes_given_by_hand() {
        assert_eq!(numbers("-2, 0.5,3"), Ok(vec![-2.0, 0.5, 3.0]));
        assert!(
            numbers("1,,2")
                .unwrap_err()
                .starts_with("'' is not a number")
        );
        assert_eq!(segment(&[-1.0, 2.5]), Ok((-1.0, 2.5)));
        assert_eq!(
            segment(&[2.0, 2.0]),
            Err("expected a < b, not 2 and 2".into())
        );
        assert!(segment(&[0.0]).unwrap_err().contains("not 1"));
        assert!(segment(&[0.0, 1e7]).unwrap_err().contains("within 1e6"));
        assert!(segment(&[f64::NAN, 1.0]).is_err());

        let ends = (-5.0, 5.0);
        assert_eq!(given(ends, &[3.0, -1.0, 0.5]), Ok(vec![-1.0, 0.5, 3.0]));
        assert_eq!(
            given(ends, &[5.0]),
            Err("5 is not strictly between the segment's ends, -5 and 5".into())
        );
        assert_eq!(
            given(ends, &[1.0, 0.0, 1.0]),
            Err("1 is given twice".into())
        );
        assert!(given(ends, &[]).is_err());
        let many: Vec<f64> = (1..=99).map(|i| -5.0 + f64::from(i) * 0.1).collect();
        assert!(given(ends, &many).unwrap_err().contains("at most 98"));
        assert_eq!(given(ends, &many[..98]).map(|x| x.len()), Ok(98));
    }

    #[test]
    fn set_takes_names_and_text() {
        assert_eq!(
            parse_set("u=x*y"),
            Ok((Target::Expr(Slot::U), "x*y".into()))
        );
        assert_eq!(set(" iters ", "7"), Ok((Target::Iters, "7".into())));
        assert!(
            parse_set("u")
                .unwrap_err()
                .starts_with("expected <name>=<text>")
        );
        assert!(set("z", "1").unwrap_err().starts_with("no 'z' to set"));
        assert_eq!(set("u", " "), Err("u(x, y) is empty".into()));
    }
}
