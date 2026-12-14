use crate::diagnostic::{Diagnostic, Position, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Identifier(String),
    Integer(String),
    Float(String),
    String(String),
    Fn,
    Let,
    Var,
    Return,
    Break,
    Continue,
    If,
    Else,
    While,
    For,
    In,
    True,
    False,
    IntType,
    FloatType,
    BoolType,
    StringType,
    ArrayType,
    UnitType,
    At,
    Import,
    Export,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Colon,
    Comma,
    Dot,
    Semicolon,
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Equal,
    EqualEqual,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    AndAnd,
    OrOr,
    Eof,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn lex(source: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    Lexer::new(source).run()
}

struct Lexer<'a> {
    source: &'a str,
    cursor: usize,
    line: usize,
    column: usize,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str) -> Self {
        Self { source, cursor: 0, line: 1, column: 1, tokens: Vec::new(), diagnostics: Vec::new() }
    }

    fn run(mut self) -> (Vec<Token>, Vec<Diagnostic>) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.advance();
                continue;
            }
            if self.starts_with("//") {
                self.skip_line_comment();
                continue;
            }
            if self.starts_with("/*") {
                self.skip_block_comment();
                continue;
            }
            let start = self.position();
            if ch.is_ascii_alphabetic() || ch == '_' {
                self.identifier(start);
            } else if ch.is_ascii_digit() {
                self.number(start);
            } else if ch == '"' {
                self.string(start);
            } else {
                self.punctuation(start);
            }
        }
        let pos = self.position();
        self.tokens.push(Token { kind: TokenKind::Eof, span: Span { start: pos, end: pos } });
        (self.tokens, self.diagnostics)
    }

    fn identifier(&mut self, start: Position) {
        let begin = self.cursor;
        self.advance();
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') { self.advance(); }
        let value = &self.source[begin..self.cursor];
        let kind = match value {
            "fn" => TokenKind::Fn,
            "let" => TokenKind::Let,
            "var" => TokenKind::Var,
            "return" => TokenKind::Return,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "import" => TokenKind::Import,
            "export" => TokenKind::Export,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "Int" => TokenKind::IntType,
            "Float" => TokenKind::FloatType,
            "Bool" => TokenKind::BoolType,
            "String" => TokenKind::StringType,
            "Array" => TokenKind::ArrayType,
            "Unit" => TokenKind::UnitType,
            _ => TokenKind::Identifier(value.to_owned()),
        };
        self.push(kind, start);
    }

    fn number(&mut self, start: Position) {
        let begin = self.cursor;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.advance(); }
        let mut is_float = false;
        if self.peek() == Some('.')
            && self.source[self.cursor..].chars().nth(1).is_some_and(|character| character.is_ascii_digit())
        {
            is_float = true;
            self.advance();
            while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.advance(); }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            self.advance();
            if matches!(self.peek(), Some('+' | '-')) { self.advance(); }
            let exponent_start = self.cursor;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.advance(); }
            if self.cursor == exponent_start {
                self.diagnostics.push(Diagnostic::error(
                    "UC1007",
                    "floating-point exponent requires at least one digit",
                    Span { start, end: self.position() },
                ));
            }
        }
        let value = self.source[begin..self.cursor].to_owned();
        self.push(if is_float { TokenKind::Float(value) } else { TokenKind::Integer(value) }, start);
    }

    fn string(&mut self, start: Position) {
        self.advance();
        let mut decoded = String::new();
        let mut closed = false;
        while let Some(ch) = self.peek() {
            if ch == '"' {
                self.advance();
                closed = true;
                break;
            }
            if ch == '\n' || ch == '\r' {
                let span = Span { start, end: self.position() };
                self.diagnostics.push(Diagnostic::error("UC1004", "string literals cannot contain an unescaped line break", span));
                break;
            }
            if ch == '\\' {
                self.advance();
                let escape_pos = self.position();
                match self.advance() {
                    Some('"') => decoded.push('"'),
                    Some('\\') => decoded.push('\\'),
                    Some('n') => decoded.push('\n'),
                    Some('r') => decoded.push('\r'),
                    Some('t') => decoded.push('\t'),
                    Some('0') => decoded.push('\0'),
                    Some(_) => self.diagnostics.push(Diagnostic::error("UC1005", "unsupported string escape", Span { start: escape_pos, end: self.position() })),
                    None => break,
                }
            } else {
                decoded.push(ch);
                self.advance();
            }
        }
        if !closed {
            self.diagnostics.push(Diagnostic::error("UC1006", "unterminated string literal", Span { start, end: self.position() }));
        }
        self.push(TokenKind::String(decoded), start);
    }

    fn punctuation(&mut self, start: Position) {
        let kind = if self.starts_with("->") { self.consume(2); Some(TokenKind::Arrow) }
        else if self.starts_with("==") { self.consume(2); Some(TokenKind::EqualEqual) }
        else if self.starts_with("!=") { self.consume(2); Some(TokenKind::BangEqual) }
        else if self.starts_with("<=") { self.consume(2); Some(TokenKind::LessEqual) }
        else if self.starts_with(">=") { self.consume(2); Some(TokenKind::GreaterEqual) }
        else if self.starts_with("&&") { self.consume(2); Some(TokenKind::AndAnd) }
        else if self.starts_with("||") { self.consume(2); Some(TokenKind::OrOr) }
        else {
            let one = match self.advance() {
                Some('(') => Some(TokenKind::LParen), Some(')') => Some(TokenKind::RParen),
                Some('[') => Some(TokenKind::LBracket), Some(']') => Some(TokenKind::RBracket),
                Some('@') => Some(TokenKind::At),
                Some('{') => Some(TokenKind::LBrace), Some('}') => Some(TokenKind::RBrace),
                Some(':') => Some(TokenKind::Colon), Some(',') => Some(TokenKind::Comma),
                Some('.') => Some(TokenKind::Dot),
                Some(';') => Some(TokenKind::Semicolon), Some('+') => Some(TokenKind::Plus),
                Some('-') => Some(TokenKind::Minus), Some('*') => Some(TokenKind::Star),
                Some('/') => Some(TokenKind::Slash), Some('%') => Some(TokenKind::Percent),
                Some('!') => Some(TokenKind::Bang), Some('=') => Some(TokenKind::Equal),
                Some('<') => Some(TokenKind::Less), Some('>') => Some(TokenKind::Greater),
                _ => None,
            };
            if one.is_none() {
                self.diagnostics.push(Diagnostic::error("UC1001", "unexpected character", Span { start, end: self.position() }));
            }
            one
        };
        if let Some(kind) = kind { self.push(kind, start); }
    }

    fn skip_line_comment(&mut self) {
        while self.peek().is_some_and(|c| c != '\n' && c != '\r') { self.advance(); }
    }

    fn skip_block_comment(&mut self) {
        let start = self.position();
        self.consume(2);
        while self.peek().is_some() && !self.starts_with("*/") { self.advance(); }
        if self.starts_with("*/") { self.consume(2); }
        else { self.diagnostics.push(Diagnostic::error("UC1002", "unterminated block comment", Span { start, end: self.position() })); }
    }

    fn push(&mut self, kind: TokenKind, start: Position) {
        self.tokens.push(Token { kind, span: Span { start, end: self.position() } });
    }

    fn position(&self) -> Position { Position { offset: self.cursor, line: self.line, column: self.column } }
    fn peek(&self) -> Option<char> { self.source[self.cursor..].chars().next() }
    fn starts_with(&self, value: &str) -> bool { self.source[self.cursor..].starts_with(value) }
    fn consume(&mut self, count: usize) { for _ in 0..count { self.advance(); } }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek()?;
        let previous_was_cr = self.cursor > 0 && self.source.as_bytes().get(self.cursor - 1) == Some(&b'\r');
        self.cursor += ch.len_utf8();
        match ch {
            '\r' => { self.line += 1; self.column = 1; }
            '\n' => {
                if !previous_was_cr { self.line += 1; }
                self.column = 1;
            }
            _ => self.column += 1,
        }
        Some(ch)
    }
}
