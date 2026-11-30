//! Step 1.4: speed and tinyexpr compatibility of expression engines.
//!
//!   cargo run --release
//!
//! Prints Markdown tables; docs/decisions/0001-expression-engine.md records
//! the numbers and the decision.

#[path = "../../../crates/dgx-expr/tests/data/tinyexpr_corpus.rs"]
mod corpus;
mod handrolled;

use std::cell::{Cell, RefCell};
use std::hint::black_box;
use std::time::{Duration, Instant};

/// 576² = 331,776 evaluations: about one surface rebuild in the C version.
const SIDE: usize = 576;
const RUNS: usize = 9;
const THREADS: usize = 4;

struct Workload {
    name: &'static str,
    src: &'static str,
    vars: &'static [&'static str],
    lo: f64,
    hi: f64,
    native: fn(&[f64]) -> f64,
}

const PI: f64 = std::f64::consts::PI;

const WORKLOADS: [Workload; 3] = [
    Workload {
        name: "u(x, y), surface",
        src: "3*cos(3*sqrt(x*x+y*y))*exp(-sqrt(x*x+y*y)/3.)",
        vars: &["x", "y"],
        lo: -5.0,
        hi: 5.0,
        native: |v| {
            let r = (v[0] * v[0] + v[1] * v[1]).sqrt();
            3.0 * (3.0 * r).cos() * (-r / 3.0).exp()
        },
    },
    Workload {
        name: "px(t, s), parametric surface",
        src: "3*(3+cos(t/2.)*sin(s) - sin(t/2.)*sin(2*s))*cos(t)",
        vars: &["t", "s"],
        lo: -PI,
        hi: PI,
        native: |v| {
            let (t, s) = (v[0], v[1]);
            3.0 * (3.0 + (t / 2.0).cos() * s.sin() - (t / 2.0).sin() * (2.0 * s).sin()) * t.cos()
        },
    },
    Workload {
        name: "f(x), 2D graph",
        src: "10./x/x-9./x",
        vars: &["x"],
        lo: -5.0,
        hi: 5.0,
        native: |v| 10.0 / v[0] / v[0] - 9.0 / v[0],
    },
];

fn points(w: &Workload) -> Vec<[f64; 2]> {
    let step = (w.hi - w.lo) / (SIDE - 1) as f64;
    (0..SIDE * SIDE)
        .map(|k| {
            if w.vars.len() == 1 {
                [
                    w.lo + k as f64 * (w.hi - w.lo) / (SIDE * SIDE - 1) as f64,
                    0.0,
                ]
            } else {
                [
                    w.lo + (k % SIDE) as f64 * step,
                    w.lo + (k / SIDE) as f64 * step,
                ]
            }
        })
        .collect()
}

/// Median wall time of one pass over `pts`, single-threaded.
fn time_serial(pts: &[[f64; 2]], n: usize, mut f: impl FnMut(&[f64]) -> f64) -> Duration {
    let mut times = Vec::with_capacity(RUNS);
    for run in 0..RUNS + 2 {
        let start = Instant::now();
        let mut sum = 0.0;
        for p in pts {
            sum += f(&p[..n]);
        }
        black_box(sum);
        if run >= 2 {
            times.push(start.elapsed());
        }
    }
    times.sort();
    times[RUNS / 2]
}

/// Median wall time of one pass over `pts` split across `THREADS` threads.
fn time_parallel(pts: &[[f64; 2]], n: usize, f: impl Fn(&[f64]) -> f64 + Sync) -> Duration {
    let mut times = Vec::with_capacity(RUNS);
    let chunk = pts.len().div_ceil(THREADS);
    for run in 0..RUNS + 2 {
        let start = Instant::now();
        std::thread::scope(|s| {
            for part in pts.chunks(chunk) {
                let f = &f;
                s.spawn(move || {
                    let mut sum = 0.0;
                    for p in part {
                        sum += f(&p[..n]);
                    }
                    black_box(sum)
                });
            }
        });
        if run >= 2 {
            times.push(start.elapsed());
        }
    }
    times.sort();
    times[RUNS / 2]
}

fn assert_send_sync<T: Send + Sync>(_: &T) {}

