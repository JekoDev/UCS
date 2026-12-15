use std::mem::discriminant;

use crate::{ast::*, diagnostic::{Diagnostic, Position, Span}, lexer::{Token, TokenKind}};

pub fn parse(tokens: &[Token]) -> (Program, Vec<Diagnostic>) { Parser::new(tokens).run() }

pub(crate) fn watch_expression(tokens: &[Token]) -> Option<Expression> {
    let mut parser = Parser::new(tokens);
    let expr = parser.expression(1)?;
    (parser.at(&TokenKind::Eof) && parser.diagnostics.is_empty()).then_some(expr)
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
    diagnostics: Vec<Diagnostic>,
}

impl Parser {
    fn new(tokens: &[Token]) -> Self { Self { tokens: tokens.to_vec(), cursor: 0, diagnostics: Vec::new() } }

    fn run(mut self) -> (Program, Vec<Diagnostic>) {
        let mut functions = Vec::new();
        let mut models = Vec::new();
        let mut imports = Vec::new();
        let mut saw_function = false;
        let mut active_folder: Option<(String, Span)> = None;
        let mut pending_target: Option<(String, Span)> = None;
        let mut pending_test = false;
        while !self.at(&TokenKind::Eof) {
            let before = self.cursor;
            if self.at(&TokenKind::At) {
                self.advance();
                if let Some((name, name_span)) = self.expect_identifier("expected a directive name after '@'") {
                    match name.as_str() {
                        "api" | "post" => {
                            if let Some((path, _)) = self.directive_path(&name, "a route path") {
                                if self.at(&TokenKind::Fn) || self.at(&TokenKind::Export) {
                                    if let Some(mut function) = self.function(None, active_folder.clone(), pending_target.take(), false) {
                                        function.api_path = Some(path);
                                        function.api_post = name == "post";
                                        functions.push(function);
                                        saw_function = true;
                                    }
                                } else {
                                    self.error_here("UC1119", "@api or @post must immediately precede a function declaration");
                                    pending_target = None;
                                    self.synchronize_top_level();
                                }
                            }
                        }
                        "test" => {
                            let before_file = self.at(&TokenKind::At) && matches!(
                                self.tokens.get(self.cursor + 1).map(|token| &token.kind),
                                Some(TokenKind::Identifier(name)) if name == "file"
                            );
                            if self.at(&TokenKind::Fn) || self.at(&TokenKind::Export) || before_file {
                                pending_test = true;
                            } else {
                                self.diagnostics.push(Diagnostic::error("UC1118",
                                    "@test must immediately precede a function or @file", name_span));
                            }
                        }
                        "folder" => {
                            if let Some((_, span)) = pending_target.take() {
                                self.diagnostics.push(Diagnostic::error(
                                    "UC1117",
                                    "@target must be followed by a function or @file",
                                    span,
                                ));
                            }
                            saw_function = true;
                            if let Some(folder) = self.directive_path("folder", "an output directory") {
                                active_folder = Some(folder);
                            }
                        }
                        "target" => {
                            saw_function = true;
                            if let Some(target) = self.target_directive() {
                                if let Some((_, previous_span)) = &pending_target {
                                    self.diagnostics.push(Diagnostic::error(
                                        "UC1117",
                                        "duplicate @target before a function declaration",
                                        previous_span.join(target.1),
                                    ));
                                } else {
                                    pending_target = Some(target);
                                }
                            }
                        }
                        "file" => {
                            let is_test = std::mem::take(&mut pending_test);
                            if let Some(file_path) = self.directive_path("file", "an output path") {
                                if self.at(&TokenKind::Fn) || self.at(&TokenKind::Export) {
                                    if let Some(function) = self.function(Some(file_path), active_folder.clone(), pending_target.take(), is_test) {
                                        functions.push(function);
                                        saw_function = true;
                                    }
                                } else {
                                    self.error_here("UC1110", "@file must immediately precede a function declaration");
                                    pending_target = None;
                                    self.synchronize_top_level();
                                }
                            }
                        }
                        _ => {
                            self.diagnostics.push(Diagnostic::error(
                                "UC1111",
                                format!("unsupported directive '@{name}'; supported directives are @api, @post, @file, @folder, @target and @test"),
                                name_span,
                            ));
                            self.synchronize_top_level();
                        }
                    }
                } else {
                    self.synchronize_top_level();
                }
            } else if self.at(&TokenKind::Import) {
                if let Some(import) = self.import_declaration() {
                    if let Some((_, span)) = pending_target.take() {
                        self.diagnostics.push(Diagnostic::error(
                            "UC1117",
                            "@target must be followed by a function or @file",
                            span,
                        ));
                    }
                    if saw_function {
                        self.diagnostics.push(Diagnostic::error(
                            "UC1113",
                            "imports must appear before function declarations",
                            import.span,
                        ));
                    }
                    imports.push(import);
                }
            } else if matches!(&self.current().kind, TokenKind::Identifier(name) if name == "model") {
                if pending_target.take().is_some() {
                    self.error_here("UC1117", "@target cannot be applied to a model");
                }
                if let Some(model) = self.model() { models.push(model); }
                saw_function = true;
            } else if self.at(&TokenKind::Fn) || self.at(&TokenKind::Export) {
                if let Some(function) = self.function(None, active_folder.clone(), pending_target.take(), std::mem::take(&mut pending_test)) {
                    functions.push(function);
                    saw_function = true;
                }
            } else {
                self.error_here("UC1101", "expected a top-level function declaration");
                self.synchronize_top_level();
            }
            if self.cursor == before { self.advance(); }
        }
        if let Some((_, span)) = pending_target {
            self.diagnostics.push(Diagnostic::error(
                "UC1117",
                "@target must be followed by a function declaration",
                span,
            ));
        }
        (Program { functions, imports, models }, self.diagnostics)
    }

