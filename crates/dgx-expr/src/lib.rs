//! Runtime expressions for DGraphX.
//!
//! Replaces tinyexpr and the wrappers in `DGraphX.c`, which evaluate through
//! shared globals (`cur_x`, `cur_y`, `cur_t`, `cur_s`) and so cannot run on
//! several threads. Here a compiled [`Expr`] is immutable and `Send + Sync`,
//! so tessellation can run in parallel.
//!
//! The grammar is tinyexpr's (see [`Expr`] and decision 0001 in
//! `docs/decisions/`), so expressions typed into the C version keep their
//! meaning. [`Exprs`] holds the ten named [`Slot`]s and, like the C version,
//! keeps a slot's previous expression when a new one does not compile.

use std::fmt;

mod parse;

pub use parse::{Expr, MAX_NESTING, MAX_SOURCE_LEN};

/// A named expression the user can edit (press `i` in the C version).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// `f(x)`: 2D graph and the interpolated function.
    F,
    /// `u(x, y)`: the 3D surface of variant 1.
    U,
    /// `v(x, y)`: editable, not drawn by the C version.
    V,
    /// `w(x, y)`: editable, not drawn by the C version.
    W,
    /// `cx(t)`: curve x (3D variant 2, 2D parametric curve).
    Cx,
    /// `cy(t)`: curve y (3D variant 2, 2D parametric curve).
    Cy,
    /// `cz(t)`: curve z (3D variant 2).
    Cz,
    /// `px(t, s)`: parametric surface x (3D variant 3).
    Px,
    /// `py(t, s)`: parametric surface y (3D variant 3).
    Py,
    /// `pz(t, s)`: parametric surface z (3D variant 3).
    Pz,
}

impl Slot {
    /// Every slot, in the order of `compile_functions` in C.
    pub const ALL: [Slot; 10] = [
        Slot::F,
        Slot::U,
        Slot::V,
        Slot::W,
        Slot::Cx,
        Slot::Cy,
        Slot::Cz,
        Slot::Px,
        Slot::Py,
        Slot::Pz,
    ];

    /// The name the user types to select the slot.
    pub fn name(self) -> &'static str {
        match self {
            Slot::F => "f",
            Slot::U => "u",
            Slot::V => "v",
            Slot::W => "w",
            Slot::Cx => "cx",
            Slot::Cy => "cy",
            Slot::Cz => "cz",
            Slot::Px => "px",
            Slot::Py => "py",
            Slot::Pz => "pz",
        }
    }

    /// Look a slot up by the name the user typed.
    pub fn from_name(name: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|slot| slot.name() == name)
    }

    /// The variables the expression may use, in argument order.
    pub fn vars(self) -> &'static [&'static str] {
        match self {
            Slot::F => &["x"],
            Slot::U | Slot::V | Slot::W => &["x", "y"],
            Slot::Cx | Slot::Cy | Slot::Cz => &["t"],
            Slot::Px | Slot::Py | Slot::Pz => &["t", "s"],
        }
    }

    /// The start-up expression, as in `DGraphX.c`.
    pub fn default_source(self) -> &'static str {
        match self {
            Slot::F => "10./x/x-9./x",
            Slot::U => "3*cos(3*sqrt(x*x+y*y))*exp(-sqrt(x*x+y*y)/3.)",
            Slot::V => "3*exp(-x*x/2.-2*y*y)",
            Slot::W => "sin(x*y)",
            Slot::Cx => "20*cos(t)^2",
            Slot::Cy => "(10./2.)*sin(t)",
            Slot::Cz => "10*sin(2*t)",
            Slot::Px => "3*(3+cos(t/2.)*sin(s) - sin(t/2.)*sin(2*s))*cos(t)",
            Slot::Py => "3*(3+cos(t/2.)*sin(s) - sin(t/2.)*sin(2*s))*sin(t)",
            Slot::Pz => "3*sin(t/2.)*sin(s)+3*cos(t/2.)*sin(2*s)",
        }
    }

    /// Compile `source` with this slot's variables.
    pub fn compile(self, source: &str) -> Result<Expr, ParseError> {
        Expr::compile(source, self.vars())
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The current source text of every slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sources([String; 10]);

impl Default for Sources {
    fn default() -> Self {
        Sources(Slot::ALL.map(|slot| slot.default_source().to_owned()))
    }
}

impl Sources {
    /// The source text of `slot`.
    pub fn get(&self, slot: Slot) -> &str {
        &self.0[slot.index()]
    }

    /// Replace the source text of `slot`, returning the previous text.
    ///
    /// Callers compile first and only store sources that compiled: on an
    /// error the C version keeps the previous expression, and so must the port.
    pub fn set(&mut self, slot: Slot, source: String) -> String {
        std::mem::replace(&mut self.0[slot.index()], source)
    }
}

/// The source and compiled form of every slot.
///
/// [`Exprs::set`] only replaces a slot whose new source compiles, so every
/// slot always holds a working expression.
#[derive(Clone)]
pub struct Exprs {
    sources: Sources,
    compiled: [Expr; 10],
}

impl Default for Exprs {
    fn default() -> Self {
        let compiled = Slot::ALL.map(|slot| {
            slot.compile(slot.default_source())
                .expect("default expressions compile")
        });
        Self {
            sources: Sources::default(),
            compiled,
        }
    }
}

impl Exprs {
    /// The compiled expression of `slot`.
    pub fn get(&self, slot: Slot) -> &Expr {
        &self.compiled[slot.index()]
    }

    /// The source text of `slot`.
    pub fn source(&self, slot: Slot) -> &str {
        self.sources.get(slot)
    }

    /// All source texts.
    pub fn sources(&self) -> &Sources {
        &self.sources
    }

    /// Compile `source` into `slot`. On error the slot keeps its previous
    /// expression and the error says where the new one went wrong.
    pub fn set(&mut self, slot: Slot, source: String) -> Result<(), ParseError> {
        let expr = slot.compile(&source)?;
        self.compiled[slot.index()] = expr;
        self.sources.set(slot, source);
        Ok(())
    }
}

impl fmt::Debug for Exprs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exprs")
            .field("sources", &self.sources)
            .finish_non_exhaustive()
    }
}

