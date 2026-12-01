//! Reader for the golden data produced by the C version's headless dump.
//!
//! The formats are specified in `tests/golden/README.md`. This crate is test
//! support: other crates use it as a dev-dependency.

use std::fmt;
use std::path::PathBuf;

pub mod fb;
pub mod image;

/// One named value: a row-major matrix of numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    /// Number of rows.
    pub rows: usize,
    /// Number of columns.
    pub cols: usize,
    /// `rows * cols` numbers, row-major.
    pub data: Vec<f64>,
}

impl Value {
    /// The number at `(row, col)`.
    ///
    /// # Panics
    ///
    /// If the position is out of range.
    pub fn at(&self, row: usize, col: usize) -> f64 {
        assert!(
            row < self.rows && col < self.cols,
            "({row}, {col}) out of range"
        );
        self.data[row * self.cols + col]
    }

    /// Row `row`.
    pub fn row(&self, row: usize) -> &[f64] {
        &self.data[row * self.cols..(row + 1) * self.cols]
    }

    /// The single number of a 1x1 value.
    ///
    /// # Panics
    ///
    /// If the value is not 1x1.
    pub fn scalar(&self) -> f64 {
        assert_eq!((self.rows, self.cols), (1, 1), "not a scalar");
        self.data[0]
    }
}

/// A parsed numeric golden file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Golden {
    values: Vec<(String, Value)>,
}

impl Golden {
    /// The value called `name`, if present.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// The value called `name`.
    ///
    /// # Panics
    ///
    /// If there is no such value.
    pub fn value(&self, name: &str) -> &Value {
        self.get(name)
            .unwrap_or_else(|| panic!("golden value '{name}' not found"))
    }

    /// Names of all values, in file order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(|(n, _)| n.as_str())
    }
}

/// A malformed golden file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based line number.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parse a numeric golden file.
pub fn parse(text: &str) -> Result<Golden, ParseError> {
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l))
        .filter(|(_, l)| !l.starts_with('#') && !l.trim().is_empty());
    let mut golden = Golden::default();
    while let Some((line, header)) = lines.next() {
        let err = |message: String| ParseError { line, message };
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [name, rows, cols] = fields[..] else {
            return Err(err(format!(
                "expected '<name> <rows> <cols>', got '{header}'"
            )));
        };
        let dim = |s: &str| {
            s.parse::<usize>()
                .map_err(|_| err(format!("bad dimension '{s}'")))
        };
        let (rows, cols) = (dim(rows)?, dim(cols)?);
        if golden.get(name).is_some() {
            return Err(err(format!("duplicate value '{name}'")));
        }
        let mut data = Vec::with_capacity(rows * cols);
        for _ in 0..rows {
            let (line, row) = lines
                .next()
                .ok_or_else(|| err(format!("'{name}' ends early")))?;
            let before = data.len();
            for field in row.split_whitespace() {
                let x = field.parse::<f64>().map_err(|_| ParseError {
                    line,
                    message: format!("bad number '{field}'"),
                })?;
                data.push(x);
            }
            if data.len() - before != cols {
                return Err(ParseError {
                    line,
                    message: format!("'{name}' needs {cols} numbers per row"),
                });
            }
        }
        golden
            .values
            .push((name.to_owned(), Value { rows, cols, data }));
    }
    Ok(golden)
}

/// The `tests/golden` directory of this workspace.
pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

/// Load `numeric/<name>.txt`: a scene name, or `expressions`.
///
/// # Panics
///
/// If the file is missing or malformed: this is a test helper.
pub fn load(name: &str) -> Golden {
    let path = dir().join("numeric").join(format!("{name}.txt"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The scenes a script writes (`shot`, `coarse` and `raster` commands), in order.
pub fn scene_names(script: &str) -> Vec<String> {
    script
        .lines()
        .filter_map(|line| {
            let line = line.split('#').next().unwrap_or("");
            let mut words = line.split_whitespace();
            match (words.next(), words.next()) {
                (Some("shot" | "coarse" | "raster"), Some(name)) => Some(name.to_owned()),
                _ => None,
            }
        })
        .collect()
}

/// Whether `actual` is within `rel_tol` of `expected`, relative to the larger
/// magnitude (at least 1, so values near zero compare absolutely). NaN equals
/// NaN and infinities equal themselves.
pub fn close(actual: f64, expected: f64, rel_tol: f64) -> bool {
    if actual.is_nan() || expected.is_nan() {
        return actual.is_nan() && expected.is_nan();
    }
    if actual.is_infinite() || expected.is_infinite() {
        return actual == expected;
    }
    (actual - expected).abs() <= rel_tol * actual.abs().max(expected.abs()).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values_comments_and_specials() {
        let g = parse(
            "# DGraphX golden v1\n# scene x\n\
             a 1 1\n3\n\
             m 2 3\n1 -2.5 nan\ninf -inf -0\r\n\
             empty 0 4\n",
        )
        .unwrap();
        assert_eq!(g.value("a").scalar(), 3.0);
        let m = g.value("m");
        assert_eq!((m.rows, m.cols), (2, 3));
        assert_eq!(m.at(0, 1), -2.5);
        assert!(m.at(0, 2).is_nan());
        assert_eq!(m.row(1)[..2], [f64::INFINITY, f64::NEG_INFINITY]);
        assert_eq!(g.value("empty").data, Vec::<f64>::new());
        assert_eq!(g.names().collect::<Vec<_>>(), ["a", "m", "empty"]);
    }

    #[test]
    fn rejects_malformed_input() {
        let cases = [
            ("a 1\n3\n", 1),
            ("a x 1\n3\n", 1),
            ("a 2 1\n3\n", 1),
            ("a 1 2\n3\n", 2),
            ("a 1 1\nthree\n", 2),
            ("a 1 1\n1\na 1 1\n2\n", 3),
        ];
        for (text, line) in cases {
            let err = parse(text).unwrap_err();
            assert_eq!(err.line, line, "{text:?}: {err}");
        }
    }

    #[test]
    fn scene_names_skip_comments() {
        let script = "# shot no\nshot a\nkey 1 # shot no\n  coarse b\nshotx c\nraster d\n";
        assert_eq!(scene_names(script), ["a", "b", "d"]);
    }

    #[test]
    fn closeness() {
        assert!(close(1.0, 1.0 + 1e-12, 1e-9));
        assert!(!close(1.0, 1.0 + 1e-6, 1e-9));
        assert!(close(1e6, 1e6 * (1.0 + 1e-10), 1e-9));
        assert!(close(0.0, 1e-12, 1e-9));
        assert!(close(f64::NAN, f64::NAN, 1e-9));
        assert!(!close(f64::NAN, 0.0, 1e-9));
        assert!(close(f64::INFINITY, f64::INFINITY, 1e-9));
        assert!(!close(f64::INFINITY, f64::NEG_INFINITY, 1e-9));
    }
}
