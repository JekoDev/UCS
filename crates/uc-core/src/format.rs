//! UC layout changes only whitespace outside literal and comment spans.
use crate::{lexer::{lex, TokenKind as K}, parser};

pub struct Edit {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

pub fn apply(source: &str, edits: &[Edit]) -> String {
    let mut formatted = String::with_capacity(source.len());
    let mut start = 0;
    for edit in edits {
        formatted.push_str(&source[start..edit.from]);
        formatted.push_str(&edit.insert);
        start = edit.to;
    }
    formatted.push_str(&source[start..]);
    formatted
}

fn ends_expression(kind: &K) -> bool {
    matches!(kind, K::Identifier(_) | K::Float(_) | K::Integer(_) | K::String(_) |
        K::True | K::False | K::RParen | K::RBracket)
}

fn separator(prev: &K, next: &K, unary: bool, generic: bool) -> &'static str {
    match (prev, next) {
        (K::Dot, _) | (_, K::Dot) => "",
        (_, K::Comma | K::Semicolon | K::Colon | K::RBracket | K::RParen) => "",
        (K::LParen | K::LBracket | K::At | K::Bang, _) => "",
        (K::Minus, _) if unary => "",
        (K::Identifier(_), K::LParen) => "",
        (_, K::LBracket) if ends_expression(prev) => "",
        (K::ArrayType, K::Less) => "",
        (K::Less, _) | (_, K::Greater) if generic => "",
        (K::LBrace, K::RBrace) => "",
        _ => " ",
    }
}

/// Sorted non-overlapping edits in UTF-8 byte coordinates, or an error for invalid syntax.
pub fn edits(source: &str, indent: &str) -> Result<Vec<Edit>, String> {
    if indent.is_empty() || indent.len() > 16 || !indent.bytes().all(|b| matches!(b, b' ' | b'\t')) {
        return Err("invalid indentation".into());
    }
    let (tokens, errors) = lex(source);
    if let Some(error) = errors.first() { return Err(error.to_string()); }
    if let Some(error) = parser::parse(&tokens).1.first() { return Err(error.to_string()); }
    let newline = if source.contains("\r\n") { "\r\n" } else { "\n" };
    let mut changes = Vec::new();
    let mut depth = 0usize;
    let mut generic = false;
    let mut unary = false;
    let mut directive = false;
    let mut from = 0;
    let mut previous = &K::Eof;
    let mut in_model = false;
    for token in &tokens {
        let next = &token.kind;
        if matches!(next, K::RBrace) { depth = depth.saturating_sub(1); }
        if depth == 0 && matches!(previous, K::Eof | K::RBrace | K::Semicolon) {
            in_model = matches!(next, K::Identifier(word) if word == "model");
        }
        let to = token.span.start.offset;
        let gap = &source[from..to];
        let eof = matches!(next, K::Eof);
        let first = matches!(previous, K::Eof);
        let empty_block = matches!((previous, next), (K::LBrace, K::RBrace));
        let line_break = !empty_block && (matches!(previous, K::Semicolon | K::LBrace)
            || (in_model && depth == 1 && gap.contains('\n') && matches!(next, K::Identifier(_))
                && matches!(previous, K::IntType | K::FloatType | K::StringType | K::BoolType | K::Greater | K::Identifier(_)))
            || matches!(next, K::RBrace) || (matches!(previous, K::RBrace) && !matches!(next, K::Else))
            || (directive && matches!(previous, K::RParen))
            || (directive && matches!(previous, K::Identifier(s) if s == "test")));
        let mut cursor = from;
        while cursor < to {
            let rest = source[cursor..to].trim_start();
            if rest.is_empty() { break; }
            let start = to - rest.len();
            let whitespace = &source[cursor..start];
            let insert = if cursor == 0 { String::new() }
                else if whitespace.contains(['\n', '\r']) {
                    let level = depth + usize::from(matches!(next, K::RBrace));
                    let blank = if whitespace.matches('\n').count() > 1 { newline } else { "" };
                    format!("{blank}{newline}{}", indent.repeat(level))
                } else { " ".into() };
            if insert != whitespace {
                changes.push(Edit { from: cursor, to: start, insert });
            }
            cursor = start + if rest.starts_with("//") {
                rest.find(['\n', '\r']).unwrap_or(rest.len())
            } else if let Some(body) = rest.strip_prefix("/*") {
                body.find("*/").ok_or("invalid block comment")? + 4
            } else {
                return Err("unrecognized trivia".into());
            };
        }
        let trailing = &source[cursor..to];
        let replacement = if cursor != from {
            if eof { newline.into() }
            else if trailing.contains(['\n', '\r']) || line_break || empty_block {
                let blank = if trailing.matches('\n').count() > 1 { newline } else { "" };
                format!("{blank}{newline}{}", indent.repeat(depth))
            } else { " ".into() }
        } else if eof {
            if first { String::new() } else { newline.into() }
        } else if first {
            String::new()
        } else if line_break {
            let blank = !matches!(next, K::RBrace) && (
                matches!(previous, K::RBrace) && depth == 0 || gap.matches('\n').count() >= 2
            );
            format!("{}{newline}{}", if blank { newline } else { "" }, indent.repeat(depth))
        } else {
            separator(previous, next, unary, generic).into()
        };
        if replacement != trailing {
            changes.push(Edit { from: cursor, to, insert: replacement });
        }
        if matches!(previous, K::RParen) || matches!(previous, K::Identifier(s) if s == "test") { directive = false; }
        if matches!(next, K::At) { directive = true; }
        if matches!(next, K::LBrace) { depth += 1; }
        if matches!(previous, K::ArrayType) && matches!(next, K::Less) { generic = true; }
        if matches!(next, K::Greater) { generic = false; }
        unary = matches!(next, K::Minus) && !ends_expression(previous);
        previous = next;
        from = token.span.end.offset;
    }
    let output = apply(source, &changes);
    let (check, errors) = lex(&output);
    if !errors.is_empty() || !tokens.iter().map(|t| &t.kind).eq(check.iter().map(|t| &t.kind)) {
        return Err("formatting would change the UC token stream".into());
    }
    Ok(changes)
}
