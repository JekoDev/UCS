use std::collections::{HashMap, HashSet};

use crate::{
    ast::{self, BinaryOperator, ExpressionKind, StatementKind, Type, UnaryOperator},
    diagnostic::{Diagnostic, Position, Span},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SymbolId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedProgram { pub functions: Vec<TypedFunction>, pub models: Vec<ast::Model> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedFunction {
    pub constructors: Vec<(String, Span)>,
    pub database_calls: Vec<Span>,
    pub writes_database: bool,
    pub api_path: Option<String>,
    pub api_post: bool,
    pub is_test: bool,
    pub name_span: Span,
    pub id: SymbolId,
    pub name: String,
    pub source_path: Option<String>,
    pub exported: bool,
    pub file_path: Option<String>,
    pub file_path_span: Option<Span>,
    pub folder_path: Option<String>,
    pub folder_path_span: Option<Span>,
    pub parameters: Vec<TypedParameter>,
    pub return_type: Type,
    pub body: Vec<TypedStatement>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedParameter { pub id: SymbolId, pub name: String, pub ty: Type, pub span: Span }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedStatement { pub kind: TypedStatementKind, pub span: Span }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypedStatementKind {
    Let { id: SymbolId, name: String, name_span: Span, ty: Type, inferred: bool, mutable: bool, initializer: TypedExpression },
    Assignment { id: SymbolId, name: String, value: TypedExpression },
    Return(Option<TypedExpression>),
    Break,
    Continue,
    If { condition: TypedExpression, then_branch: Vec<TypedStatement>, else_branch: Option<Vec<TypedStatement>> },
    While { condition: TypedExpression, body: Vec<TypedStatement> },
    For { id: SymbolId, name: String, ty: Type, name_span: Span, iterable: TypedExpression, body: Vec<TypedStatement> },
    Call(TypedExpression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedExpression { pub kind: TypedExpressionKind, pub ty: Type, pub span: Span }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypedExpressionKind {
    Integer(i64),
    Float(u64),
    String(String),
    Bool(bool),
    Name { name: String, symbol: SymbolId },
    Array(Vec<TypedExpression>),
    Construct(Vec<TypedExpression>),
    Field { object: Box<TypedExpression>, index: usize },
    Index { array: Box<TypedExpression>, index: Box<TypedExpression> },
    Call { name: String, arguments: Vec<TypedExpression> },
    Group(Box<TypedExpression>),
    Unary { op: UnaryOperator, operand: Box<TypedExpression> },
    Binary { left: Box<TypedExpression>, op: BinaryOperator, right: Box<TypedExpression> },
}

pub fn is_builtin(name: &str) -> bool {
    matches!(name, "print" | "arrayAppend" | "length" | "assert" | "dbGet" | "dbPage" | "dbKeys" | "dbInsert" | "dbUpdate" | "dbDelete")
}

pub fn check(program: &ast::Program) -> (TypedProgram, Vec<Diagnostic>) { Checker::new(program).run() }

#[derive(Clone)]
struct Signature { parameters: Vec<Type>, return_type: Type }

#[derive(Clone)]
struct Binding { id: SymbolId, ty: Type, mutable: bool }

// Propagate effects backwards once, including cycles and calls nested in expressions.
fn check_route_writes(program: &mut TypedProgram, diagnostics: &mut Vec<Diagnostic>) {
    if !program.functions.iter().any(|f| f.writes_database) {
        return;
    }
    let pending = program.functions.iter().enumerate()
        .filter_map(|(i,f)| f.writes_database.then_some(i)).collect();
    visit_callers(&crate::call_graph(program), pending, |i| {
        let function = &mut program.functions[i];
        function.writes_database = true;
        if function.api_path.is_some() && !function.api_post {
            diagnostics.push(Diagnostic::error("UC2100",
                "GET handlers cannot write to a database, including through helper functions", function.name_span));
        }
    });
}

pub(crate) fn visit_callers(calls: &[Vec<usize>], mut pending: Vec<usize>, mut visit: impl FnMut(usize)) {
    if pending.is_empty() { return; }
    let mut callers = vec![Vec::new(); calls.len()];
    for (caller, edges) in calls.iter().enumerate() {
        for &callee in edges { callers[callee].push(caller); }
    }
    let mut seen = vec![false; callers.len()];
    while let Some(i) = pending.pop() {
        if std::mem::replace(&mut seen[i], true) { continue; }
        visit(i);
        pending.extend(callers[i].iter().copied());
    }
}

struct Checker<'a> {
    program: &'a ast::Program,
    models: HashMap<String, &'a ast::Model>,
    signatures: HashMap<String, Signature>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Checker<'a> {
    fn new(program: &'a ast::Program) -> Self {
        Self { program, models: HashMap::new(), signatures: HashMap::new(), diagnostics: Vec::new() }
    }

    fn run(mut self) -> (TypedProgram, Vec<Diagnostic>) {
        for model in &self.program.models {
            if is_builtin(&model.name) || model.name == "main" || self.models.insert(model.name.clone(), model).is_some() {
                self.diagnostics.push(Diagnostic::error("UC2090", format!("duplicate or reserved model '{}'", model.name), model.span));
                continue;
            }
            if model.fields.is_empty() {
                self.diagnostics.push(Diagnostic::error("UC2091", "models need at least one field", model.span));
            }
            let mut names = HashSet::new();
            for field in &model.fields {
                if !names.insert(&field.name) {
                    self.diagnostics.push(Diagnostic::error("UC2092", format!("duplicate field '{}'", field.name), field.span));
                }
                if matches!(field.ty, Type::Unit | Type::Error) {
                    self.diagnostics.push(Diagnostic::error("UC2093", "model fields require a primitive, model or array type", field.span));
                }
            }
            self.signatures.insert(model.name.clone(), Signature {
                parameters: model.fields.iter().map(|p| p.ty.clone()).collect(),
                return_type: Type::Model(model.name.as_str().into()),
            });
        }
        check_model_layouts(&self.program.models, &self.models, &mut self.diagnostics);
        self.collect_signatures();
        self.check_entry_point();
        let mut functions = Vec::new();
        for function in &self.program.functions {
            if let Some(typed) = self.check_function(function) { functions.push(typed); }
        }
        let mut typed = TypedProgram { functions, models: self.program.models.clone() };
        check_route_writes(&mut typed, &mut self.diagnostics);
        (typed, self.diagnostics)
    }

    fn collect_signatures(&mut self) {
        let mut routes = HashSet::new();
        for function in &self.program.functions {
            for (ty, span) in function.parameters.iter().map(|p| (&p.ty, p.span))
                .chain(function.return_type.iter().map(|ty| (ty, function.name_span))) {
                check_model_type(ty, span, &self.models, &mut self.diagnostics);
            }
            if let Some(path) = &function.api_path {
                let valid = path.strip_prefix("/api/").is_some_and(|tail| tail.split('/').all(|segment|
                    !segment.is_empty() && segment.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))));
                if !valid {
                    self.diagnostics.push(Diagnostic::error("UC2080",
                        "HTTP route requires /api/ followed by nonempty segments of ASCII letters, digits, '-' or '_'", function.name_span));
                } else if !routes.insert(path) {
                    self.diagnostics.push(Diagnostic::error("UC2081",
                        format!("duplicate HTTP route '{path}'"), function.name_span));
                }
                let valid_result = function.return_type.as_ref()
                    .is_some_and(|ty| *ty == Type::String || ty.model_dependency().is_some());
                if function.api_post {
                    if !valid_result || !matches!(function.parameters.as_slice(), [body] if body.ty.model_dependency().is_some()) {
                        self.diagnostics.push(Diagnostic::error("UC2083",
                            "@post requires one model or model array parameter and a String, model or model array result", function.name_span));
                    }
                } else if !valid_result || function.parameters.iter().any(|p| p.ty != Type::String) {
                    self.diagnostics.push(Diagnostic::error("UC2082",
                        "@api requires String parameters and a String, model or model array result", function.name_span));
                }
            }
            if is_builtin(&function.name) {
                self.diagnostics.push(Diagnostic::error("UC2001", format!("'{}' is a built-in and cannot be redefined", function.name), function.span));
                continue;
            }
            if self.signatures.contains_key(&function.name) {
                self.diagnostics.push(Diagnostic::error("UC2002", format!("function '{}' is declared more than once", function.name), function.span));
                continue;
            }
            self.signatures.insert(function.name.clone(), Signature {
                parameters: function.parameters.iter().map(|p| p.ty.clone()).collect(),
                return_type: function.return_type.clone().unwrap_or(Type::Unit),
            });
        }
    }

    fn check_entry_point(&mut self) {
        let mains: Vec<_> = self.program.functions.iter().filter(|f| f.name == "main").collect();
        if mains.len() != 1 {
            let span = mains.first().map_or_else(|| {
                self.program.functions.first().map_or_else(|| {
                    let position = Position { offset: 0, line: 1, column: 1 };
                    Span { start: position, end: position }
                }, |function| function.span)
            }, |function| function.span);
            self.diagnostics.push(Diagnostic::error("UC2003", "an executable source must define exactly one 'main' function", span));
        }
        if let Some(main) = mains.first() {
            if !main.parameters.is_empty() || main.return_type.clone().unwrap_or(Type::Unit) != Type::Unit {
                self.diagnostics.push(Diagnostic::error("UC2004", "'main' must have no parameters and return Unit", main.span));
            }
        }
    }

    fn check_function(&mut self, function: &ast::Function) -> Option<TypedFunction> {
        let return_type = function.return_type.clone().unwrap_or(Type::Unit);
        if function.is_test && (function.name == "main" || !function.parameters.is_empty() || return_type != Type::Unit) {
            self.diagnostics.push(Diagnostic::error("UC2077",
                "@test requires a function other than main with no parameters and a Unit result", function.name_span));
        }
        let visible_functions = self.visible_functions_for(function);
        let mut context = FunctionChecker {
            constructors: Vec::new(),
            database_calls: Vec::new(),
            writes_database: false,
            signatures: &self.signatures,
            models: &self.models,
            visible_functions,
            diagnostics: &mut self.diagnostics,
            return_type: return_type.clone(),
            scopes: vec![HashMap::new()],
            scope_path: vec![0],
            next_scope: 1,
            loop_depth: 0,
            function_name: function.name.clone(),
        };
        let mut parameters = Vec::new();
        for parameter in &function.parameters {
            let id = symbol_id(&format!("fn:{}:param:{}", function.name, parameter.name));
            let binding = Binding { id, ty: parameter.ty.clone(), mutable: false };
            if is_builtin(&parameter.name) || context.signatures.contains_key(&parameter.name) {
                context.diagnostics.push(Diagnostic::error("UC2010", format!("local '{}' cannot shadow a function name", parameter.name), parameter.span));
            }
            if context.scopes[0].contains_key(&parameter.name) {
                context.diagnostics.push(Diagnostic::error("UC2011", format!("parameter '{}' is declared more than once", parameter.name), parameter.span));
            } else {
                context.scopes[0].insert(parameter.name.clone(), binding);
            }
            parameters.push(TypedParameter { id, name: parameter.name.clone(), ty: parameter.ty.clone(), span: parameter.span });
        }
        let (body, returns) = context.check_block(&function.body, false, 0);
        if return_type != Type::Unit && !returns {
            context.diagnostics.push(Diagnostic::error("UC2012", format!("function '{}' can reach its end without returning {}", function.name, return_type.name()), function.span));
        }
        Some(TypedFunction {
            constructors: context.constructors,
            database_calls: context.database_calls,
            writes_database: context.writes_database,
            api_path: function.api_path.clone(),
            api_post: function.api_post,
            is_test: function.is_test,
            name_span: function.name_span,
            id: function_id(&function.name),
            name: function.name.clone(),
            source_path: function.source_path.clone(),
            exported: function.exported,
            file_path: function.file_path.clone(),
            file_path_span: function.file_path_span,
            folder_path: function.folder_path.clone(),
            folder_path_span: function.folder_path_span,
            parameters, return_type, body, span: function.span,
        })
    }

    fn visible_functions_for(&self, function: &ast::Function) -> HashSet<String> {
        let source_path = function.source_path.as_deref();
        let imported_paths: HashSet<_> = self.program.imports.iter()
            .filter(|import| import.source_path.as_deref() == source_path)
            .map(|import| import.path.as_str())
            .collect();
        self.program.functions.iter()
            .filter(|candidate| {
                candidate.source_path.as_deref() == source_path
                    || (candidate.exported && candidate.source_path.as_deref()
                        .is_some_and(|path| imported_paths.contains(path)))
            })
            .map(|candidate| candidate.name.clone())
            .collect()
    }
}

// Rust stores models inline. Bound expansion on every target so that sharing
// a field type many times cannot produce an exponentially large value.
fn check_model_layouts<'a>(
    declarations: &'a [ast::Model],
    models: &HashMap<String, &'a ast::Model>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    #[derive(Clone, Copy)]
    struct Layout { depth: usize, leaves: usize }
    const EMPTY: Layout = Layout { depth: 1, leaves: 0 };
    let mut layouts = HashMap::<&str, Layout>::new();
    let mut active = HashSet::new();
    for root in declarations {
        if layouts.contains_key(root.name.as_str()) { continue; }
        let mut stack = vec![(root, 0, EMPTY)];
        active.insert(root.name.as_str());
        while let Some((model, next, layout)) = stack.last_mut() {
            let Some(field) = model.fields.get(*next) else {
                layouts.insert(&model.name, *layout);
                active.remove(model.name.as_str());
                stack.pop();
                continue;
            };
            if let Some(name) = field.ty.model_dependency() {
                let Some(&child) = models.get(name) else {
                    check_model_type(&field.ty, field.span, models, diagnostics);
                    *next += 1;
                    continue;
                };
                if active.contains(name) {
                    diagnostics.push(Diagnostic::error("UC2096",
                        format!("field '{}.{}' creates a cycle through model '{name}'", model.name, field.name), field.span));
                    *next += 1;
                    continue;
                }
                let Some(inner) = layouts.get(name) else {
                    active.insert(child.name.as_str());
                    stack.push((child, 0, EMPTY));
                    continue;
                };
                layout.depth = layout.depth.max(1 + inner.depth);
                layout.leaves += inner.leaves;
            } else {
                layout.leaves += 1;
            }
            if layout.depth > 32 || layout.leaves > 512 {
                diagnostics.push(Diagnostic::error("UC2097",
                    format!("model '{}' exceeds 32 model levels or 512 expanded fields", model.name), field.span));
                return;
            }
            *next += 1;
        }
    }
}

fn check_model_type(ty: &Type, span: Span, models: &HashMap<String, &ast::Model>, diagnostics: &mut Vec<Diagnostic>) {
    if let Some(name) = ty.model_dependency() {
        if !models.contains_key(name) {
            diagnostics.push(Diagnostic::error("UC2094", format!("unknown model type '{name}'"), span));
        }
    }
}

/// Use the ordinary type rules, with only live bindings and no user functions.
pub(crate) fn check_watch(
    expression: &ast::Expression, models: &[ast::Model],
    locals: impl Iterator<Item = (String, SymbolId, Type)>,
) -> Result<TypedExpression, String> {
    fn allowed(expr: &ast::Expression) -> bool {
        use ExpressionKind::*;
        match &expr.kind {
            Integer(_) | Float(_) | String(_) | Bool(_) | Name(_) => true,
            Group(inner) | Unary { operand: inner, .. } | Field { object: inner, .. } => allowed(inner),
            Binary { left, right, .. } | Index { array: left, index: right } => allowed(left) && allowed(right),
            Call { name, arguments } => name == "length" && arguments.iter().all(allowed),
            Array(items) => items.iter().all(allowed),
        }
    }
    if !allowed(expression) { return Err("Only length() may be called in a watch".into()); }
    let scope = locals.map(|(name, id, ty)| (name, Binding { id, ty, mutable: false })).collect();
    let mut diagnostics = Vec::new();
    let result = FunctionChecker {
        models: &models.iter().map(|m| (m.name.clone(), m)).collect(),
        signatures: &HashMap::new(), visible_functions: HashSet::new(),
        constructors: Vec::new(), database_calls: Vec::new(), writes_database: false,
        diagnostics: &mut diagnostics, return_type: Type::Unit,
        scopes: vec![scope], scope_path: vec![0], next_scope: 1, loop_depth: 0,
        function_name: String::new(),
    }.check_expression(expression);
    match diagnostics.into_iter().next() {
        Some(issue) => Err(issue.message),
        None => Ok(result),
    }
}

struct FunctionChecker<'a, 'd> {
    models: &'a HashMap<String, &'a ast::Model>,
    signatures: &'a HashMap<String, Signature>,
    visible_functions: HashSet<String>,
    constructors: Vec<(String, Span)>,
    database_calls: Vec<Span>,
    writes_database: bool,
    diagnostics: &'d mut Vec<Diagnostic>,
    return_type: Type,
    scopes: Vec<HashMap<String, Binding>>,
    scope_path: Vec<u32>,
    next_scope: u32,
    loop_depth: usize,
    function_name: String,
}

impl FunctionChecker<'_, '_> {
    fn check_block(&mut self, statements: &[ast::Statement], nested: bool, path_part: u32) -> (Vec<TypedStatement>, bool) {
        if nested {
            self.scopes.push(HashMap::new());
            self.scope_path.push(path_part);
        }
        let mut output = Vec::new();
        let mut definitely_returns = false;
        for statement in statements {
            if definitely_returns {
                self.diagnostics.push(Diagnostic::error("UC2020", "unreachable statement after an unconditional return", statement.span));
            }
            let (typed, returns) = self.check_statement(statement);
            if let Some(typed) = typed { output.push(typed); }
            definitely_returns |= returns;
        }
        if nested { self.scopes.pop(); self.scope_path.pop(); }
        (output, definitely_returns)
    }

    fn check_statement(&mut self, statement: &ast::Statement) -> (Option<TypedStatement>, bool) {
        match &statement.kind {
            StatementKind::Let { name, name_span, annotation, mutable, initializer } => {
                if let Some(ty) = annotation { check_model_type(ty, *name_span, self.models, self.diagnostics); }
                let value = self.check_expression_expected(initializer, annotation.clone());
                let declared = annotation.clone().unwrap_or_else(|| value.ty.clone());
                if declared == Type::Unit {
                    self.diagnostics.push(Diagnostic::error("UC2021", "a variable cannot have type Unit", statement.span));
                }
                if value.ty != Type::Error && declared != Type::Error && value.ty != declared {
                    self.type_mismatch(declared.clone(), value.ty.clone(), initializer.span);
                }
                if is_builtin(name) || self.signatures.contains_key(name) {
                    self.diagnostics.push(Diagnostic::error("UC2010", format!("local '{}' cannot shadow a function name", name), statement.span));
                }
                let id = symbol_id(&format!("fn:{}:scope:{:?}:local:{}", self.function_name, self.scope_path, name));
                let current = self.scopes.last_mut().expect("function always has a scope");
                if current.contains_key(name) {
                    self.diagnostics.push(Diagnostic::error("UC2011", format!("'{}' is already declared in this scope", name), statement.span));
                    (None, false)
                } else {
                    current.insert(name.clone(), Binding { id, ty: declared.clone(), mutable: *mutable });
                    (Some(TypedStatement { kind: TypedStatementKind::Let { id, name: name.clone(), name_span: *name_span, ty: declared, inferred: annotation.is_none(), mutable: *mutable, initializer: value }, span: statement.span }), false)
                }
            }
            StatementKind::Assignment { name, value } => {
                let expected = self.lookup(name).map(|binding| binding.ty.clone());
                let typed_value = self.check_expression_expected(value, expected);
                match self.lookup(name).cloned() {
                    Some(binding) => {
                        if !binding.mutable { self.diagnostics.push(Diagnostic::error("UC2022", format!("cannot assign to immutable binding '{}'", name), statement.span)); }
                        if typed_value.ty != Type::Error && binding.ty != Type::Error && typed_value.ty != binding.ty { self.type_mismatch(binding.ty, typed_value.ty.clone(), value.span); }
                        (Some(TypedStatement { kind: TypedStatementKind::Assignment { id: binding.id, name: name.clone(), value: typed_value }, span: statement.span }), false)
                    }
                    None => { self.diagnostics.push(Diagnostic::error("UC2023", format!("unknown local '{}'", name), statement.span)); (None, false) }
                }
            }
            StatementKind::Return(value) => {
                let typed_value = value.as_ref().map(|expr| self.check_expression_expected(expr, Some(self.return_type.clone())));
                match (&typed_value, self.return_type.clone()) {
                    (None, Type::Unit) => {},
                    (Some(value), expected) if value.ty == expected || value.ty == Type::Error => {},
                    (Some(value), expected) => self.type_mismatch(expected, value.ty.clone(), value.span),
                    (None, expected) => self.diagnostics.push(Diagnostic::error("UC2024", format!("return requires a value of type {}", expected.name()), statement.span)),
                }
                (Some(TypedStatement { kind: TypedStatementKind::Return(typed_value), span: statement.span }), true)
            }
            StatementKind::Break => {
                if self.loop_depth == 0 {
                    self.diagnostics.push(Diagnostic::error("UC2075", "break is only valid inside a loop", statement.span));
                }
                (Some(TypedStatement { kind: TypedStatementKind::Break, span: statement.span }), false)
            }
            StatementKind::Continue => {
                if self.loop_depth == 0 {
                    self.diagnostics.push(Diagnostic::error("UC2076", "continue is only valid inside a loop", statement.span));
                }
                (Some(TypedStatement { kind: TypedStatementKind::Continue, span: statement.span }), false)
            }
            StatementKind::If { condition, then_branch, else_branch } => {
                let typed_condition = self.check_expression(condition);
                self.require_type(Type::Bool, typed_condition.ty.clone(), condition.span);
                let then_id = self.allocate_scope();
                let (typed_then, then_returns) = self.check_block(then_branch, true, then_id);
                let (typed_else, else_returns) = if let Some(branch) = else_branch {
                    let else_id = self.allocate_scope();
                    let (body, returns) = self.check_block(branch, true, else_id);
                    (Some(body), returns)
                } else { (None, false) };
                (Some(TypedStatement { kind: TypedStatementKind::If { condition: typed_condition, then_branch: typed_then, else_branch: typed_else }, span: statement.span }), else_branch.is_some() && then_returns && else_returns)
            }
            StatementKind::While { condition, body } => {
                let typed_condition = self.check_expression(condition);
                self.require_type(Type::Bool, typed_condition.ty.clone(), condition.span);
                let block_id = self.allocate_scope();
                self.loop_depth += 1;
                let (typed_body, _) = self.check_block(body, true, block_id);
                self.loop_depth -= 1;
                (Some(TypedStatement { kind: TypedStatementKind::While { condition: typed_condition, body: typed_body }, span: statement.span }), false)
            }
            StatementKind::For { name, name_span, iterable, body } => {
                let typed_iterable = self.check_expression(iterable);
                let element_type = match typed_iterable.ty.clone() {
                    Type::Array(element) => element.ty(),
                    Type::String => Type::String,
                    Type::Error => Type::Error,
                    other => {
                        self.diagnostics.push(Diagnostic::error(
                            "UC2074",
                            format!("for-in iteration requires Array<T> or String, found {}", other.name()),
                            typed_iterable.span,
                        ));
                        Type::Error
                    }
                };
                let block_id = self.allocate_scope();
                self.scopes.push(HashMap::new());
                self.scope_path.push(block_id);
                if is_builtin(name) || self.signatures.contains_key(name) {
                    self.diagnostics.push(Diagnostic::error("UC2010", format!("local '{}' cannot shadow a function name", name), *name_span));
                }
                let id = symbol_id(&format!("fn:{}:scope:{:?}:local:{}", self.function_name, self.scope_path, name));
                self.scopes.last_mut().expect("for-in has an active scope").insert(
                    name.clone(),
                    Binding { id, ty: element_type.clone(), mutable: false },
                );
                self.loop_depth += 1;
                let (typed_body, _) = self.check_block(body, false, block_id);
                self.loop_depth -= 1;
                self.scopes.pop();
                self.scope_path.pop();
                (Some(TypedStatement {
                    kind: TypedStatementKind::For {
                        id,
                        name: name.clone(),
                        ty: element_type,
                        name_span: *name_span,
                        iterable: typed_iterable,
                        body: typed_body,
                    },
                    span: statement.span,
                }), false)
            }
            StatementKind::Call(expression) => {
                let typed = self.check_expression(expression);
                (Some(TypedStatement { kind: TypedStatementKind::Call(typed), span: statement.span }), false)
            }
        }
    }

    fn check_expression(&mut self, expression: &ast::Expression) -> TypedExpression {
        self.check_expression_expected(expression, None)
    }

    fn check_expression_expected(&mut self, expression: &ast::Expression, expected: Option<Type>) -> TypedExpression {
        let (kind, ty) = match &expression.kind {
            ExpressionKind::Integer(raw) => {
                match raw.parse::<u128>() {
                    Ok(value) if value <= i64::MAX as u128 => (TypedExpressionKind::Integer(value as i64), Type::Int),
                    Ok(_) => {
                        self.diagnostics.push(Diagnostic::error("UC2030", "integer literal is outside the Int range (the minimum value is valid only after unary '-')", expression.span));
                        (TypedExpressionKind::Integer(0), Type::Error)
                    }
                    Err(_) => {
                        self.diagnostics.push(Diagnostic::error("UC2030", "integer literal is too large", expression.span));
                        (TypedExpressionKind::Integer(0), Type::Error)
                    }
                }
            }
            ExpressionKind::Float(raw) => match raw.parse::<f64>() {
                Ok(value) if value.is_finite() => (TypedExpressionKind::Float(value.to_bits()), Type::Float),
                _ => {
                    self.diagnostics.push(Diagnostic::error("UC2032", "Float literal is outside the finite binary64 range", expression.span));
                    (TypedExpressionKind::Float(0.0f64.to_bits()), Type::Error)
                }
            },
            ExpressionKind::String(value) => (TypedExpressionKind::String(value.clone()), Type::String),
            ExpressionKind::Bool(value) => (TypedExpressionKind::Bool(*value), Type::Bool),
            ExpressionKind::Name(name) => match self.lookup(name).cloned() {
                Some(binding) => (TypedExpressionKind::Name { name: name.clone(), symbol: binding.id }, binding.ty),
                None => {
                    self.diagnostics.push(Diagnostic::error("UC2031", format!("unknown local '{}'", name), expression.span));
                    (TypedExpressionKind::Name { name: name.clone(), symbol: SymbolId(0) }, Type::Error)
                }
            },
            ExpressionKind::Field { object, name, name_span } => {
                let object = self.check_expression(object);
                let field = match &object.ty {
                    Type::Model(model) => self.models.get(model.as_ref()).and_then(|m| m.fields.iter()
                        .enumerate().find(|(_, field)| field.name == *name)),
                    _ => None,
                };
                let (index, ty) = if let Some((index, field)) = field {
                    (index, field.ty.clone())
                } else {
                    if object.ty != Type::Error {
                        self.diagnostics.push(Diagnostic::error("UC2095",
                            format!("{} has no field '{name}'", object.ty.name()), *name_span));
                    }
                    (0, Type::Error)
                };
                (TypedExpressionKind::Field { object: Box::new(object), index }, ty)
            }
            ExpressionKind::Array(elements) => {
                let typed_elements: Vec<_> = elements.iter().map(|element| self.check_expression(element)).collect();
                if typed_elements.is_empty() {
                    if let Some(Type::Array(element)) = expected {
                        (TypedExpressionKind::Array(typed_elements), Type::Array(element))
                    } else {
                        self.diagnostics.push(Diagnostic::error(
                            "UC2070",
                            "cannot infer the element type of an empty array; provide an Array<T> context",
                            expression.span,
                        ));
                        (TypedExpressionKind::Array(typed_elements), Type::Error)
                    }
                } else {
                    let mut element_type: Option<Type> = None;
                    let mut valid = true;
                    for element in &typed_elements {
                        if element.ty == Type::Error {
                            valid = false;
                            continue;
                        }
                        if ast::ArrayElementType::from_type(element.ty.clone()).is_none() {
                            self.diagnostics.push(Diagnostic::error(
                                "UC2071",
                                "array elements must be primitives or named models",
                                element.span,
                            ));
                            valid = false;
                            continue;
                        }
                        if let Some(expected_element) = element_type.clone() {
                            if expected_element != element.ty {
                                self.diagnostics.push(Diagnostic::error(
                                    "UC2072",
                                    format!("array elements must have one type; expected {}, found {}", expected_element.name(), element.ty.name()),
                                    element.span,
                                ));
                                valid = false;
                            }
                        } else {
                            element_type = Some(element.ty.clone());
                        }
                    }
                    let inferred = element_type.and_then(ast::ArrayElementType::from_type);
                    let array_type = match (valid, inferred) {
                        (true, Some(element)) => Type::Array(element),
                        _ => Type::Error,
                    };
                    (TypedExpressionKind::Array(typed_elements), array_type)
                }
            }
            ExpressionKind::Index { array, index } => {
                let typed_array = self.check_expression(array);
                let typed_index = self.check_expression(index);
                if typed_index.ty != Type::Error && typed_index.ty != Type::Int {
                    self.type_mismatch(Type::Int, typed_index.ty.clone(), typed_index.span);
                }
                let indexed_type = match typed_array.ty.clone() {
                    Type::Array(element) => element.ty(),
                    Type::String => Type::String,
                    Type::Error => Type::Error,
                    other => {
                        self.diagnostics.push(Diagnostic::error(
                            "UC2073",
                            format!("indexing requires an Array<T> or String, found {}", other.name()),
                            typed_array.span,
                        ));
                        Type::Error
                    }
                };
                (TypedExpressionKind::Index { array: Box::new(typed_array), index: Box::new(typed_index) }, indexed_type)
            }
            ExpressionKind::Call { name, arguments } => self.check_call(name, arguments, expression.span),
            ExpressionKind::Group(inner) => {
                let inner = self.check_expression_expected(inner, expected);
                (TypedExpressionKind::Group(Box::new(inner.clone())), inner.ty)
            }
            ExpressionKind::Unary { op, operand } => {
                if *op == UnaryOperator::Negate && is_min_int_literal(operand) {
                    (TypedExpressionKind::Integer(i64::MIN), Type::Int)
                } else {
                    let operand = self.check_expression(operand);
                    let valid_negate = *op == UnaryOperator::Negate && matches!(operand.ty, Type::Int | Type::Float);
                    let expected = match op {
                        UnaryOperator::Negate if operand.ty == Type::Float => Type::Float,
                        UnaryOperator::Negate => Type::Int,
                        UnaryOperator::Not => Type::Bool,
                    };
                    if *op == UnaryOperator::Negate && !valid_negate {
                        self.require_type(expected.clone(), operand.ty.clone(), operand.span);
                    } else if *op == UnaryOperator::Not {
                        self.require_type(expected.clone(), operand.ty.clone(), operand.span);
                    }
                    let result_type = if operand.ty == Type::Error || (*op == UnaryOperator::Negate && !valid_negate) { Type::Error } else { expected };
                    (TypedExpressionKind::Unary { op: *op, operand: Box::new(operand) }, result_type)
                }
            }
            ExpressionKind::Binary { left, op, right } => {
                let equality = matches!(op, BinaryOperator::Equal | BinaryOperator::NotEqual);
                // An empty literal cannot bind names or perform any effects.
                // Resolve its type from the other side without rechecking either.
                let (left, right) = if equality && is_empty_array_literal(left) && !is_empty_array_literal(right) {
                    let right = self.check_expression(right);
                    (self.check_expression_expected(left, Some(right.ty.clone())), right)
                } else {
                    let left = self.check_expression(left);
                    let right = self.check_expression_expected(right, equality.then_some(left.ty.clone()));
                    (left, right)
                };
                let ty = self.check_binary(*op, left.ty.clone(), right.ty.clone(), expression.span);
                (TypedExpressionKind::Binary { left: Box::new(left), op: *op, right: Box::new(right) }, ty)
            }
        };
        TypedExpression { kind, ty, span: expression.span }
    }

    fn check_call(&mut self, name: &str, arguments: &[ast::Expression], span: Span) -> (TypedExpressionKind, Type) {
        if name == "assert" {
            let args: Vec<_> = arguments.iter().map(|arg| self.check_expression(arg)).collect();
            if !(1..=2).contains(&args.len()) {
                self.diagnostics.push(Diagnostic::error("UC2047", "assert expects a Bool and an optional String message", span));
            } else {
                if !matches!(args[0].ty, Type::Bool | Type::Error) {
                    self.diagnostics.push(Diagnostic::error("UC2048", "assert condition must be Bool", args[0].span));
                }
                if let Some(message) = args.get(1) {
                    if !matches!(message.ty, Type::String | Type::Error) {
                        self.diagnostics.push(Diagnostic::error("UC2049", "assert message must be String", message.span));
                    }
                }
            }
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: args }, Type::Unit);
        }
        if name == "print" {
            let typed_args: Vec<_> = arguments.iter().map(|arg| self.check_expression(arg)).collect();
            if typed_args.len() != 1 {
                self.diagnostics.push(Diagnostic::error("UC2040", "print expects exactly one argument", span));
            } else if !matches!(typed_args[0].ty, Type::Int | Type::Float | Type::Bool | Type::String | Type::Error) {
                self.diagnostics.push(Diagnostic::error("UC2041", "print accepts Int, Float, Bool, or String", typed_args[0].span));
            }
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: typed_args }, Type::Unit);
        }
        if matches!(name, "dbGet" | "dbPage" | "dbKeys" | "dbInsert" | "dbUpdate" | "dbDelete") {
            self.database_calls.push(span);
            self.writes_database |= matches!(name, "dbInsert" | "dbUpdate" | "dbDelete");
            let args: Vec<_> = arguments.iter().map(|arg| self.check_expression(arg)).collect();
            let (usage, count) = match name {
                "dbGet" => ("dbGet(model, key)", 2),
                "dbKeys" => ("dbKeys(model, limit[, after])", 2),
                "dbPage" => ("dbPage(model, limit[, after])", 2),
                "dbInsert" => ("dbInsert(model, value)", 2),
                "dbUpdate" => ("dbUpdate(model, key, expected, replacement)", 4),
                _ => ("dbDelete(model, key, expected)", 3),
            };
            if args.len() != count && !(matches!(name, "dbPage" | "dbKeys") && args.len() == 3) {
                self.diagnostics.push(Diagnostic::error("UC2098", format!("expected {usage}"), span));
            }
            let result = match args.first().map(|arg| &arg.kind) {
                Some(TypedExpressionKind::String(model)) if self.models.contains_key(model) => {
                    let model = std::sync::Arc::<str>::from(model.as_str());
                    let row = Type::Model(model.clone());
                    for (i, arg) in args.iter().enumerate().skip(1) {
                        let expected = if name == "dbInsert" || (i >= 2 && matches!(name, "dbUpdate" | "dbDelete")) {
                            &row
                        } else { &Type::Int };
                        if arg.ty != Type::Error && &arg.ty != expected {
                            self.diagnostics.push(Diagnostic::error("UC2098",
                                format!("{name} argument {} expects {}, found {}", i + 1, expected.name(), arg.ty.name()), arg.span));
                        }
                    }
                    match name {
                        "dbGet" => row,
                        "dbKeys" => Type::Array(ast::ArrayElementType::Int),
                        "dbPage" => Type::Array(ast::ArrayElementType::Model(model)),
                        "dbInsert" => Type::Int,
                        _ => Type::Unit,
                    }
                }
                _ => {
                    if let Some(first) = args.first() {
                        self.diagnostics.push(Diagnostic::error("UC2099",
                            format!("{name} requires a string literal naming a declared model"), first.span));
                    }
                    Type::Error
                }
            };
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: args }, result);
        }
        if name == "arrayAppend" {
            let [values, item] = arguments else {
                self.diagnostics.push(Diagnostic::error("UC2101", "arrayAppend expects an array and one item", span));
                let arguments = arguments.iter().map(|arg| self.check_expression(arg)).collect();
                return (TypedExpressionKind::Call { name: name.to_owned(), arguments }, Type::Error);
            };
            // Infer an empty literal from the item. Emit both operands in source order.
            let item = self.check_expression(item);
            let expected = ast::ArrayElementType::from_type(item.ty.clone()).map(Type::Array);
            let values = self.check_expression_expected(values, expected.clone());
            let result = if expected.as_ref() == Some(&values.ty) {
                values.ty.clone()
            } else {
                if values.ty != Type::Error && item.ty != Type::Error {
                    self.diagnostics.push(Diagnostic::error("UC2102",
                        format!("arrayAppend expects Array<T> and T, found {} and {}", values.ty.name(), item.ty.name()), span));
                }
                Type::Error
            };
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: vec![values, item] }, result);
        }
        if name == "length" {
            let typed_args: Vec<_> = arguments.iter().map(|arg| self.check_expression(arg)).collect();
            if typed_args.len() != 1 {
                self.diagnostics.push(Diagnostic::error("UC2045", "length expects exactly one Array<T> or String argument", span));
                return (TypedExpressionKind::Call { name: name.to_owned(), arguments: typed_args }, Type::Error);
            }
            let result_type = match &typed_args[0].ty {
                Type::Array(_) | Type::String => Type::Int,
                Type::Error => Type::Error,
                actual => {
                    self.diagnostics.push(Diagnostic::error(
                        "UC2046",
                        format!("length expects an Array<T> or String; found {}", actual.name()),
                        typed_args[0].span,
                    ));
                    Type::Error
                }
            };
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: typed_args }, result_type);
        }
        let Some(signature) = self.signatures.get(name).cloned() else {
            let typed_args: Vec<_> = arguments.iter().map(|arg| self.check_expression(arg)).collect();
            self.diagnostics.push(Diagnostic::error("UC2042", format!("unknown function '{}'", name), span));
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: typed_args }, Type::Error);
        };
        let typed_args: Vec<_> = arguments.iter().enumerate().map(|(index, arg)| {
            self.check_expression_expected(arg, signature.parameters.get(index).cloned())
        }).collect();
        let constructor = self.models.contains_key(name);
        if !constructor && !self.visible_functions.contains(name) {
            self.diagnostics.push(Diagnostic::error(
                "UC2044",
                format!("function '{}' is not visible here; import its file and export the function", name),
                span,
            ));
            return (TypedExpressionKind::Call { name: name.to_owned(), arguments: typed_args }, Type::Error);
        }
        if signature.parameters.len() != typed_args.len() {
            self.diagnostics.push(Diagnostic::error("UC2043", format!("function '{}' expects {} argument(s), found {}", name, signature.parameters.len(), typed_args.len()), span));
        }
        for (arg, expected) in typed_args.iter().zip(signature.parameters.iter()) {
            if arg.ty != Type::Error && arg.ty != *expected { self.type_mismatch(expected.clone(), arg.ty.clone(), arg.span); }
        }
        let kind = if constructor {
            self.constructors.push((name.to_owned(), span));
            TypedExpressionKind::Construct(typed_args)
        }
            else { TypedExpressionKind::Call { name: name.to_owned(), arguments: typed_args } };
        (kind, signature.return_type)
    }

    fn check_binary(&mut self, op: BinaryOperator, left: Type, right: Type, span: Span) -> Type {
        if left == Type::Error || right == Type::Error { return Type::Error; }
        let same_numeric = left == right && matches!(left, Type::Int | Type::Float);
        let valid = match op {
            BinaryOperator::Add if left == Type::String && right == Type::String => return Type::String,
            BinaryOperator::Add | BinaryOperator::Subtract | BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Remainder => same_numeric,
            BinaryOperator::Less | BinaryOperator::LessEqual | BinaryOperator::Greater | BinaryOperator::GreaterEqual => same_numeric,
            BinaryOperator::Equal | BinaryOperator::NotEqual => left == right
                && matches!(left, Type::Int | Type::Float | Type::Bool | Type::String | Type::Array(_) | Type::Model(_)),
            BinaryOperator::And | BinaryOperator::Or => left == Type::Bool && right == Type::Bool,
        };
        if !valid {
            self.diagnostics.push(Diagnostic::error("UC2050", format!("operator requires compatible operands; found {} and {}", left.name(), right.name()), span));
            Type::Error
        } else if matches!(op, BinaryOperator::Less | BinaryOperator::LessEqual | BinaryOperator::Greater | BinaryOperator::GreaterEqual | BinaryOperator::Equal | BinaryOperator::NotEqual | BinaryOperator::And | BinaryOperator::Or) { Type::Bool }
        else { left }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> { self.scopes.iter().rev().find_map(|scope| scope.get(name)) }
    fn allocate_scope(&mut self) -> u32 { let id = self.next_scope; self.next_scope += 1; id }
    fn require_type(&mut self, expected: Type, actual: Type, span: Span) { if actual != Type::Error && expected != actual { self.type_mismatch(expected, actual, span); } }
    fn type_mismatch(&mut self, expected: Type, actual: Type, span: Span) {
        self.diagnostics.push(Diagnostic::error("UC2051", format!("expected {}, found {}", expected.name(), actual.name()), span));
    }
}

fn is_empty_array_literal(expression: &ast::Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Array(elements) => elements.is_empty(),
        ExpressionKind::Group(inner) => is_empty_array_literal(inner),
        _ => false,
    }
}

fn is_min_int_literal(expression: &ast::Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Integer(raw) => raw == "9223372036854775808",
        ExpressionKind::Group(inner) => is_min_int_literal(inner),
        _ => false,
    }
}

pub(crate) fn function_id(name: &str) -> SymbolId {
    symbol_id(&format!("fn:{name}"))
}

fn symbol_id(value: &str) -> SymbolId {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() { hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3); }
    SymbolId(hash)
}

