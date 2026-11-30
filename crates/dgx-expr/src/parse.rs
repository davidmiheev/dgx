//! Parser and compiler: tinyexpr's grammar, compiled to a tree of closures
//! (decision 0001 in `docs/decisions/`).
//!
//! ```text
//! list   = expr {"," expr}
//! expr   = term {("+" | "-") term}
//! term   = factor {("*" | "/" | "%") factor}
//! factor = power {"^" power}
//! power  = {("-" | "+")} base
//! base   = number | variable | fn0 ["(" ")"] | fn1 power
//!        | fn2 "(" expr "," expr ")" | "(" list ")"
//! ```
//!
//! As in tinyexpr with its default options: `^` is left-associative, a unary
//! sign binds tighter than `^` (`-2^2` is 4), a one-argument function takes
//! the next factor without parentheses (`sin x^2` is `(sin x)^2`), `log` is
//! the base-10 logarithm, `,` evaluates both sides and yields the right one,
//! and constant subexpressions are folded at compile time.

use std::fmt;
use std::sync::Arc;

use crate::ParseError;

/// Longest accepted source, in bytes. The C version read 255.
pub const MAX_SOURCE_LEN: usize = 1024;

/// Deepest accepted nesting of parentheses and function calls.
pub const MAX_NESTING: usize = 64;

type Closure = Arc<dyn Fn(&[f64]) -> f64 + Send + Sync>;

/// A compiled expression: immutable and thread-safe.
#[derive(Clone)]
pub struct Expr {
    eval: Closure,
    arity: usize,
}

impl fmt::Debug for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Expr")
            .field("arity", &self.arity)
            .finish_non_exhaustive()
    }
}

impl Expr {
    /// Compile `source` with the variables `vars`, in argument order.
    pub fn compile(source: &str, vars: &[&str]) -> Result<Expr, ParseError> {
        if source.len() > MAX_SOURCE_LEN {
            return Err(ParseError {
                position: MAX_SOURCE_LEN,
                message: format!("expression longer than {MAX_SOURCE_LEN} bytes"),
            });
        }
        let mut parser = Parser::new(source, vars)?;
        let root = parser.list()?;
        if parser.tok != Tok::End {
            return Err(parser.error("unexpected input"));
        }
        Ok(Expr {
            eval: compile(&root),
            arity: vars.len(),
        })
    }

    /// Evaluate with `args` in the order of the variables given to
    /// [`Expr::compile`]. Undefined points give NaN or an infinity, as in C.
    ///
    /// # Panics
    ///
    /// If `args` is shorter than the variable list.
    pub fn eval(&self, args: &[f64]) -> f64 {
        assert!(
            args.len() >= self.arity,
            "expected {} arguments, got {}",
            self.arity,
            args.len()
        );
        (self.eval)(args)
    }

    /// Number of variables.
    pub fn arity(&self) -> usize {
        self.arity
    }
}

// --------------------------------------------------------------- syntax tree

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Comma,
}

impl Op {
    fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => a / b,
            Op::Mod => a % b,
            Op::Pow => a.powf(b),
            Op::Comma => b,
        }
    }
}

