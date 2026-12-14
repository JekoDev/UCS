use std::collections::{BTreeSet, HashMap};

use crate::semantic::{TypedExpression, TypedExpressionKind, TypedFunction, TypedProgram, TypedStatement, TypedStatementKind};

pub(crate) fn function_dependencies(program: &TypedProgram) -> Vec<Vec<usize>> {
    let mut edges = call_graph(program);
    for (caller, callees) in edges.iter_mut().enumerate() {
        callees.retain(|&callee| callee != caller);
    }
    edges
}

/// Indices into the selected target's typed functions, including self calls.
pub fn call_graph(program: &TypedProgram) -> Vec<Vec<usize>> {
    let functions_by_name: HashMap<&str, usize> = program
        .functions
        .iter()
        .enumerate()
        .map(|(index, function)| (function.name.as_str(), index))
        .collect();
    let mut dependencies = vec![Vec::new(); program.functions.len()];
    for (index, function) in program.functions.iter().enumerate() {
        let mut calls = BTreeSet::new();
        for statement in &function.body {
            collect_statement_calls(statement, &mut calls);
        }
        for name in calls {
            if let Some(dependency) = functions_by_name.get(name.as_str()) {
                dependencies[index].push(*dependency);
            }
        }
        dependencies[index].sort_unstable();
        dependencies[index].dedup();
    }
    dependencies
}

pub(crate) fn find_dependency_cycle(
    functions: &[TypedFunction],
    dependencies: &[Vec<usize>],
) -> Option<Vec<String>> {
    fn visit(
        index: usize,
        functions: &[TypedFunction],
        dependencies: &[Vec<usize>],
        states: &mut [u8],
        stack: &mut Vec<usize>,
    ) -> Option<Vec<String>> {
        states[index] = 1;
        stack.push(index);
        for dependency in &dependencies[index] {
            if states[*dependency] == 1 {
                let start = stack.iter().position(|member| member == dependency).unwrap_or(0);
                let mut cycle: Vec<_> = stack[start..]
                    .iter()
                    .map(|member| functions[*member].name.clone())
                    .collect();
                cycle.push(functions[*dependency].name.clone());
                return Some(cycle);
            }
            if states[*dependency] == 0 {
                if let Some(cycle) = visit(*dependency, functions, dependencies, states, stack) {
                    return Some(cycle);
                }
            }
        }
        stack.pop();
        states[index] = 2;
        None
    }

    let mut states = vec![0; functions.len()];
    let mut stack = Vec::new();
    for index in 0..functions.len() {
        if states[index] == 0 {
            if let Some(cycle) = visit(index, functions, dependencies, &mut states, &mut stack) {
                return Some(cycle);
            }
        }
    }
    None
}

fn collect_statement_calls(statement: &TypedStatement, calls: &mut BTreeSet<String>) {
    match &statement.kind {
        TypedStatementKind::Let { initializer, .. } => collect_expression_calls(initializer, calls),
        TypedStatementKind::Assignment { value, .. } => collect_expression_calls(value, calls),
        TypedStatementKind::Return(value) => {
            if let Some(value) = value {
                collect_expression_calls(value, calls);
            }
        }
        TypedStatementKind::Break | TypedStatementKind::Continue => {}
        TypedStatementKind::If { condition, then_branch, else_branch } => {
            collect_expression_calls(condition, calls);
            for statement in then_branch {
                collect_statement_calls(statement, calls);
            }
            if let Some(else_branch) = else_branch {
                for statement in else_branch {
                    collect_statement_calls(statement, calls);
                }
            }
        }
        TypedStatementKind::While { condition, body } => {
            collect_expression_calls(condition, calls);
            for statement in body {
                collect_statement_calls(statement, calls);
            }
        }
        TypedStatementKind::For { iterable, body, .. } => {
            collect_expression_calls(iterable, calls);
            for statement in body {
                collect_statement_calls(statement, calls);
            }
        }
        TypedStatementKind::Call(expression) => collect_expression_calls(expression, calls),
    }
}

fn collect_expression_calls(expression: &TypedExpression, calls: &mut BTreeSet<String>) {
    match &expression.kind {
        TypedExpressionKind::Call { name, arguments } => {
            if !crate::semantic::is_builtin(name) {
                calls.insert(name.clone());
            }
            for argument in arguments {
                collect_expression_calls(argument, calls);
            }
        }
        TypedExpressionKind::Field { object, .. } => collect_expression_calls(object, calls),
        TypedExpressionKind::Construct(elements) | TypedExpressionKind::Array(elements) => {
            for element in elements {
                collect_expression_calls(element, calls);
            }
        }
        TypedExpressionKind::Index { array, index } => {
            collect_expression_calls(array, calls);
            collect_expression_calls(index, calls);
        }
        TypedExpressionKind::Group(inner) => collect_expression_calls(inner, calls),
        TypedExpressionKind::Unary { operand, .. } => collect_expression_calls(operand, calls),
        TypedExpressionKind::Binary { left, right, .. } => {
            collect_expression_calls(left, calls);
            collect_expression_calls(right, calls);
        }
        TypedExpressionKind::Integer(_)
        | TypedExpressionKind::Float(_)
        | TypedExpressionKind::String(_)
        | TypedExpressionKind::Bool(_)
        | TypedExpressionKind::Name { .. } => {}
    }
}
