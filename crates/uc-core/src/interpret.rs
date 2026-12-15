//! Direct execution of checked UC. No generated source, child process or adapter.
use crate::{
    TestSuite,
    ast::{BinaryOperator as Op, UnaryOperator},
    diagnostic::Span,
    semantic::{
        SymbolId, TypedExpression as Expr, TypedExpressionKind as E, TypedFunction,
        TypedStatement as Stmt, TypedStatementKind as S,
    },
};
use std::{collections::HashMap, io::Write, rc::Rc};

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

/// Read-only state of one active UC call. Bindings follow lexical scopes.
pub struct DebugFrame {
    pub name: String,
    pub span: Span,
    models: Rc<[crate::ast::Model]>,
    locals: Vec<(SymbolId, String, Value, crate::ast::Type)>,
}

pub enum DebugScalar<'a> {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(&'a str),
}

impl DebugFrame {
    /// Evaluate one expression against immutable, full values, independently of program fuel.
    pub fn watch(&self, source: &str) -> std::result::Result<String, String> {
        if source.len() > 512 {
            return Err("Watch exceeds 512 bytes".into());
        }
        let (tokens, errors) = crate::lexer::lex(source);
        if !errors.is_empty() || tokens.len() > 97 {
            return Err("Invalid or overly complex watch".into());
        }
        let expr = crate::parser::watch_expression(&tokens).ok_or("Expected one UC expression")?;
        let typed = crate::semantic::check_watch(
            &expr,
            &self.models,
            self.locals
                .iter()
                .map(|(id, name, _, ty)| (name.clone(), *id, ty.clone())),
        )?;
        let frame = self
            .locals
            .iter()
            .map(|(id, _, v, _)| (*id, v.clone()))
            .collect();
        Machine {
            trace: None,
            functions: HashMap::new(),
            out: &mut std::io::sink(),
            steps: 10000,
            allocation: 256 * 1024,
            interrupt: &|| None,
        }
        .eval(&typed, &frame, 0)
        .map(|v| v.preview(0))
        .map_err(|(_, reason)| reason)
    }

    /// Innermost binding first. Strings and collection previews are bounded.
    pub fn bindings(&self) -> impl Iterator<Item = (&str, String)> {
        self.locals
            .iter()
            .rev()
            .map(|(_, name, v, _)| (name.as_str(), v.preview(0)))
    }
    pub fn scalar(&self, name: &str) -> Option<DebugScalar<'_>> {
        let (_, _, value, _) = self
            .locals
            .iter()
            .rev()
            .find(|(_, key, _, _)| key == name)?;
        match value {
            Text(s) => Some(DebugScalar::Text(s)),
            Int(n) => Some(DebugScalar::Int(*n)),
            Float(n) => Some(DebugScalar::Float(*n)),
            Bool(v) => Some(DebugScalar::Bool(*v)),
            Items(_) | Unit => None,
        }
    }
}

impl Value {
    fn preview(&self, depth: usize) -> String {
        match self {
            Int(v) => v.to_string(),
            Float(v) => crate::format_float_literal(*v).unwrap(),
            Bool(v) => v.to_string(),
            Text(v) => {
                let mut text: String = v.chars().take(80).collect();
                if text.len() < v.len() {
                    text.push('…');
                }
                format!("{text:?}")
            }
            Items(values) if depth > 0 => format!("[… {}]", values.len()),
            Items(values) => {
                let mut parts = values
                    .iter()
                    .take(5)
                    .map(|v| v.preview(depth + 1))
                    .collect::<Vec<_>>();
                if values.len() > 5 {
                    parts.push("…".to_owned());
                }
                format!("[{}]", parts.join(", "))
            }
            Unit => "Unit".to_owned(),
        }
    }
}

pub type DebugHook<'a> = dyn FnMut(&[DebugFrame], Option<&str>) -> bool + 'a;

struct Trace<'a> {
    models: Rc<[crate::ast::Model]>,
    stack: Vec<DebugFrame>,
    hook: &'a mut DebugHook<'a>,
}

impl Trace<'_> {
    fn current(&mut self) -> &mut DebugFrame {
        self.stack.last_mut().unwrap()
    }
    fn visit(&mut self, span: Span) -> Result<()> {
        self.current().span = span;
        if !(self.hook)(&self.stack, None) {
            return Err((span, "Cancelled".into()));
        }
        Ok(())
    }
}

struct Machine<'a> {
    trace: Option<Trace<'a>>,
    functions: HashMap<&'a str, &'a TypedFunction>,
    out: &'a mut dyn Write,
    steps: u64,
    allocation: usize,
    interrupt: &'a dyn Fn() -> Option<&'static str>,
}

/// Evaluate an already checked program. Callers provide output and a cooperative
/// interruption check. Use a worker with 32 MiB of stack for nested evaluations.
pub fn interpret(
    suite: &TestSuite,
    test: Option<&str>,
    steps: u64,
    out: &mut dyn Write,
    interrupt: &dyn Fn() -> Option<&'static str>,
) -> std::result::Result<(), (Span, String)> {
    interpret_observed(suite, test, steps, out, interrupt, None)
}

