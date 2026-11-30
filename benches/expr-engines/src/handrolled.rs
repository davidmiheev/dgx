//! Prototype of a hand-written engine with tinyexpr's grammar, as a candidate
//! for dgx-expr. One parser, three evaluation strategies: a tree walk, a tree
//! of closures (what tinyexpr does with function pointers) and a stack
//! machine.
//!
//! Grammar (tinyexpr, default options: `^` left-associative, `log` = log10):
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

use std::fmt;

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

#[derive(Clone, Debug)]
enum Node {
    Const(f64),
    Var(usize),
    Neg(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    F1(fn(f64) -> f64, Box<Node>),
    F2(fn(f64, f64) -> f64, Box<Node>, Box<Node>),
}

/// A compile error: what and where (byte offset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub position: usize,
    pub message: &'static str,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}", self.message, self.position)
    }
}

// ---------------------------------------------------------------- builtins

fn fac(a: f64) -> f64 {
    if a.is_nan() || a < 0.0 {
        return f64::NAN;
    }
    if a > u32::MAX as f64 {
        return f64::INFINITY;
    }
    let ua = a as u32 as u64;
    let mut result: u64 = 1;
    for i in 1..=ua {
        if i > u64::MAX / result {
            return f64::INFINITY;
        }
        result *= i;
    }
    result as f64
}

fn ncr(n: f64, r: f64) -> f64 {
    // NaN would truncate to 0 and underflow below (found by fuzzing dgx-expr).
    if n.is_nan() || r.is_nan() || n < 0.0 || r < 0.0 || n < r {
        return f64::NAN;
    }
    if n > u32::MAX as f64 || r > u32::MAX as f64 {
        return f64::INFINITY;
    }
    let un = n as u32 as u64;
    let mut ur = r as u32 as u64;
    let mut result: u64 = 1;
    if ur > un / 2 {
        ur = un - ur;
    }
    for i in 1..=ur {
        if result > u64::MAX / (un - ur + i) {
            return f64::INFINITY;
        }
        result *= un - ur + i;
        result /= i;
    }
    result as f64
}

fn npr(n: f64, r: f64) -> f64 {
    ncr(n, r) * fac(r)
}

enum Builtin {
    F0(f64),
    F1(fn(f64) -> f64),
    F2(fn(f64, f64) -> f64),
}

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
        "e" => F0(std::f64::consts::E),
        "exp" => F1(f64::exp),
        "fac" => F1(fac),
        "floor" => F1(f64::floor),
        "ln" => F1(f64::ln),
        "log" | "log10" => F1(f64::log10),
        "ncr" => F2(ncr),
        "npr" => F2(npr),
        "pi" => F0(std::f64::consts::PI),
        "pow" => F2(f64::powf),
        "sin" => F1(f64::sin),
        "sinh" => F1(f64::sinh),
        "sqrt" => F1(f64::sqrt),
        "tan" => F1(f64::tan),
        "tanh" => F1(f64::tanh),
        _ => return None,
    })
}

