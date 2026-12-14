use crate::{SourceUnit, semantic::{TypedProgram, TypedStatement, TypedStatementKind as Kind}};

/// Position after the binding name, in zero-based UTF-16 document coordinates.
pub struct TypeHint {
    pub line: usize,
    pub character: usize,
    pub ty: String,
}

fn bindings(body: &[TypedStatement], offsets: &mut Vec<(usize, String)>) {
    for statement in body {
        match &statement.kind {
            Kind::Let { inferred: true, name_span, ty, .. } => offsets.push((name_span.end.offset, ty.name())),
            Kind::For { name_span, ty, body, .. } => {
                offsets.push((name_span.end.offset, ty.name()));
                bindings(body, offsets);
            }
            Kind::While { body, .. } => bindings(body, offsets),
            Kind::If { then_branch, else_branch, .. } => {
                bindings(then_branch, offsets);
                if let Some(other) = else_branch { bindings(other, offsets); }
            }
            _ => {}
        }
    }
}

/// Use the same ordered sources that produced the typed program.
pub fn type_hints(program: &TypedProgram, sources: &[SourceUnit], path: &str) -> Vec<TypeHint> {
    let mut base = 0;
    for unit in sources {
        if unit.path != path {
            base += unit.source.len() + 1;
            continue;
        }
        let mut offsets = Vec::new();
        for function in &program.functions {
            if function.source_path.as_deref() == Some(path) {
                bindings(&function.body, &mut offsets);
            }
        }
        // Walk source bytes only once, including when many names share a line.
        let (mut previous, mut line, mut character) = (0, 0, 0);
        return offsets.into_iter().filter_map(|(end, ty)| {
            let end = end.checked_sub(base)?;
            for ch in unit.source.get(previous..end)?.chars() {
                if ch == '\n' {
                    line += 1;
                    character = 0;
                } else {
                    character += ch.len_utf16();
                }
            }
            previous = end;
            Some(TypeHint { line, character, ty })
        }).collect();
    }
    Vec::new()
}