#[derive(Debug)]
enum Node {
    Const(f64),
    Var(usize),
    Neg(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    F1(fn(f64) -> f64, Box<Node>),
    F2(fn(f64, f64) -> f64, Box<Node>, Box<Node>),
}

/// Constant folding, as tinyexpr's `optimize` does for its pure functions.
fn fold(node: Node) -> Node {
    let value = match &node {
        Node::Neg(a) => match **a {
            Node::Const(a) => Some(-a),
            _ => None,
        },
        Node::Bin(op, a, b) => match (&**a, &**b) {
            (Node::Const(a), Node::Const(b)) => Some(op.apply(*a, *b)),
            _ => None,
        },
        Node::F1(f, a) => match **a {
            Node::Const(a) => Some(f(a)),
            _ => None,
        },
        Node::F2(f, a, b) => match (&**a, &**b) {
            (Node::Const(a), Node::Const(b)) => Some(f(*a, *b)),
            _ => None,
        },
        Node::Const(_) | Node::Var(_) => None,
    };
    value.map_or(node, Node::Const)
}

fn bin(op: Op, a: Node, b: Node) -> Node {
    fold(Node::Bin(op, Box::new(a), Box::new(b)))
}

// ----------------------------------------------------------------- builtins

/// `fac` as tinyexpr computes it: in unsigned integers, `inf` on overflow.
/// NaN gives NaN (in C, converting NaN to an integer is undefined).
fn fac(a: f64) -> f64 {
    if a.is_nan() || a < 0.0 {
        return f64::NAN;
    }
    if a > u32::MAX as f64 {
        return f64::INFINITY;
    }
    let mut result: u64 = 1;
    for i in 1..=u64::from(a as u32) {
        match result.checked_mul(i) {
            Some(r) => result = r,
            None => return f64::INFINITY,
        }
    }
    result as f64
}

/// `ncr` as tinyexpr computes it. NaN gives NaN: otherwise it would
/// truncate to 0 and `un - ur` below would underflow (found by fuzzing).
fn ncr(n: f64, r: f64) -> f64 {
    if n.is_nan() || r.is_nan() || n < 0.0 || r < 0.0 || n < r {
        return f64::NAN;
    }
    if n > u32::MAX as f64 || r > u32::MAX as f64 {
        return f64::INFINITY;
    }
    let un = u64::from(n as u32);
    let mut ur = u64::from(r as u32);
    if ur > un / 2 {
        ur = un - ur;
    }
    let mut result: u64 = 1;
    for i in 1..=ur {
        match result.checked_mul(un - ur + i) {
            Some(r) => result = r / i,
            None => return f64::INFINITY,
        }
    }
    result as f64
}

fn npr(n: f64, r: f64) -> f64 {
    ncr(n, r) * fac(r)
}

enum Builtin {
    Const(f64),
    F1(fn(f64) -> f64),
    F2(fn(f64, f64) -> f64),
}

/// tinyexpr's built-in functions and constants.
fn builtin(name: &str) -> Option<Builtin> {
    use Builtin::*;
    Some(match name {
        "abs" => F1(f64::abs),
        "acos" => F1(f64::acos),
        "asin" => F1(f64::asin),
        "atan" => F1(f64::atan),
        "atan2" => F2(f64::atan2),
        "ceil" => F1(f64::ceil),
        "cos" => F1(f64::cos),
        "cosh" => F1(f64::cosh),
        "e" => Const(std::f64::consts::E),
        "exp" => F1(f64::exp),
        "fac" => F1(fac),
        "floor" => F1(f64::floor),
        "ln" => F1(f64::ln),
        "log" | "log10" => F1(f64::log10),
        "ncr" => F2(ncr),
        "npr" => F2(npr),
        "pi" => Const(std::f64::consts::PI),
        "pow" => F2(f64::powf),
        "sin" => F1(f64::sin),
        "sinh" => F1(f64::sinh),
        "sqrt" => F1(f64::sqrt),
        "tan" => F1(f64::tan),
        "tanh" => F1(f64::tanh),
        _ => return None,
    })
}

// ------------------------------------------------------------------- parser

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(usize, usize),
    Op(Op),
    Open,
    Close,
    End,
}

