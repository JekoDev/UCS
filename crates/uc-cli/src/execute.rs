//! Direct execution of checked UC. No generated source, child process or adapter.
use std::{collections::HashMap, io::Write, rc::Rc};
use uc_core::{
    TestSuite,
    ast::{BinaryOperator as Op, UnaryOperator},
    diagnostic::Span,
    semantic::{
        SymbolId, TypedExpression as Expr, TypedExpressionKind as E, TypedFunction,
        TypedStatement as Stmt, TypedStatementKind as S,
    },
};

#[derive(Clone)]
enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(Rc<str>),
    Items(Rc<[Value]>),
    Unit,
}
use Value::*;

enum Flow {
    Next,
    Break,
    Continue,
    Return(Value),
}
type Frame = HashMap<SymbolId, Value>;
type Result<T> = std::result::Result<T, (Span, String)>;

struct Machine<'a> {
    functions: HashMap<&'a str, &'a TypedFunction>,
    out: &'a mut dyn Write,
    steps: u64,
    allocation: usize,
}

pub fn execute(
    suite: &TestSuite,
    test: Option<&str>,
    steps: u64,
) -> std::result::Result<i32, String> {
    if test.is_some_and(|name| !suite.cases().iter().any(|case| case.name == name)) {
        return Err("unknown @test function for selected target".into());
    }
    let entry = test.unwrap_or("main");
    let functions: HashMap<_, _> = suite
        .program()
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    let start = functions
        .get(entry)
        .ok_or("missing UC entry point")?
        .name_span;
    for f in &suite.program().functions {
        if let Some(span) = f.database_calls.first() {
            return report(
                suite,
                *span,
                "direct execution does not provide a database adapter",
            );
        }
    }
    let stdout = std::io::stdout();
    let mut machine = Machine {
        functions,
        out: &mut stdout.lock(),
        steps,
        allocation: 128 * 1024 * 1024,
    };
    match machine.call(entry, vec![], start, 0) {
        Ok(_) => {
            machine.out.flush().map_err(|e| e.to_string())?;
            Ok(0)
        }
        Err((span, message)) => report(suite, span, &message),
    }
}

fn report(suite: &TestSuite, span: Span, message: &str) -> std::result::Result<i32, String> {
    let (path, span) = suite.location(span);
    eprintln!(
        "{}:{}:{}: UC runtime error: {}",
        path, span.start.line, span.start.column, message
    );
    Ok(1)
}