pub fn interpret_observed<'a>(
    suite: &'a TestSuite,
    test: Option<&str>,
    steps: u64,
    out: &'a mut dyn Write,
    interrupt: &'a dyn Fn() -> Option<&'static str>,
    hook: Option<&'a mut DebugHook<'a>>,
) -> std::result::Result<(), (Span, String)> {
    let functions: HashMap<_, _> = suite
        .program()
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    let main = functions["main"].name_span;
    if test.is_some_and(|name| !suite.cases().iter().any(|case| case.name == name)) {
        return Err((main, "unknown @test function for selected target".into()));
    }
    for f in &suite.program().functions {
        if let Some(span) = f.database_calls.first() {
            return Err((
                *span,
                "direct execution does not provide a database adapter".into(),
            ));
        }
    }
    let entry = test.unwrap_or("main");
    let start = functions[entry].name_span;
    let mut machine = Machine {
        trace: hook.map(|hook| Trace {
            models: suite.program().models.clone().into(),
            stack: Vec::new(),
            hook,
        }),
        functions,
        out,
        steps,
        allocation: 128 * 1024 * 1024,
        interrupt,
    };
    if let Err((span, reason)) = machine.call(entry, vec![], start, 0) {
        if let Some(trace) = &mut machine.trace {
            if !trace.stack.is_empty() && reason != "Cancelled" {
                trace.current().span = span;
                (trace.hook)(&trace.stack, Some(&reason));
            }
        }
        return Err((span, reason));
    }
    machine.out.flush().map_err(|e| (start, e.to_string()))
}

