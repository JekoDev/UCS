//! Symbol roles from the target-specific typed program, in LSP delta format.
use std::collections::HashMap;
use crate::{SourceUnit, semantic::{SymbolId, TypedProgram, TypedExpression, TypedExpressionKind as E,
    TypedStatement, TypedStatementKind as S}};

pub const TYPES: [&str; 3] = ["function", "parameter", "variable"];
pub const MODIFIERS: [&str; 4] = ["declaration", "readonly", "modification", "defaultLibrary"];
const FUNCTION: u32 = 0;
const PARAMETER: u32 = 1;
const VARIABLE: u32 = 2;
const DECL: u32 = 1;
const READONLY: u32 = 2;
const WRITE: u32 = 4;
const LIBRARY: u32 = 8;

#[derive(Default)]
struct Symbols {
    bindings: HashMap<SymbolId, (u32, u32)>,
    tokens: Vec<(usize, usize, u32, u32)>,
}

impl Symbols {
    fn bind(&mut self, id: SymbolId, start: usize, name: &str, kind: u32, flags: u32) {
        self.bindings.insert(id, (kind, flags));
        self.tokens.push((start, name.len(), kind, flags | DECL));
    }

    fn expression(&mut self, expr: &TypedExpression) {
        let start = expr.span.start.offset;
        match &expr.kind {
            E::Name { name, symbol } => {
                if let Some(&(kind, flags)) = self.bindings.get(symbol) {
                    self.tokens.push((start, name.len(), kind, flags));
                }
            }
            E::Call { name, arguments } => {
                let flags = if crate::semantic::is_builtin(name) { LIBRARY } else { 0 };
                self.tokens.push((start, name.len(), FUNCTION, flags));
                for arg in arguments { self.expression(arg); }
            }
            E::Field { object, .. } => self.expression(object),
            E::Construct(items) | E::Array(items) => for item in items { self.expression(item); },
            E::Index { array, index } => { self.expression(array); self.expression(index); }
            E::Binary { left, right, .. } => { self.expression(left); self.expression(right); }
            E::Group(inner) | E::Unary { operand: inner, .. } => self.expression(inner),
            E::Integer(_) | E::Float(_) | E::Bool(_) | E::String(_) => {}
        }
    }

    fn block(&mut self, body: &[TypedStatement]) {
        for stmt in body {
            match &stmt.kind {
                S::Let { id, name, name_span, mutable, initializer, .. } => {
                    self.bind(*id, name_span.start.offset, name, VARIABLE, if *mutable { 0 } else { READONLY });
                    self.expression(initializer);
                }
                S::Assignment { name, value, .. } => {
                    self.tokens.push((stmt.span.start.offset, name.len(), VARIABLE, WRITE));
                    self.expression(value);
                }
                S::For { id, name, name_span, iterable, body, .. } => {
                    self.bind(*id, name_span.start.offset, name, VARIABLE, READONLY);
                    self.expression(iterable);
                    self.block(body);
                }
                S::While { condition, body } => { self.expression(condition); self.block(body); }
                S::If { condition, then_branch, else_branch } => {
                    self.expression(condition);
                    self.block(then_branch);
                    if let Some(other) = else_branch { self.block(other); }
                }
                S::Call(expr) | S::Return(Some(expr)) => self.expression(expr),
                S::Break | S::Continue | S::Return(None) => {}
            }
        }
    }
}

pub fn encode(program: &TypedProgram, sources: &[SourceUnit], path: &str) -> Vec<u32> {
    let mut base = 0;
    for source in sources {
        if source.path != path { base += source.source.len() + 1; continue; }
        let mut symbols = Symbols::default();
        for function in program.functions.iter().filter(|f| f.source_path.as_deref() == Some(path)) {
            symbols.tokens.push((function.name_span.start.offset, function.name.len(), FUNCTION, DECL));
            for param in &function.parameters {
                symbols.bind(param.id, param.span.start.offset, &param.name, PARAMETER, READONLY);
            }
            symbols.block(&function.body);
        }
        let mut data = Vec::with_capacity(symbols.tokens.len() * 5);
        let mut previous = 0;
        for (start, bytes, kind, flags) in symbols.tokens {
            let Some(offset) = start.checked_sub(base) else { continue };
            let Some(gap) = source.source.get(previous..offset) else { continue };
            let Some(name) = source.source.get(offset..offset + bytes) else { continue };
            let lines = gap.bytes().filter(|b| *b == b'\n').count();
            let column = gap.rsplit('\n').next().unwrap_or("").encode_utf16().count();
            data.extend([lines as u32, column as u32, name.encode_utf16().count() as u32, kind, flags]);
            previous = offset;
        }
        return data;
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Target, analyze_sources};

    #[test]
    fn shadowed_parameter_and_assignment_are_resolved_by_symbol() {
        let text = "fn f(x: Int) { if (true) { var x = x; x = x + 1; } print(x); } fn main() { f(2); }";
        let units = [SourceUnit { path: "main.uc".into(), source: text.into() }];
        let (program, diagnostics) = analyze_sources(&units, false, Target::Python);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let stream = encode(&program.unwrap(), &units, "main.uc");
        let mut start = 0;
        let names = stream.chunks_exact(5).map(|token| {
            start += token[1] as usize;
            (&text[start..start + token[2] as usize], token[3], token[4])
        }).collect::<Vec<_>>();
        assert_eq!(names, [
            ("f",0,1), ("x",1,3), ("x",2,1), ("x",1,2), ("x",2,4), ("x",2,0),
            ("print",0,8), ("x",1,2), ("main",0,1), ("f",0,0),
        ]);
    }

    #[test]
    fn only_selected_target_declarations_are_encoded() {
        let units = [SourceUnit {path:"main.uc".into(), source:
            "@target(python) fn main() {}\n@target(rust) fn main() {}".into()}];
        for (target, line, column) in [(Target::Python, 0, 19), (Target::Rust, 1, 17)] {
            let program = analyze_sources(&units, false, target).0.unwrap();
            assert_eq!(encode(&program, &units, "main.uc"), [line,column,4,0,1]);
        }
    }
}