// ------------------------------------------------------------------ lexer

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
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, vars: &'a [&'a str]) -> Result<Self, Error> {
        let mut p = Self {
            src,
            vars,
            pos: 0,
            tok: Tok::End,
            tok_start: 0,
        };
        p.next()?;
        Ok(p)
    }

    fn err(&self, message: &'static str) -> Error {
        Error {
            position: self.tok_start,
            message,
        }
    }

    fn next(&mut self) -> Result<(), Error> {
        let b = self.src.as_bytes();
        while self.pos < b.len() && matches!(b[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
            self.pos += 1;
        }
        self.tok_start = self.pos;
        if self.pos >= b.len() {
            self.tok = Tok::End;
            return Ok(());
        }
        let c = b[self.pos];
        self.tok = if c.is_ascii_digit() || c == b'.' {
            // strtod-like: digits [. digits] [(e|E) [+-] digits]
            let start = self.pos;
            while self.pos < b.len() && b[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos < b.len() && b[self.pos] == b'.' {
                self.pos += 1;
                while self.pos < b.len() && b[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
            }
            if self.pos < b.len() && (b[self.pos] == b'e' || b[self.pos] == b'E') {
                let mut q = self.pos + 1;
                if q < b.len() && (b[q] == b'+' || b[q] == b'-') {
                    q += 1;
                }
                if q < b.len() && b[q].is_ascii_digit() {
                    while q < b.len() && b[q].is_ascii_digit() {
                        q += 1;
                    }
                    self.pos = q;
                }
            }
            let text = &self.src[start..self.pos];
            if !text.bytes().any(|b| b.is_ascii_digit()) {
                return Err(self.err("bad number"));
            }
            let text = if text.starts_with('.') {
                format!("0{text}")
            } else {
                text.to_owned()
            };
            let text = text.strip_suffix('.').map(str::to_owned).unwrap_or(text);
            Tok::Num(text.parse().map_err(|_| self.err("bad number"))?)
        } else if c.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < b.len() && (b[self.pos].is_ascii_alphanumeric() || b[self.pos] == b'_')
            {
                self.pos += 1;
            }
            Tok::Ident(start, self.pos)
        } else {
            self.pos += 1;
            match c {
                b'+' => Tok::Op(Op::Add),
                b'-' => Tok::Op(Op::Sub),
                b'*' => Tok::Op(Op::Mul),
                b'/' => Tok::Op(Op::Div),
                b'%' => Tok::Op(Op::Mod),
                b'^' => Tok::Op(Op::Pow),
                b',' => Tok::Op(Op::Comma),
                b'(' => Tok::Open,
                b')' => Tok::Close,
                _ => return Err(self.err("unexpected character")),
            }
        };
        Ok(())
    }

    fn list(&mut self) -> Result<Node, Error> {
        let mut ret = self.expr()?;
        while self.tok == Tok::Op(Op::Comma) {
            self.next()?;
            ret = bin(Op::Comma, ret, self.expr()?);
        }
        Ok(ret)
    }

    fn expr(&mut self) -> Result<Node, Error> {
        let mut ret = self.term()?;
        while let Tok::Op(op @ (Op::Add | Op::Sub)) = self.tok {
            self.next()?;
            ret = bin(op, ret, self.term()?);
        }
        Ok(ret)
    }

    fn term(&mut self) -> Result<Node, Error> {
        let mut ret = self.factor()?;
        while let Tok::Op(op @ (Op::Mul | Op::Div | Op::Mod)) = self.tok {
            self.next()?;
            ret = bin(op, ret, self.factor()?);
        }
        Ok(ret)
    }

    fn factor(&mut self) -> Result<Node, Error> {
        let mut ret = self.power()?;
        while self.tok == Tok::Op(Op::Pow) {
            self.next()?;
            ret = bin(Op::Pow, ret, self.power()?);
        }
        Ok(ret)
    }

    fn power(&mut self) -> Result<Node, Error> {
        let mut negative = false;
        while let Tok::Op(op @ (Op::Add | Op::Sub)) = self.tok {
            negative ^= op == Op::Sub;
            self.next()?;
        }
        let b = self.base()?;
        Ok(if negative {
            fold(Node::Neg(Box::new(b)))
        } else {
            b
        })
    }

    fn base(&mut self) -> Result<Node, Error> {
        match self.tok {
            Tok::Num(v) => {
                self.next()?;
                Ok(Node::Const(v))
            }
            Tok::Ident(s, e) => {
                let name = &self.src[s..e];
                if let Some(i) = self.vars.iter().position(|v| *v == name) {
                    self.next()?;
                    return Ok(Node::Var(i));
                }
                match builtin(name) {
                    Some(Builtin::F0(v)) => {
                        self.next()?;
                        if self.tok == Tok::Open {
                            self.next()?;
                            self.expect_close()?;
                        }
                        Ok(Node::Const(v))
                    }
                    Some(Builtin::F1(f)) => {
                        self.next()?;
                        let a = self.power()?;
                        Ok(fold(Node::F1(f, Box::new(a))))
                    }
                    Some(Builtin::F2(f)) => {
                        self.next()?;
                        if self.tok != Tok::Open {
                            return Err(self.err("expected '('"));
                        }
                        self.next()?;
                        let a = self.expr()?;
                        if self.tok != Tok::Op(Op::Comma) {
                            return Err(self.err("expected ','"));
                        }
                        self.next()?;
                        let b = self.expr()?;
                        self.expect_close()?;
                        Ok(fold(Node::F2(f, Box::new(a), Box::new(b))))
                    }
                    None => Err(Error {
                        position: s,
                        message: "unknown name",
                    }),
                }
            }
            Tok::Open => {
                self.next()?;
                let r = self.list()?;
                self.expect_close()?;
                Ok(r)
            }
            _ => Err(self.err("expected a number, variable, function or '('")),
        }
    }

    fn expect_close(&mut self) -> Result<(), Error> {
        if self.tok != Tok::Close {
            return Err(self.err("expected ')'"));
        }
        self.next()
    }
}

fn bin(op: Op, a: Node, b: Node) -> Node {
    fold(Node::Bin(op, Box::new(a), Box::new(b)))
}

/// Constant folding, as tinyexpr's `optimize` does for pure functions.
fn fold(n: Node) -> Node {
    match &n {
        Node::Neg(a) => {
            if let Node::Const(a) = **a {
                return Node::Const(-a);
            }
        }
        Node::Bin(op, a, b) => {
            if let (Node::Const(a), Node::Const(b)) = (&**a, &**b) {
                return Node::Const(op.apply(*a, *b));
            }
        }
        Node::F1(f, a) => {
            if let Node::Const(a) = **a {
                return Node::Const(f(a));
            }
        }
        Node::F2(f, a, b) => {
            if let (Node::Const(a), Node::Const(b)) = (&**a, &**b) {
                return Node::Const(f(*a, *b));
            }
        }
        _ => {}
    }
    n
}

// ------------------------------------------------------------ evaluation

/// A parsed expression; variables are passed in the order given to [`parse`].
#[derive(Clone, Debug)]
pub struct Expr {
    root: Node,
}

pub fn parse(src: &str, vars: &[&str]) -> Result<Expr, Error> {
    let mut p = Parser::new(src, vars)?;
    let root = p.list()?;
    if p.tok != Tok::End {
        return Err(p.err("unexpected input"));
    }
    Ok(Expr { root })
}

impl Expr {
    /// Tree walk.
    pub fn eval(&self, vars: &[f64]) -> f64 {
        walk(&self.root, vars)
    }

    /// Tree of closures.
    pub fn closure(&self) -> Closure {
        compile(&self.root)
    }

    /// Stack machine.
    pub fn program(&self) -> Program {
        let mut code = Vec::new();
        let depth = emit(&self.root, &mut code);
        Program { code, depth }
    }
}

fn walk(n: &Node, v: &[f64]) -> f64 {
    match n {
        Node::Const(c) => *c,
        Node::Var(i) => v[*i],
        Node::Neg(a) => -walk(a, v),
        Node::Bin(op, a, b) => op.apply(walk(a, v), walk(b, v)),
        Node::F1(f, a) => f(walk(a, v)),
        Node::F2(f, a, b) => f(walk(a, v), walk(b, v)),
    }
}

pub type Closure = Box<dyn Fn(&[f64]) -> f64 + Send + Sync>;

fn compile(n: &Node) -> Closure {
    match n {
        &Node::Const(c) => Box::new(move |_| c),
        &Node::Var(i) => Box::new(move |v| v[i]),
        Node::Neg(a) => {
            let a = compile(a);
            Box::new(move |v| -a(v))
        }
        Node::Bin(op, a, b) => {
            // Specialise the common leaf shapes so they skip one indirect call.
            match (&**a, &**b) {
                (&Node::Var(i), &Node::Const(c)) => {
                    let op = *op;
                    Box::new(move |v| op.apply(v[i], c))
                }
                (&Node::Const(c), &Node::Var(i)) => {
                    let op = *op;
                    Box::new(move |v| op.apply(c, v[i]))
                }
                (&Node::Var(i), &Node::Var(j)) => {
                    let op = *op;
                    Box::new(move |v| op.apply(v[i], v[j]))
                }
                _ => {
                    let (a, b) = (compile(a), compile(b));
                    match op {
                        Op::Add => Box::new(move |v| a(v) + b(v)),
                        Op::Sub => Box::new(move |v| a(v) - b(v)),
                        Op::Mul => Box::new(move |v| a(v) * b(v)),
                        Op::Div => Box::new(move |v| a(v) / b(v)),
                        Op::Mod => Box::new(move |v| a(v) % b(v)),
                        Op::Pow => Box::new(move |v| a(v).powf(b(v))),
                        Op::Comma => Box::new(move |v| {
                            a(v);
                            b(v)
                        }),
                    }
                }
            }
        }
        Node::F1(f, a) => {
            let (f, a) = (*f, compile(a));
            Box::new(move |v| f(a(v)))
        }
        Node::F2(f, a, b) => {
            let (f, a, b) = (*f, compile(a), compile(b));
            Box::new(move |v| f(a(v), b(v)))
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Instr {
    Const(f64),
    Var(usize),
    Neg,
    Bin(Op),
    F1(fn(f64) -> f64),
    F2(fn(f64, f64) -> f64),
}

/// Postfix code; `depth` is the stack size it needs.
#[derive(Clone, Debug)]
pub struct Program {
    code: Vec<Instr>,
    depth: usize,
}

fn emit(n: &Node, code: &mut Vec<Instr>) -> usize {
    match n {
        Node::Const(c) => {
            code.push(Instr::Const(*c));
            1
        }
        Node::Var(i) => {
            code.push(Instr::Var(*i));
            1
        }
        Node::Neg(a) => {
            let d = emit(a, code);
            code.push(Instr::Neg);
            d
        }
        Node::Bin(op, a, b) => {
            let da = emit(a, code);
            let db = emit(b, code);
            code.push(Instr::Bin(*op));
            da.max(db + 1)
        }
        Node::F1(f, a) => {
            let d = emit(a, code);
            code.push(Instr::F1(*f));
            d
        }
        Node::F2(f, a, b) => {
            let da = emit(a, code);
            let db = emit(b, code);
            code.push(Instr::F2(*f));
            da.max(db + 1)
        }
    }
}

impl Program {
    pub fn eval(&self, v: &[f64]) -> f64 {
        const SMALL: usize = 32;
        if self.depth <= SMALL {
            let mut stack = [0.0; SMALL];
            self.run(v, &mut stack)
        } else {
            let mut stack = vec![0.0; self.depth];
            self.run(v, &mut stack)
        }
    }

    fn run(&self, v: &[f64], s: &mut [f64]) -> f64 {
        let mut sp = 0;
        for ins in &self.code {
            match *ins {
                Instr::Const(c) => {
                    s[sp] = c;
                    sp += 1;
                }
                Instr::Var(i) => {
                    s[sp] = v[i];
                    sp += 1;
                }
                Instr::Neg => s[sp - 1] = -s[sp - 1],
                Instr::Bin(op) => {
                    sp -= 1;
                    s[sp - 1] = op.apply(s[sp - 1], s[sp]);
                }
                Instr::F1(f) => s[sp - 1] = f(s[sp - 1]),
                Instr::F2(f) => {
                    sp -= 1;
                    s[sp - 1] = f(s[sp - 1], s[sp]);
                }
            }
        }
        s[0]
    }
}