impl Machine<'_> {
    fn tick(&mut self, span: Span, depth: usize) -> Result<()> {
        if let Some(reason) = (self.interrupt)() {
            return Err((span, reason.into()));
        }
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
                    Float(f) => crate::format_float_literal(*f).unwrap(),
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
                if let Some(trace) = &mut self.trace {
                    trace.stack.push(DebugFrame {
                        models: trace.models.clone(),
                        name: name.to_owned(),
                        span: function.name_span,
                        locals: function
                            .parameters
                            .iter()
                            .zip(&values)
                            .map(|(p, v)| (p.id, p.name.clone(), v.clone(), p.ty.clone()))
                            .collect(),
                    });
                }
                let mut frame = function
                    .parameters
                    .iter()
                    .map(|p| p.id)
                    .zip(values)
                    .collect();
                let flow = self.block(&function.body, &mut frame, depth + 1)?;
                if let Some(trace) = &mut self.trace {
                    trace.stack.pop();
                }
                match flow {
                    Flow::Return(v) => Ok(v),
                    _ => Ok(Unit),
                }
            }
        }
    }

    fn block(&mut self, body: &[Stmt], frame: &mut Frame, depth: usize) -> Result<Flow> {
        if self.trace.is_none() {
            return self.statements(body, frame, depth);
        }
        let start = self.trace.as_mut().unwrap().current().locals.len();
        let flow = self.statements(body, frame, depth)?;
        self.trace
            .as_mut()
            .unwrap()
            .current()
            .locals
            .truncate(start);
        Ok(flow)
    }

    fn statements(&mut self, body: &[Stmt], frame: &mut Frame, depth: usize) -> Result<Flow> {
        for stmt in body {
            self.tick(stmt.span, depth)?;
            if let Some(trace) = &mut self.trace {
                trace.visit(stmt.span)?;
            }
            match &stmt.kind {
                S::Let {
                    id,
                    initializer: value,
                    ..
                }
                | S::Assignment { id, value, .. } => {
                    let v = self.eval(value, frame, depth + 1)?;
                    if let Some(trace) = &mut self.trace {
                        let locals = &mut trace.current().locals;
                        if let S::Let { name, ty, .. } = &stmt.kind {
                            locals.push((*id, name.clone(), v.clone(), ty.clone()));
                        } else if let Some(local) = locals
                            .iter_mut()
                            .rev()
                            .find(|(symbol, _, _, _)| symbol == id)
                        {
                            local.2 = v.clone();
                        }
                    }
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
                            _ => {
                                if let Some(trace) = &mut self.trace {
                                    trace.visit(stmt.span)?;
                                }
                            }
                        }
                    }
                }
                S::For {
                    ty,
                    id,
                    name,
                    iterable,
                    body,
                    ..
                } => {
                    let v = self.eval(iterable, frame, depth + 1)?;
                    let iter: Box<dyn Iterator<Item = Value> + '_> = match &v {
                        Items(a) => Box::new(a.iter().cloned()),
                        Text(s) => Box::new(s.chars().map(|c| Text(c.to_string().into()))),
                        _ => unreachable!("checked iterable"),
                    };
                    for item in iter {
                        self.tick(stmt.span, depth)?;
                        if let Some(trace) = &mut self.trace {
                            trace.current().locals.push((
                                *id,
                                name.clone(),
                                item.clone(),
                                ty.clone(),
                            ));
                        }
                        frame.insert(*id, item);
                        let flow = self.block(body, frame, depth + 1)?;
                        if let Some(trace) = &mut self.trace {
                            trace.current().locals.pop();
                        }
                        match flow {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SourceUnit, Target};

    #[test]
    fn watches_use_full_values_and_reject_effects() {
        let units = [SourceUnit {
            path: "main.uc".into(),
            source: r#"model Entry { label: String }
fn main() {
 let a = Entry("first");
 let entries = [a,a,a,a,a,a,a,a,a,a,a,a,a,a,a,a,a,Entry("A🌱")];
 print("ok");
}"#
            .into(),
        }];
        let (suite, issues) = TestSuite::discover(&units, false, Target::Rust);
        let suite = suite.unwrap_or_else(|| panic!("{issues:?}"));
        let mut checked = false;
        let mut out = Vec::new();
        interpret_observed(
            &suite,
            None,
            1000,
            &mut out,
            &|| None,
            Some(&mut |stack, _| {
                let top = stack.last().unwrap();
                if suite.location(top.span).1.start.line == 5 {
                    checked = true;
                    assert_eq!(
                        top.watch("entries[length(entries)-1].label[1]").unwrap(),
                        "\"🌱\""
                    );
                    assert_eq!(
                        top.watch("length(entries) > 10 && entries[0] == a")
                            .unwrap(),
                        "true"
                    );
                    for invalid in [
                        "entries[18]",
                        "entries[true]",
                        "a.id",
                        "1 + true",
                        "a; print(2)",
                        "true || main()",
                        "length(print(2))",
                        "Entry(1)",
                        "1 / 0",
                        "arrayAppend(entries,a)",
                        &"1+".repeat(50),
                        &"a".repeat(513),
                    ] {
                        assert!(top.watch(invalid).is_err(), "{invalid}");
                    }
                }
                true
            }),
        )
        .unwrap();
        assert!(checked);
        assert_eq!(out, b"ok\n");
    }

    #[test]
    fn lexical_bindings_and_exception_stack_survive_nested_calls() {
        let units = [SourceUnit {
            path: "main.uc".into(),
            source: r#"fn helper(n: Int) { assert(false, "stop"); }
fn main() {
    var count = 0;
    for item in [7] {
        let temp = item;
        count = temp;
        print(count);
    }
    helper(count);
}"#
            .into(),
        }];
        let (suite, issues) = TestSuite::discover(&units, false, Target::JavaScript);
        let suite = suite.unwrap_or_else(|| panic!("{issues:?}"));
        let mut stops = Vec::new();
        let mut out = Vec::new();
        let result = interpret_observed(
            &suite,
            None,
            1000,
            &mut out,
            &|| None,
            Some(&mut |stack, error| {
                let top = stack.last().unwrap();
                let line = suite.location(top.span).1.start.line;
                if line == 6 {
                    assert_eq!(top.watch("item + temp").unwrap(), "14");
                    assert!(matches!(top.scalar("temp"), Some(DebugScalar::Int(7))));
                    assert!(matches!(top.scalar("item"), Some(DebugScalar::Int(7))));
                }
                if line == 9 {
                    assert!(top.watch("item").is_err());
                    assert!(top.scalar("temp").is_none() && top.scalar("item").is_none());
                }
                if error.is_some() {
                    assert_eq!(stack.len(), 2);
                    assert_eq!(top.name, "helper");
                    assert!(matches!(top.scalar("n"), Some(DebugScalar::Int(7))));
                    assert!(matches!(
                        stack[0].scalar("count"),
                        Some(DebugScalar::Int(7))
                    ));
                }
                stops.push((line, error.is_some()));
                true
            }),
        );
        assert!(result.unwrap_err().1.contains("UC assertion failed"));
        assert_eq!(out, b"7\n");
        assert_eq!(
            stops,
            [
                (3, false),
                (4, false),
                (5, false),
                (6, false),
                (7, false),
                (9, false),
                (1, false),
                (1, true)
            ]
        );
    }

    #[test]
    fn observer_can_stop_before_output_and_revisit_loop_conditions() {
        let units = [SourceUnit {
            path: "a.uc".into(),
            source: "fn main() { while (true) {} }".into(),
        }];
        let suite = TestSuite::discover(&units, false, Target::Rust).0.unwrap();
        let mut count = 0;
        let result = interpret_observed(
            &suite,
            None,
            100,
            &mut Vec::new(),
            &|| None,
            Some(&mut |_, _| {
                count += 1;
                count < 3
            }),
        );
        assert_eq!(result.unwrap_err().1, "Cancelled");
        assert_eq!(count, 3);
    }
}