impl Machine<'_> {
    fn tick(&mut self, span: Span, depth: usize) -> Result<()> {
        if depth > 256 {
            return Err((span, "evaluation depth limit exceeded".into()));
        }
        self.steps = self
            .steps
            .checked_sub(1)
            .ok_or_else(|| (span, "step limit exceeded".into()))?;
        Ok(())
    }

    fn reserve(&mut self, count: usize, span: Span) -> Result<()> {
        self.allocation = self
            .allocation
            .checked_sub(count)
            .ok_or_else(|| (span, "allocation limit exceeded".into()))?;
        Ok(())
    }

    fn call(&mut self, name: &str, values: Vec<Value>, span: Span, depth: usize) -> Result<Value> {
        self.tick(span, depth)?;
        match (name, values.as_slice()) {
            ("print", [v]) => {
                let s = match v {
                    Text(s) => s.to_string(),
                    Int(i) => i.to_string(),
                    Bool(b) => b.to_string(),
                    Float(f) => uc_core::format_float_literal(*f).unwrap(),
                    _ => unreachable!("checked print"),
                };
                self.reserve(s.len() + 1, span)?;
                writeln!(self.out, "{s}").map_err(|e| (span, e.to_string()))?;
                Ok(Unit)
            }
            ("length", [Text(s)]) => Ok(Int(s.chars().count() as i64)),
            ("length", [Items(a)]) => Ok(Int(a.len() as i64)),
            ("arrayAppend", [Items(a), v]) => {
                self.reserve((a.len() + 1) * size_of::<Value>(), span)?;
                let mut next = Vec::with_capacity(a.len() + 1);
                next.extend_from_slice(a);
                next.push(v.clone());
                Ok(Items(next.into()))
            }
            ("assert", [Bool(true), ..]) => Ok(Unit),
            ("assert", [Bool(false)]) => Err((span, "UC assertion failed".into())),
            ("assert", [Bool(false), Text(s)]) => Err((span, format!("UC assertion failed: {s}"))),
            _ => {
                let function = self.functions[name];
                let mut frame = function
                    .parameters
                    .iter()
                    .map(|p| p.id)
                    .zip(values)
                    .collect();
                match self.block(&function.body, &mut frame, depth + 1)? {
                    Flow::Return(v) => Ok(v),
                    _ => Ok(Unit),
                }
            }
        }
    }

    fn block(&mut self, body: &[Stmt], frame: &mut Frame, depth: usize) -> Result<Flow> {
        for stmt in body {
            self.tick(stmt.span, depth)?;
            match &stmt.kind {
                S::Let {
                    id,
                    initializer: value,
                    ..
                }
                | S::Assignment { id, value, .. } => {
                    let v = self.eval(value, frame, depth + 1)?;
                    frame.insert(*id, v);
                }
                S::Call(e) => {
                    self.eval(e, frame, depth + 1)?;
                }
                S::Return(e) => {
                    return Ok(Flow::Return(match e {
                        Some(e) => self.eval(e, frame, depth + 1)?,
                        None => Unit,
                    }));
                }
                S::Break => return Ok(Flow::Break),
                S::Continue => return Ok(Flow::Continue),
                S::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    let branch = if matches!(self.eval(condition, frame, depth + 1)?, Bool(true)) {
                        then_branch.as_slice()
                    } else {
                        else_branch.as_deref().unwrap_or_default()
                    };
                    match self.block(branch, frame, depth + 1)? {
                        Flow::Next => (),
                        other => return Ok(other),
                    }
                }
                S::While { condition, body } => {
                    while matches!(self.eval(condition, frame, depth + 1)?, Bool(true)) {
                        match self.block(body, frame, depth + 1)? {
                            Flow::Break => break,
                            ret @ Flow::Return(_) => return Ok(ret),
                            _ => (),
                        }
                    }
                }
                S::For {
                    id, iterable, body, ..
                } => {
                    let v = self.eval(iterable, frame, depth + 1)?;
                    let iter: Box<dyn Iterator<Item = Value> + '_> = match &v {
                        Items(a) => Box::new(a.iter().cloned()),
                        Text(s) => Box::new(s.chars().map(|c| Text(c.to_string().into()))),
                        _ => unreachable!("checked iterable"),
                    };
                    for item in iter {
                        self.tick(stmt.span, depth)?;
                        frame.insert(*id, item);
                        match self.block(body, frame, depth + 1)? {
                            Flow::Break => break,
                            ret @ Flow::Return(_) => return Ok(ret),
                            _ => (),
                        }
                    }
                }
            }
        }
        Ok(Flow::Next)
    }

    fn eval(&mut self, e: &Expr, frame: &Frame, depth: usize) -> Result<Value> {
        let span = e.span;
        self.tick(span, depth)?;
        let d = depth + 1;
        Ok(match &e.kind {
            E::Integer(n) => Int(*n),
            E::Float(bits) => Float(f64::from_bits(*bits)),
            E::Bool(b) => Bool(*b),
            E::String(s) => {
                self.reserve(s.len(), span)?;
                Text(s.as_str().into())
            }
            E::Name { symbol, .. } => frame[symbol].clone(),
            E::Group(inner) => self.eval(inner, frame, d)?,
            E::Array(args)
            | E::Construct(args)
            | E::Call {
                arguments: args, ..
            } => {
                self.reserve(args.len() * size_of::<Value>(), span)?;
                let values = args
                    .iter()
                    .map(|a| self.eval(a, frame, d))
                    .collect::<Result<Vec<_>>>()?;
                if let E::Call { name, .. } = &e.kind {
                    self.call(name, values, span, d)?
                } else {
                    Items(values.into())
                }
            }
            E::Field { object, index } => {
                let Items(record) = self.eval(object, frame, d)? else {
                    unreachable!("checked model")
                };
                record[*index].clone()
            }
            E::Index { array, index } => {
                let value = self.eval(array, frame, d)?;
                let Int(i) = self.eval(index, frame, d)? else {
                    unreachable!("checked index")
                };
                let idx = usize::try_from(i).ok();
                idx.and_then(|n| match value {
                    Items(a) => a.get(n).cloned(),
                    Text(s) => s.chars().nth(n).map(|c| Text(c.to_string().into())),
                    _ => None,
                })
                .ok_or_else(|| (span, "UC index out of bounds".into()))?
            }
            E::Unary { op, operand } => match (op, self.eval(operand, frame, d)?) {
                (UnaryOperator::Not, Bool(b)) => Bool(!b),
                (UnaryOperator::Negate, Int(i)) => Int(i
                    .checked_neg()
                    .ok_or_else(|| (span, "UC Int overflow".into()))?),
                (UnaryOperator::Negate, Float(f)) => Float(-f),
                _ => unreachable!("checked unary"),
            },
            E::Binary { left, op, right } => {
                let a = self.eval(left, frame, d)?;
                if matches!((op, &a), (Op::And, Bool(false)) | (Op::Or, Bool(true))) {
                    return Ok(a);
                }
                let b = self.eval(right, frame, d)?;
                self.binary(*op, a, b, span)?
            }
        })
    }

    // Structural comparisons must also consume fuel. A small model graph can
    // represent exponentially many repeated subtrees through shared values.
    fn equal(&mut self, a: &Value, b: &Value, span: Span, depth: usize) -> Result<bool> {
        self.tick(span, depth)?;
        Ok(match (a, b) {
            (Items(x), Items(y)) => {
                if Rc::ptr_eq(x, y) {
                    return Ok(true);
                }
                if x.len() != y.len() {
                    return Ok(false);
                }
                for (left, right) in x.iter().zip(y.iter()) {
                    if !self.equal(left, right, span, depth + 1)? {
                        return Ok(false);
                    }
                }
                true
            }
            (Int(x), Int(y)) => x == y,
            (Float(x), Float(y)) => x == y,
            (Bool(x), Bool(y)) => x == y,
            (Text(x), Text(y)) => x == y,
            _ => unreachable!("checked equality"),
        })
    }

    fn binary(&mut self, op: Op, a: Value, b: Value, span: Span) -> Result<Value> {
        use Op::*;
        if matches!(op, Equal | NotEqual) {
            return Ok(Bool(self.equal(&a, &b, span, 0)? == (op == Equal)));
        }
        if matches!(op, And | Or) {
            return Ok(b);
        }
        match (a, b) {
            (Text(x), Text(y)) => {
                self.reserve(x.len() + y.len(), span)?;
                Ok(Text(format!("{x}{y}").into()))
            }
            (Int(x), Int(y)) => {
                let n = match op {
                    Add => x.checked_add(y),
                    Subtract => x.checked_sub(y),
                    Multiply => x.checked_mul(y),
                    Divide => x.checked_div(y),
                    Remainder => x.checked_rem(y),
                    _ => return Ok(compare(op, x, y)),
                };
                n.map(Int).ok_or_else(|| {
                    (
                        span,
                        match op {
                            Divide => "UC invalid division",
                            Remainder => "UC invalid remainder",
                            _ => "UC Int overflow",
                        }
                        .into(),
                    )
                })
            }
            (Float(x), Float(y)) => {
                let n = match op {
                    Add => x + y,
                    Subtract => x - y,
                    Multiply => x * y,
                    Divide if y == 0.0 => return Err((span, "UC Float division by zero".into())),
                    Remainder if y == 0.0 => {
                        return Err((span, "UC Float remainder by zero".into()));
                    }
                    Divide => x / y,
                    Remainder => x % y,
                    _ => return Ok(compare(op, x, y)),
                };
                if !n.is_finite() {
                    return Err((span, "UC Float result is not finite".into()));
                }
                Ok(Float(n))
            }
            _ => unreachable!("checked operands"),
        }
    }
}

fn compare<T: PartialOrd>(op: Op, a: T, b: T) -> Value {
    Bool(match op {
        Op::Less => a < b,
        Op::LessEqual => a <= b,
        Op::Greater => a > b,
        Op::GreaterEqual => a >= b,
        _ => unreachable!("checked comparison"),
    })
}