// ------------------------------------------------------------- adapters

/// exmex orders variables alphabetically; map them to our order.
struct Exmex {
    expr: exmex::FlatEx<f64>,
    perm: Vec<usize>,
}

impl Exmex {
    fn new(src: &str, vars: &[&str]) -> Result<Self, String> {
        use exmex::prelude::*;
        let expr = exmex::parse::<f64>(src).map_err(|e| e.to_string())?;
        let perm = expr
            .var_names()
            .iter()
            .map(|name| {
                vars.iter()
                    .position(|v| v == name)
                    .ok_or_else(|| format!("unknown variable '{name}'"))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { expr, perm })
    }

    fn eval(&self, v: &[f64]) -> f64 {
        self.try_eval(v).unwrap_or(f64::NAN)
    }

    fn try_eval(&self, v: &[f64]) -> Result<f64, String> {
        use exmex::prelude::*;
        let mut args = [0.0; 2];
        for (k, &i) in self.perm.iter().enumerate() {
            args[k] = v[i];
        }
        self.expr
            .eval(&args[..self.perm.len()])
            .map_err(|e| e.to_string())
    }
}

type Fn1 = fn(f64) -> f64;
type Fn2 = fn(f64, f64) -> f64;

/// evalexpr 11 with tinyexpr's function names registered (it has its own
/// under `math::`) and the variables set in a mutable context per call.
struct Evalexpr {
    node: evalexpr::Node,
    ctx: RefCell<evalexpr::HashMapContext>,
    vars: Vec<String>,
}

impl Evalexpr {
    fn new(src: &str, vars: &[&str]) -> Result<Self, String> {
        use evalexpr::{ContextWithMutableFunctions, ContextWithMutableVariables, Function, Value};
        let node = evalexpr::build_operator_tree(src).map_err(|e| e.to_string())?;
        let mut ctx = evalexpr::HashMapContext::new();
        let f1: [(&str, Fn1); 16] = [
            ("sin", f64::sin),
            ("cos", f64::cos),
            ("tan", f64::tan),
            ("asin", f64::asin),
            ("acos", f64::acos),
            ("atan", f64::atan),
            ("sinh", f64::sinh),
            ("cosh", f64::cosh),
            ("tanh", f64::tanh),
            ("sqrt", f64::sqrt),
            ("exp", f64::exp),
            ("ln", f64::ln),
            ("log", f64::log10),
            ("log10", f64::log10),
            ("abs", f64::abs),
            ("ceil", f64::ceil),
        ];
        for (name, f) in f1 {
            ctx.set_function(
                name.into(),
                Function::new(move |a| Ok(Value::Float(f(a.as_number()?)))),
            )
            .map_err(|e| e.to_string())?;
        }
        let f2: [(&str, Fn2); 2] = [("pow", f64::powf), ("atan2", f64::atan2)];
        for (name, f) in f2 {
            ctx.set_function(
                name.into(),
                Function::new(move |a| {
                    let t = a.as_fixed_len_tuple(2)?;
                    Ok(Value::Float(f(t[0].as_number()?, t[1].as_number()?)))
                }),
            )
            .map_err(|e| e.to_string())?;
        }
        ctx.set_value("pi".into(), Value::Float(PI))
            .map_err(|e| e.to_string())?;
        ctx.set_value("e".into(), Value::Float(std::f64::consts::E))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            node,
            ctx: RefCell::new(ctx),
            vars: vars.iter().map(|s| s.to_string()).collect(),
        })
    }

    fn eval(&self, v: &[f64]) -> f64 {
        self.try_eval(v).unwrap_or(f64::NAN)
    }

    fn try_eval(&self, v: &[f64]) -> Result<f64, String> {
        use evalexpr::{ContextWithMutableVariables, Value};
        let mut ctx = self.ctx.borrow_mut();
        for (name, &x) in self.vars.iter().zip(v) {
            ctx.set_value(name.clone(), Value::Float(x)).unwrap();
        }
        self.node
            .eval_number_with_context(&*ctx)
            .map_err(|e| e.to_string())
    }
}