/// Equal when the sources are equal: the compiled forms follow from them.
impl PartialEq for Exprs {
    fn eq(&self, other: &Self) -> bool {
        self.sources == other.sources
    }
}

/// An expression failed to compile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Byte offset in the source where the error was detected.
    pub position: usize,
    /// What went wrong.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at position {}", self.message, self.position)
    }
}

impl std::error::Error for ParseError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for slot in Slot::ALL {
            assert_eq!(Slot::from_name(slot.name()), Some(slot));
        }
        assert_eq!(Slot::from_name("iters"), None);
        assert_eq!(Slot::from_name(""), None);
    }

    #[test]
    fn all_is_in_index_order() {
        for (i, slot) in Slot::ALL.into_iter().enumerate() {
            assert_eq!(slot.index(), i);
        }
    }

    #[test]
    fn defaults_compile_with_their_slot_variables() {
        let exprs = Exprs::default();
        for slot in Slot::ALL {
            assert_eq!(exprs.get(slot).arity(), slot.vars().len());
            assert_eq!(exprs.source(slot), slot.default_source());
        }
        assert_eq!(exprs.get(Slot::W).eval(&[0.5, 2.0]), 1f64.sin());
    }

    #[test]
    fn a_failed_set_keeps_the_previous_expression() {
        let mut exprs = Exprs::default();
        exprs.set(Slot::F, "x^2".to_owned()).unwrap();
        assert_eq!(exprs.get(Slot::F).eval(&[3.0]), 9.0);

        // `y` is not a variable of f(x).
        let err = exprs.set(Slot::F, "x*y".to_owned()).unwrap_err();
        assert_eq!(err.position, 2);
        assert_eq!(exprs.source(Slot::F), "x^2");
        assert_eq!(exprs.get(Slot::F).eval(&[3.0]), 9.0);
    }

    #[test]
    fn set_returns_previous_source() {
        let mut sources = Sources::default();
        assert_eq!(sources.get(Slot::W), "sin(x*y)");
        let old = sources.set(Slot::W, "cos(x)".to_owned());
        assert_eq!(old, "sin(x*y)");
        assert_eq!(sources.get(Slot::W), "cos(x)");
        assert_eq!(sources.get(Slot::V), Slot::V.default_source());
    }
}