struct Parser<'a> {
    src: &'a str,
    vars: &'a [&'a str],
    pos: usize,
    tok: Tok,
    tok_start: usize,
    nesting: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, vars: &'a [&'a str]) -> Result<Self, ParseError> {
        let mut parser = Self {
            src,
            vars,
            pos: 0,
            tok: Tok::End,
            tok_start: 0,
            nesting: 0,
        };
        parser.next()?;
        Ok(parser)
    }

    fn error(&self, message: &str) -> ParseError {
        ParseError {
            position: self.tok_start,
            message: message.to_owned(),
        }
    }

    /// Read the next token into `self.tok`.
    fn next(&mut self) -> Result<(), ParseError> {
        let b = self.src.as_bytes();
        while self.pos < b.len() && matches!(b[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
            self.pos += 1;
        }
        self.tok_start = self.pos;
        let Some(&c) = b.get(self.pos) else {
            self.tok = Tok::End;
            return Ok(());
        };
        let digits = |mut p: usize| {
            while p < b.len() && b[p].is_ascii_digit() {
                p += 1;
            }
            p
        };
        self.tok = if c.is_ascii_digit() || c == b'.' {
            // As strtod reads it: digits [. digits] [(e|E) [+-] digits].
            let start = self.pos;
            self.pos = digits(self.pos);
            if b.get(self.pos) == Some(&b'.') {
                self.pos = digits(self.pos + 1);
            }
            if matches!(b.get(self.pos), Some(b'e' | b'E')) {
                let mut p = self.pos + 1;
                if matches!(b.get(p), Some(b'+' | b'-')) {
                    p += 1;
                }
                if b.get(p).is_some_and(u8::is_ascii_digit) {
                    self.pos = digits(p);
                }
            }
            let value = self.src[start..self.pos]
                .parse()
                .map_err(|_| self.error("bad number"))?;
            Tok::Num(value)
        } else if c.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < b.len() && (b[self.pos].is_ascii_alphanumeric() || b[self.pos] == b'_')
            {
                self.pos += 1;
            }
            Tok::Ident(start, self.pos)
        } else {
            let tok = match c {
                b'+' => Tok::Op(Op::Add),
                b'-' => Tok::Op(Op::Sub),
                b'*' => Tok::Op(Op::Mul),
                b'/' => Tok::Op(Op::Div),
                b'%' => Tok::Op(Op::Mod),
                b'^' => Tok::Op(Op::Pow),
                b',' => Tok::Op(Op::Comma),
                b'(' => Tok::Open,
                b')' => Tok::Close,
                _ => return Err(self.error("unexpected character")),
            };
            self.pos += 1;
            tok
        };
        Ok(())
    }

    fn list(&mut self) -> Result<Node, ParseError> {
        let mut node = self.expr()?;
        while self.tok == Tok::Op(Op::Comma) {
            self.next()?;
            node = bin(Op::Comma, node, self.expr()?);
        }
        Ok(node)
    }

    fn expr(&mut self) -> Result<Node, ParseError> {
        let mut node = self.term()?;
        while let Tok::Op(op @ (Op::Add | Op::Sub)) = self.tok {
            self.next()?;
            node = bin(op, node, self.term()?);
        }
        Ok(node)
    }

    fn term(&mut self) -> Result<Node, ParseError> {
        let mut node = self.factor()?;
        while let Tok::Op(op @ (Op::Mul | Op::Div | Op::Mod)) = self.tok {
            self.next()?;
            node = bin(op, node, self.factor()?);
        }
        Ok(node)
    }

    fn factor(&mut self) -> Result<Node, ParseError> {
        let mut node = self.power()?;
        while self.tok == Tok::Op(Op::Pow) {
            self.next()?;
            node = bin(Op::Pow, node, self.power()?);
        }
        Ok(node)
    }

    fn power(&mut self) -> Result<Node, ParseError> {
        let mut negative = false;
        while let Tok::Op(op @ (Op::Add | Op::Sub)) = self.tok {
            negative ^= op == Op::Sub;
            self.next()?;
        }
        let node = self.base()?;
        Ok(if negative {
            fold(Node::Neg(Box::new(node)))
        } else {
            node
        })
    }

    fn base(&mut self) -> Result<Node, ParseError> {
        match self.tok {
            Tok::Num(value) => {
                self.next()?;
                Ok(Node::Const(value))
            }
            Tok::Ident(start, end) => {
                let name = &self.src[start..end];
                if let Some(i) = self.vars.iter().position(|v| *v == name) {
                    self.next()?;
                    return Ok(Node::Var(i));
                }
                let Some(builtin) = builtin(name) else {
                    return Err(self.error(&format!("unknown name '{name}'")));
                };
                self.next()?;
                match builtin {
                    Builtin::Const(value) => {
                        if self.tok == Tok::Open {
                            self.next()?;
                            self.close()?;
                        }
                        Ok(Node::Const(value))
                    }
                    Builtin::F1(f) => {
                        self.enter()?;
                        let arg = self.power()?;
                        self.nesting -= 1;
                        Ok(fold(Node::F1(f, Box::new(arg))))
                    }
                    Builtin::F2(f) => {
                        if self.tok != Tok::Open {
                            return Err(self.error(&format!("expected '(' after '{name}'")));
                        }
                        self.enter()?;
                        self.next()?;
                        let a = self.expr()?;
                        if self.tok != Tok::Op(Op::Comma) {
                            return Err(self.error(&format!("'{name}' takes 2 arguments")));
                        }
                        self.next()?;
                        let b = self.expr()?;
                        self.close()?;
                        self.nesting -= 1;
                        Ok(fold(Node::F2(f, Box::new(a), Box::new(b))))
                    }
                }
            }
            Tok::Open => {
                self.enter()?;
                self.next()?;
                let node = self.list()?;
                self.close()?;
                self.nesting -= 1;
                Ok(node)
            }
            Tok::End => Err(self.error("unexpected end of expression")),
            _ => Err(self.error("expected a number, variable, function or '('")),
        }
    }

    fn enter(&mut self) -> Result<(), ParseError> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            return Err(self.error(&format!("nested deeper than {MAX_NESTING} levels")));
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), ParseError> {
        if self.tok != Tok::Close {
            return Err(self.error("expected ')'"));
        }
        self.next()
    }
}