/// fasteval with the missing tinyexpr functions (sqrt, exp, ...) and the
/// variables provided by its namespace callback.
struct Fasteval {
    slab: fasteval::Slab,
    compiled: fasteval::Instruction,
    vars: Vec<String>,
    values: Cell<[f64; 2]>,
}

impl Fasteval {
    fn new(src: &str, vars: &[&str]) -> Result<Self, String> {
        use fasteval::Compiler;
        let parser = fasteval::Parser::new();
        let mut slab = fasteval::Slab::new();
        let compiled = parser
            .parse(src, &mut slab.ps)
            .map_err(|e| e.to_string())?
            .from(&slab.ps)
            .compile(&slab.ps, &mut slab.cs);
        Ok(Self {
            slab,
            compiled,
            vars: vars.iter().map(|s| s.to_string()).collect(),
            values: Cell::new([0.0; 2]),
        })
    }

    fn eval(&self, v: &[f64]) -> f64 {
        self.try_eval(v).unwrap_or(f64::NAN)
    }

    fn try_eval(&self, v: &[f64]) -> Result<f64, String> {
        use fasteval::Evaler;
        let mut vals = [0.0; 2];
        vals[..v.len()].copy_from_slice(v);
        self.values.set(vals);
        let mut ns = |name: &str, args: Vec<f64>| -> Option<f64> {
            if let Some(i) = self.vars.iter().position(|v| v == name) {
                return Some(self.values.get()[i]);
            }
            Some(match (name, args.as_slice()) {
                ("sqrt", [a]) => a.sqrt(),
                ("exp", [a]) => a.exp(),
                ("ln", [a]) => a.ln(),
                ("log10", [a]) => a.log10(),
                ("pow", [a, b]) => a.powf(*b),
                ("atan2", [a, b]) => a.atan2(*b),
                ("pi", []) => PI,
                ("e", []) => std::f64::consts::E,
                _ => return None,
            })
        };
        self.compiled
            .eval(&self.slab, &mut ns)
            .map_err(|e| e.to_string())
    }
}

// ------------------------------------------------------------------ main