    fn model(&mut self) -> Option<Model> {
        let start = self.advance().span;
        let (name, _) = self.expect_identifier("expected a model name")?;
        self.expect(&TokenKind::LBrace, "expected '{' after model name")?;
        let mut fields = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let (field, span) = self.expect_identifier("expected a field name")?;
            self.expect(&TokenKind::Colon, "expected ':' after field name")?;
            let ty = self.parse_type()?;
            fields.push(Parameter { name: field, span, ty });
            if !self.take(&TokenKind::Semicolon) && !self.at(&TokenKind::RBrace)
                && self.current().span.start.line == self.tokens[self.cursor - 1].span.end.line {
                self.error_here("UC1120", "separate model fields with a semicolon or newline");
                return None;
            }
        }
        let end = self.expect(&TokenKind::RBrace, "expected '}' after model fields")?.span;
        Some(Model { name, fields, span: start.join(end) })
    }

    fn import_declaration(&mut self) -> Option<Import> {
        self.expect(&TokenKind::Import, "expected 'import'")?;
        let path_token = self.advance().clone();
        let (path, span) = match path_token.kind {
            TokenKind::String(path) => (path, path_token.span),
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    "UC1114",
                    "import requires a quoted project-relative .uc path",
                    path_token.span,
                ));
                return None;
            }
        };
        self.expect(&TokenKind::Semicolon, "expected ';' after import path")?;
        Some(Import { path, source_path: None, span })
    }

    fn directive_path(&mut self, directive: &str, description: &str) -> Option<(String, Span)> {
        if self.expect(&TokenKind::LParen, "expected '(' after directive name").is_none() {
            self.synchronize_top_level();
            return None;
        }
        let path_token = self.advance().clone();
        let (path, path_span) = match path_token.kind {
            TokenKind::String(path) => (path, path_token.span),
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    "UC1112",
                    format!("@{directive} requires a quoted {description}"),
                    path_token.span,
                ));
                self.synchronize_top_level();
                return None;
            }
        };
        if self.expect(&TokenKind::RParen, "expected ')' after directive path").is_none() {
            self.synchronize_top_level();
            return None;
        }
        Some((path, path_span))
    }

    fn target_directive(&mut self) -> Option<(String, Span)> {
        if self.expect(&TokenKind::LParen, "expected '(' after @target").is_none() {
            self.synchronize_top_level();
            return None;
        }
        let token = self.advance().clone();
        let (target, span) = match token.kind {
            TokenKind::Identifier(target) => (target, token.span),
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    "UC1115",
                    "@target requires one supported backend name",
                    token.span,
                ));
                self.synchronize_top_level();
                return None;
            }
        };
        if !matches!(target.as_str(), "python" | "javascript" | "rust") {
            self.diagnostics.push(Diagnostic::error(
                "UC1115",
                format!("unsupported @target backend '{target}'; choose python, javascript, or rust"),
                span,
            ));
        }
        if self.expect(&TokenKind::RParen, "expected ')' after @target backend").is_none() {
            self.synchronize_top_level();
            return None;
        }
        Some((target, span))
    }

    fn function(
        &mut self,
        file_path: Option<(String, Span)>,
        folder_path: Option<(String, Span)>,
        target: Option<(String, Span)>,
        is_test: bool,
    ) -> Option<Function> {
        let exported = self.take(&TokenKind::Export);
        let start = self.expect(&TokenKind::Fn, "expected 'fn'")?.span;
        let (name, name_span) = self.expect_identifier("expected a function name")?;
        self.expect(&TokenKind::LParen, "expected '(' after function name")?;
        let mut parameters = Vec::new();
        if !self.at(&TokenKind::RParen) {
            loop {
                let (param_name, param_span) = self.expect_identifier("expected a parameter name")?;
                self.expect(&TokenKind::Colon, "expected ':' after parameter name")?;
                let ty = self.parse_type()?;
                parameters.push(Parameter { name: param_name, ty, span: param_span });
                if !self.take(&TokenKind::Comma) { break; }
            }
        }
        self.expect(&TokenKind::RParen, "expected ')' after parameters")?;
        let return_type = if self.take(&TokenKind::Arrow) { Some(self.parse_type()?) } else { None };
        let (body, end) = self.block()?;
        let (file_path, file_path_span) = file_path
            .map(|(path, span)| (Some(path), Some(span)))
            .unwrap_or((None, None));
        let (folder_path, folder_path_span) = folder_path
            .map(|(path, span)| (Some(path), Some(span)))
            .unwrap_or((None, None));
        let (target, target_span) = target
            .map(|(target, span)| (Some(target), Some(span)))
            .unwrap_or((None, None));
        Some(Function {
            api_path: None,
            api_post: false,
            is_test,
            name_span,
            name,
            source_path: None,
            exported,
            file_path,
            file_path_span,
            folder_path,
            folder_path_span,
            target,
            target_span,
            parameters,
            return_type,
            body,
            span: start.join(end),
        })
    }

    fn parse_type(&mut self) -> Option<Type> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::IntType => Some(Type::Int),
            TokenKind::Identifier(name) => Some(Type::Model(name.into())),
            TokenKind::FloatType => Some(Type::Float),
            TokenKind::BoolType => Some(Type::Bool),
            TokenKind::StringType => Some(Type::String),
            TokenKind::UnitType => Some(Type::Unit),
            TokenKind::ArrayType => {
                self.expect(&TokenKind::Less, "expected '<' after Array")?;
                let element = self.parse_type()?;
                if self.at(&TokenKind::GreaterEqual) {
                    let combined = self.current().clone();
                    let middle = Position {
                        offset: combined.span.start.offset + 1,
                        line: combined.span.start.line,
                        column: combined.span.start.column + 1,
                    };
                    self.tokens[self.cursor] = Token {
                        kind: TokenKind::Greater,
                        span: Span { start: combined.span.start, end: middle },
                    };
                    self.tokens.insert(self.cursor + 1, Token {
                        kind: TokenKind::Equal,
                        span: Span { start: middle, end: combined.span.end },
                    });
                }
                let end = self.expect(&TokenKind::Greater, "expected '>' after Array element type")?.span;
                match ArrayElementType::from_type(element) {
                    Some(element) => Some(Type::Array(element)),
                    None => {
                        self.diagnostics.push(Diagnostic::error(
                            "UC1102",
                            "Array elements must be primitives or named models",
                            token.span.join(end),
                        ));
                        None
                    }
                }
            }
            _ => { self.diagnostics.push(Diagnostic::error("UC1102", "expected a type (Int, Float, Bool, String, model, Array<T>, or Unit)", token.span)); None }
        }
    }

    fn block(&mut self) -> Option<(Vec<Statement>, Span)> {
        let start = self.expect(&TokenKind::LBrace, "expected '{'")?.span;
        let mut statements = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let before = self.cursor;
            if let Some(statement) = self.statement() { statements.push(statement); }
            if self.cursor == before { self.synchronize_statement(); }
        }
        let end = self.expect(&TokenKind::RBrace, "expected '}' to close block")?.span;
        Some((statements, start.join(end)))
    }

    fn statement(&mut self) -> Option<Statement> {
        if self.at(&TokenKind::Let) || self.at(&TokenKind::Var) {
            let keyword = self.advance().clone();
            let mutable = matches!(keyword.kind, TokenKind::Var);
            let (name, name_span) = self.expect_identifier("expected a variable name")?;
            let annotation = if self.take(&TokenKind::Colon) { Some(self.parse_type()?) } else { None };
            self.expect(&TokenKind::Equal, "expected '=' in variable declaration")?;
            let initializer = self.expression(1)?;
            let end = self.expect(&TokenKind::Semicolon, "expected ';' after variable declaration")?.span;
            return Some(Statement { kind: StatementKind::Let { name, name_span, annotation, mutable, initializer }, span: keyword.span.join(end) });
        }
        if self.take(&TokenKind::Return) {
            let start = self.previous().span;
            let value = if self.at(&TokenKind::Semicolon) { None } else { Some(self.expression(1)?) };
            let end = self.expect(&TokenKind::Semicolon, "expected ';' after return")?.span;
            return Some(Statement { kind: StatementKind::Return(value), span: start.join(end) });
        }
        if self.take(&TokenKind::Break) {
            let start = self.previous().span;
            let end = self.expect(&TokenKind::Semicolon, "expected ';' after break")?.span;
            return Some(Statement { kind: StatementKind::Break, span: start.join(end) });
        }
        if self.take(&TokenKind::Continue) {
            let start = self.previous().span;
            let end = self.expect(&TokenKind::Semicolon, "expected ';' after continue")?.span;
            return Some(Statement { kind: StatementKind::Continue, span: start.join(end) });
        }
        if self.take(&TokenKind::If) {
            let start = self.previous().span;
            self.expect(&TokenKind::LParen, "expected '(' after 'if'")?;
            let condition = self.expression(1)?;
            self.expect(&TokenKind::RParen, "expected ')' after condition")?;
            let (then_branch, then_span) = self.block()?;
            let (else_branch, end) = if self.take(&TokenKind::Else) {
                let (body, span) = self.block()?;
                (Some(body), span)
            } else { (None, then_span) };
            return Some(Statement { kind: StatementKind::If { condition, then_branch, else_branch }, span: start.join(end) });
        }
        if self.take(&TokenKind::While) {
            let start = self.previous().span;
            self.expect(&TokenKind::LParen, "expected '(' after 'while'")?;
            let condition = self.expression(1)?;
            self.expect(&TokenKind::RParen, "expected ')' after condition")?;
            let (body, end) = self.block()?;
            return Some(Statement { kind: StatementKind::While { condition, body }, span: start.join(end) });
        }
        if self.take(&TokenKind::For) {
            let start = self.previous().span;
            let (name, name_span) = self.expect_identifier("expected a loop variable after 'for'")?;
            self.expect(&TokenKind::In, "expected 'in' after the loop variable")?;
            let iterable = self.expression(1)?;
            let (body, end) = self.block()?;
            return Some(Statement {
                kind: StatementKind::For { name, name_span, iterable, body },
                span: start.join(end),
            });
        }
        if let TokenKind::Identifier(name) = self.current().kind.clone() {
            if self.peek_kind(1, &TokenKind::Equal) {
                let start = self.advance().span;
                self.advance();
                let value = self.expression(1)?;
                let end = self.expect(&TokenKind::Semicolon, "expected ';' after assignment")?.span;
                return Some(Statement { kind: StatementKind::Assignment { name, value }, span: start.join(end) });
            }
        }
        let expr = self.expression(1)?;
        let end = self.expect(&TokenKind::Semicolon, "expected ';' after expression")?.span;
        if !matches!(expr.kind, ExpressionKind::Call { .. }) {
            self.diagnostics.push(Diagnostic::error("UC1103", "only a function call can be used as a statement", expr.span));
        }
        Some(Statement { span: expr.span.join(end), kind: StatementKind::Call(expr) })
    }

    fn expression(&mut self, min_precedence: u8) -> Option<Expression> {
        let mut left = self.prefix()?;
        loop {
            if min_precedence <= 8 && self.take(&TokenKind::Dot) {
                let (name, name_span) = self.expect_identifier("expected a field after '.'")?;
                let span = left.span.join(name_span);
                left = Expression { kind: ExpressionKind::Field { object: Box::new(left), name, name_span }, span };
                continue;
            }
            if min_precedence <= 8 && self.take(&TokenKind::LBracket) {
                let index = self.expression(1)?;
                let end = self.expect(&TokenKind::RBracket, "expected ']' after array index")?.span;
                let span = left.span.join(end);
                left = Expression { kind: ExpressionKind::Index { array: Box::new(left), index: Box::new(index) }, span };
                continue;
            }
            let Some((op, precedence)) = self.binary_operator() else { break; };
            if precedence < min_precedence { break; }
            let op_token = self.advance().clone();
            if op.is_comparison() && is_comparison_expr(&left) {
                self.diagnostics.push(Diagnostic::error("UC1104", "comparisons and equality operators cannot be chained; add parentheses", op_token.span));
            }
            let right = self.expression(precedence + 1)?;
            let span = left.span.join(right.span);
            left = Expression { kind: ExpressionKind::Binary { left: Box::new(left), op, right: Box::new(right) }, span };
        }
        Some(left)
    }

    fn prefix(&mut self) -> Option<Expression> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Integer(value) => Some(Expression { kind: ExpressionKind::Integer(value), span: token.span }),
            TokenKind::Float(value) => Some(Expression { kind: ExpressionKind::Float(value), span: token.span }),
            TokenKind::String(value) => Some(Expression { kind: ExpressionKind::String(value), span: token.span }),
            TokenKind::True => Some(Expression { kind: ExpressionKind::Bool(true), span: token.span }),
            TokenKind::False => Some(Expression { kind: ExpressionKind::Bool(false), span: token.span }),
            TokenKind::LBracket => {
                let mut elements = Vec::new();
                if !self.at(&TokenKind::RBracket) {
                    loop {
                        elements.push(self.expression(1)?);
                        if !self.take(&TokenKind::Comma) { break; }
                    }
                }
                let end = self.expect(&TokenKind::RBracket, "expected ']' after array elements")?.span;
                Some(Expression { kind: ExpressionKind::Array(elements), span: token.span.join(end) })
            }
            TokenKind::Identifier(name) => {
                if self.take(&TokenKind::LParen) {
                    let mut arguments = Vec::new();
                    if !self.at(&TokenKind::RParen) {
                        loop {
                            arguments.push(self.expression(1)?);
                            if !self.take(&TokenKind::Comma) { break; }
                        }
                    }
                    let end = self.expect(&TokenKind::RParen, "expected ')' after arguments")?.span;
                    Some(Expression { kind: ExpressionKind::Call { name, arguments }, span: token.span.join(end) })
                } else { Some(Expression { kind: ExpressionKind::Name(name), span: token.span }) }
            }
            TokenKind::LParen => {
                let inner = self.expression(1)?;
                let end = self.expect(&TokenKind::RParen, "expected ')' after expression")?.span;
                Some(Expression { kind: ExpressionKind::Group(Box::new(inner)), span: token.span.join(end) })
            }
            TokenKind::Minus | TokenKind::Bang => {
                let op = if matches!(token.kind, TokenKind::Minus) { UnaryOperator::Negate } else { UnaryOperator::Not };
                let operand = self.expression(7)?;
                Some(Expression { span: token.span.join(operand.span), kind: ExpressionKind::Unary { op, operand: Box::new(operand) } })
            }
            _ => {
                self.diagnostics.push(Diagnostic::error("UC1105", "expected an expression", token.span));
                None
            }
        }
    }

    fn binary_operator(&self) -> Option<(BinaryOperator, u8)> {
        Some(match self.current().kind {
            TokenKind::OrOr => (BinaryOperator::Or, 1),
            TokenKind::AndAnd => (BinaryOperator::And, 2),
            TokenKind::EqualEqual => (BinaryOperator::Equal, 3),
            TokenKind::BangEqual => (BinaryOperator::NotEqual, 3),
            TokenKind::Less => (BinaryOperator::Less, 4),
            TokenKind::LessEqual => (BinaryOperator::LessEqual, 4),
            TokenKind::Greater => (BinaryOperator::Greater, 4),
            TokenKind::GreaterEqual => (BinaryOperator::GreaterEqual, 4),
            TokenKind::Plus => (BinaryOperator::Add, 5),
            TokenKind::Minus => (BinaryOperator::Subtract, 5),
            TokenKind::Star => (BinaryOperator::Multiply, 6),
            TokenKind::Slash => (BinaryOperator::Divide, 6),
            TokenKind::Percent => (BinaryOperator::Remainder, 6),
            _ => return None,
        })
    }

    fn expect_identifier(&mut self, message: &'static str) -> Option<(String, Span)> {
        let token = self.advance().clone();
        if let TokenKind::Identifier(name) = token.kind { Some((name, token.span)) }
        else { self.diagnostics.push(Diagnostic::error("UC1106", message, token.span)); None }
    }

    fn expect(&mut self, expected: &TokenKind, message: &'static str) -> Option<Token> {
        if self.at(expected) { Some(self.advance().clone()) }
        else {
            let mut diagnostic = Diagnostic::error("UC1107", message, self.current().span);
            diagnostic.expected_punctuation = match expected {
                TokenKind::Semicolon => Some(";"),
                TokenKind::RParen => Some(")"),
                TokenKind::RBracket => Some("]"),
                TokenKind::RBrace => Some("}"),
                TokenKind::Colon => Some(":"),
                TokenKind::Greater => Some(">"),
                _ => None,
            };
            self.diagnostics.push(diagnostic);
            None
        }
    }

    fn take(&mut self, expected: &TokenKind) -> bool { if self.at(expected) { self.advance(); true } else { false } }
    fn at(&self, expected: &TokenKind) -> bool { discriminant(&self.current().kind) == discriminant(expected) }
    fn peek_kind(&self, ahead: usize, expected: &TokenKind) -> bool {
        self.tokens.get(self.cursor + ahead).is_some_and(|t| discriminant(&t.kind) == discriminant(expected))
    }
    fn current(&self) -> &Token { self.tokens.get(self.cursor).unwrap_or_else(|| self.tokens.last().expect("lexer always emits EOF")) }
    fn previous(&self) -> &Token { &self.tokens[self.cursor.saturating_sub(1)] }
    fn advance(&mut self) -> &Token { let idx = self.cursor; if !self.at(&TokenKind::Eof) { self.cursor += 1; } &self.tokens[idx] }

    fn error_here(&mut self, code: &'static str, message: &'static str) {
        self.diagnostics.push(Diagnostic::error(code, message, self.current().span));
    }

    fn synchronize_statement(&mut self) {
        while !self.at(&TokenKind::Eof) && !self.at(&TokenKind::RBrace) {
            if self.take(&TokenKind::Semicolon) { return; }
            self.advance();
        }
    }

    fn synchronize_top_level(&mut self) {
        while !self.at(&TokenKind::Eof)
            && !self.at(&TokenKind::Fn)
            && !self.at(&TokenKind::Export)
            && !self.at(&TokenKind::Import)
            && !self.at(&TokenKind::At)
        {
            self.advance();
        }
    }
}

fn is_comparison_expr(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Binary { op, .. } => op.is_comparison(),
        // Parentheses finish the previous comparison and expose its Bool result.
        _ => false,
    }
}