// ----------------------------------------------------------------- compiler

fn compile(node: &Node) -> Closure {
    match *node {
        Node::Const(c) => Arc::new(move |_| c),
        Node::Var(i) => Arc::new(move |v| v[i]),
        Node::Neg(ref a) => {
            let a = compile(a);
            Arc::new(move |v| -a(v))
        }
        Node::Bin(op, ref a, ref b) => match (&**a, &**b) {
            // Leaf shapes skip an indirect call per operand.
            (&Node::Var(i), &Node::Const(c)) => Arc::new(move |v| op.apply(v[i], c)),
            (&Node::Const(c), &Node::Var(i)) => Arc::new(move |v| op.apply(c, v[i])),
            (&Node::Var(i), &Node::Var(j)) => Arc::new(move |v| op.apply(v[i], v[j])),
            _ => {
                let (a, b) = (compile(a), compile(b));
                match op {
                    Op::Add => Arc::new(move |v| a(v) + b(v)),
                    Op::Sub => Arc::new(move |v| a(v) - b(v)),
                    Op::Mul => Arc::new(move |v| a(v) * b(v)),
                    Op::Div => Arc::new(move |v| a(v) / b(v)),
                    Op::Mod => Arc::new(move |v| a(v) % b(v)),
                    Op::Pow => Arc::new(move |v| a(v).powf(b(v))),
                    Op::Comma => Arc::new(move |v| {
                        a(v);
                        b(v)
                    }),
                }
            }
        },
        Node::F1(f, ref a) => {
            let a = compile(a);
            Arc::new(move |v| f(a(v)))
        }
        Node::F2(f, ref a, ref b) => {
            let (a, b) = (compile(a), compile(b));
            Arc::new(move |v| f(a(v), b(v)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(src: &str) -> f64 {
        Expr::compile(src, &["x", "y"]).unwrap().eval(&[0.5, 2.0])
    }

    fn error(src: &str) -> ParseError {
        Expr::compile(src, &["x", "y"]).unwrap_err()
    }

    #[test]
    fn tinyexpr_precedence() {
        assert_eq!(eval("-2^2"), 4.0);
        assert_eq!(eval("2^3^2"), 64.0);
        assert_eq!(eval("1+2*3-4/8"), 6.5);
        assert_eq!(eval("7%3*2"), 2.0);
        assert_eq!(eval("2*-x"), -1.0);
        assert_eq!(eval("x--y"), 2.5);
        assert_eq!(eval("+-+x"), -0.5);
    }

    #[test]
    fn functions_with_and_without_parentheses() {
        assert_eq!(eval("sqrt 16*x"), 2.0);
        assert_eq!(eval("sin x^2"), 0.5f64.sin().powi(2));
        assert_eq!(eval("log(1000)"), 3.0);
        assert_eq!(eval("ln e"), 1.0);
        assert_eq!(eval("pi()"), std::f64::consts::PI);
        assert_eq!(eval("pow(y, 3)"), 8.0);
        assert_eq!(eval("atan2(1, 1)"), std::f64::consts::FRAC_PI_4);
        assert_eq!(eval("fac(5) + ncr(5, 2) + npr(5, 2)"), 150.0);
        assert_eq!(eval("(1, 2) + x"), 2.5);
    }

    #[test]
    fn numbers_as_strtod_reads_them() {
        assert_eq!(eval("10."), 10.0);
        assert_eq!(eval(".25"), 0.25);
        assert_eq!(eval("1.5e2"), 150.0);
        assert_eq!(eval("2E-1"), 0.2);
        assert_eq!(eval("1.e1"), 10.0);
        assert!(Expr::compile(".", &[]).is_err());
    }

    #[test]
    fn undefined_points_are_nan_or_infinite() {
        assert!(eval("0/0").is_nan());
        assert!(eval("sqrt(-1)").is_nan());
        assert_eq!(eval("1/0"), f64::INFINITY);
        assert_eq!(eval("ln 0"), f64::NEG_INFINITY);
        assert!(eval("fac(-1)").is_nan());
        assert_eq!(eval("fac(100)"), f64::INFINITY);
        for src in ["fac(0/0)", "ncr(0/0, 2)", "ncr(5, 0/0)", "npr(0/0, 2)"] {
            assert!(eval(src).is_nan(), "{src}");
        }
    }

    #[test]
    fn errors_point_at_the_problem() {
        let cases = [
            ("", 0, "unexpected end"),
            ("2+", 2, "unexpected end"),
            ("(x", 2, "expected ')'"),
            ("foo(x)", 0, "unknown name 'foo'"),
            ("x y", 2, "unexpected input"),
            ("sin()", 4, "expected a number"),
            ("pow(2)", 5, "takes 2 arguments"),
            ("atan2 1", 6, "expected '('"),
            ("2**3", 2, "expected a number"),
            ("x)", 1, "unexpected input"),
            ("2 # 3", 2, "unexpected character"),
            ("x + π", 4, "unexpected character"),
        ];
        for (src, position, message) in cases {
            let e = error(src);
            assert_eq!(e.position, position, "{src:?}: {e}");
            assert!(e.message.contains(message), "{src:?}: {e}");
        }
    }

    #[test]
    fn variables_are_positional_and_case_sensitive() {
        let e = Expr::compile("t - 2*s", &["t", "s"]).unwrap();
        assert_eq!(e.arity(), 2);
        assert_eq!(e.eval(&[5.0, 1.0]), 3.0);
        assert!(Expr::compile("X", &["x"]).is_err());
        assert!(Expr::compile("x", &["t"]).is_err());
    }

    #[test]
    fn constants_are_folded() {
        let e = Expr::compile("2*pi*sin(pi/2)", &[]).unwrap();
        assert_eq!(e.eval(&[]), 2.0 * std::f64::consts::PI);
    }

    #[test]
    fn limits_guard_against_hostile_input() {
        let deep = format!("{}x{}", "(".repeat(MAX_NESTING), ")".repeat(MAX_NESTING));
        assert_eq!(eval(&deep.replace('x', "1")), 1.0);
        let too_deep = format!(
            "{}1{}",
            "(".repeat(MAX_NESTING + 1),
            ")".repeat(MAX_NESTING + 1)
        );
        assert!(error(&too_deep).message.contains("nested deeper"));
        let calls = "sin ".repeat(MAX_NESTING + 1) + "x";
        assert!(error(&calls).message.contains("nested deeper"));
        let long = "x+".repeat(MAX_SOURCE_LEN / 2) + "x";
        assert!(error(&long).message.contains("longer than"));
        // The longest accepted chain still evaluates without exhausting the stack.
        let chain = "x+".repeat(MAX_SOURCE_LEN / 2 - 1) + "x";
        assert_eq!(eval(&chain), 0.5 * (MAX_SOURCE_LEN / 2) as f64);
    }

    #[test]
    fn compiled_expressions_are_shareable() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Expr>();
        let e = Expr::compile("x*y", &["x", "y"]).unwrap();
        let total: f64 = std::thread::scope(|s| {
            let handles: Vec<_> = (0..4)
                .map(|k| {
                    let e = &e;
                    s.spawn(move || e.eval(&[k as f64, 2.0]))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(total, 12.0);
    }
}