fn main() {
    println!("## Speed\n");
    println!(
        "Median of {RUNS} passes over {} points. ns per evaluation, single thread;",
        SIDE * SIDE
    );
    println!(
        "then ms per pass on {THREADS} threads for engines whose compiled form is Send + Sync.\n"
    );

    for w in &WORKLOADS {
        let pts = points(w);
        let n = w.vars.len();
        println!("### {} = `{}`\n", w.name, w.src);
        println!("| Engine | ns/eval | ms/pass | ms/pass, {THREADS} threads |");
        println!("|---|---:|---:|---:|");
        let row = |name: &str, serial: Duration, parallel: Option<Duration>| {
            let ns = serial.as_secs_f64() * 1e9 / pts.len() as f64;
            let par = parallel.map_or("n/a".to_owned(), |d| {
                format!("{:.2}", d.as_secs_f64() * 1e3)
            });
            println!(
                "| {name} | {ns:.1} | {:.2} | {par} |",
                serial.as_secs_f64() * 1e3
            );
        };

        row(
            "native Rust (lower bound)",
            time_serial(&pts, n, w.native),
            Some(time_parallel(&pts, n, w.native)),
        );

        let e = handrolled::parse(w.src, w.vars).expect("hand-written parse");
        let walk = |v: &[f64]| e.eval(v);
        assert_send_sync(&e);
        row(
            "hand-written, tree walk",
            time_serial(&pts, n, walk),
            Some(time_parallel(&pts, n, walk)),
        );
        let c = e.closure();
        assert_send_sync(&c);
        let cl = |v: &[f64]| c(v);
        row(
            "hand-written, closures",
            time_serial(&pts, n, cl),
            Some(time_parallel(&pts, n, cl)),
        );
        let p = e.program();
        assert_send_sync(&p);
        let vm = |v: &[f64]| p.eval(v);
        row(
            "hand-written, stack machine",
            time_serial(&pts, n, vm),
            Some(time_parallel(&pts, n, vm)),
        );

        match Exmex::new(w.src, w.vars) {
            Ok(x) => {
                assert_send_sync(&x.expr);
                let f = |v: &[f64]| x.eval(v);
                row(
                    "exmex 0.21",
                    time_serial(&pts, n, f),
                    Some(time_parallel(&pts, n, f)),
                );
            }
            Err(e) => println!("| exmex 0.21 | parse error: {e} | | |"),
        }
        match Evalexpr::new(w.src, w.vars) {
            Ok(x) => row(
                "evalexpr 11.3 (shims)",
                time_serial(&pts, n, |v| x.eval(v)),
                None,
            ),
            Err(e) => println!("| evalexpr 11.3 | parse error: {e} | | |"),
        }
        match Fasteval::new(w.src, w.vars) {
            Ok(x) => row(
                "fasteval 0.2 (shims)",
                time_serial(&pts, n, |v| x.eval(v)),
                None,
            ),
            Err(e) => println!("| fasteval 0.2 | parse error: {e} | | |"),
        }

        // All engines must agree on the workload itself.
        let probe = [0.3, -1.1];
        let expected = (w.native)(&probe[..n]);
        for (name, got) in [
            ("tree walk", e.eval(&probe[..n])),
            ("closures", c(&probe[..n])),
            ("stack machine", p.eval(&probe[..n])),
        ] {
            assert!(
                (got - expected).abs() < 1e-12,
                "{name}: {got} != {expected}"
            );
        }
        println!();
    }

    println!("## tinyexpr compatibility\n");
    println!(
        "{} cases from tinyexpr_ref.c, evaluated at x = {}, y = {}.",
        corpus::CASES.len(),
        corpus::X,
        corpus::Y
    );
    println!("A case passes when the engine gives tinyexpr's value (1e-12) or, where tinyexpr");
    println!("rejects the input, also rejects it.\n");
    let xy = [corpus::X, corpus::Y];
    let vars = ["x", "y"];
    type Try = Box<dyn Fn(&str) -> Result<f64, String>>;
    let engines: Vec<(&str, Try)> = vec![
        (
            "hand-written",
            Box::new(move |s| {
                handrolled::parse(s, &vars)
                    .map(|e| e.eval(&xy))
                    .map_err(|e| e.to_string())
            }),
        ),
        // Errors at evaluation time (unknown names, bad types) count as rejections.
        (
            "exmex 0.21",
            Box::new(move |s| Exmex::new(s, &vars)?.try_eval(&xy)),
        ),
        (
            "evalexpr 11.3 (shims)",
            Box::new(move |s| Evalexpr::new(s, &vars)?.try_eval(&xy)),
        ),
        (
            "fasteval 0.2 (shims)",
            Box::new(move |s| Fasteval::new(s, &vars)?.try_eval(&xy)),
        ),
    ];
    println!("| Engine | Passed | Failing cases (engine's result) |");
    println!("|---|---:|---|");
    for (name, run) in &engines {
        let mut failures = Vec::new();
        for (src, expected) in corpus::CASES {
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(src)))
                .unwrap_or_else(|_| Err("panicked".into()));
            let pass = match (expected, &got) {
                (Ok(e), Ok(g)) => {
                    (e.is_nan() && g.is_nan())
                        || e == g
                        || (e - g).abs() <= 1e-12 * e.abs().max(1.0)
                }
                (Err(_), Err(_)) => true,
                _ => false,
            };
            if !pass {
                let shown = match &got {
                    Ok(v) => format!("{v}"),
                    Err(_) => "error".to_owned(),
                };
                failures.push(format!("`{src}` → {shown}"));
            }
        }
        println!(
            "| {name} | {}/{} | {} |",
            corpus::CASES.len() - failures.len(),
            corpus::CASES.len(),
            failures.join(", ")
        );
    }

    println!("\n## Error messages\n");
    println!("| Engine | `2+` | `foo(x)` |");
    println!("|---|---|---|");
    for (name, run) in &engines {
        let msg = |s: &str| match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(s)))
        {
            Ok(Err(e)) => e.replace('|', "\\|").replace('\n', " "),
            Ok(Ok(v)) => format!("accepted: {v}"),
            Err(_) => "panicked".to_owned(),
        };
        println!("| {name} | {} | {} |", msg("2+"), msg("foo(x)"));
    }
}
