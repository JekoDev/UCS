use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

use uc_core::{
    ast::{BinaryOperator, Program, UnaryOperator},
    compile_for,
    diagnostic::Severity,
    lexer,
    parser,
    semantic::{self, TypedExpression, TypedExpressionKind, TypedFunction, TypedProgram, TypedStatement, TypedStatementKind},
    Target,
};

use crate::output::{self, ReversePreview};

#[path = "project_import.rs"]
mod project_import;
pub(crate) use project_import::save_baseline;

struct Proposal {
    project_sources: Option<Vec<uc_core::SourceUnit>>,
    source: String,
    function: String,
    line: usize,
    already_present: bool,
    edit_count: usize,
    edits: Vec<ProposalEdit>,
}

struct ProposalEdit {
    symbol_id: u64,
    symbol_kind: &'static str,
    symbol_name: String,
    function: String,
    source_line: usize,
    source_column: usize,
    old_uc_literal: String,
    new_uc_literal: String,
}

struct MergeConflict {
    symbol_id: u64,
    symbol_kind: &'static str,
    symbol_name: String,
    function: String,
    source_line: usize,
    source_column: usize,
    baseline_uc_literal: String,
    current_uc_literal: String,
    native_proposed_uc_literal: String,
}

struct ProposalError {
    reason: String,
    conflicts: Vec<MergeConflict>,
    diagnostics: Vec<ReverseDiagnostic>,
}

struct ReverseDiagnostic {
    code: &'static str,
    kind: &'static str,
    message: String,
    native_line: Option<usize>,
    baseline_native_line: Option<String>,
    current_native_line: Option<String>,
    function: Option<String>,
    symbol_id: Option<u64>,
}

impl ProposalError {
    fn new(reason: impl Into<String>) -> Self {
        Self::classified(reason, "UC-RV-0000", "proposal_unavailable")
    }

    fn classified(reason: impl Into<String>, code: &'static str, kind: &'static str) -> Self {
        let reason = reason.into();
        Self {
            diagnostics: vec![ReverseDiagnostic {
                code,
                kind,
                message: reason.clone(),
                native_line: None,
                baseline_native_line: None,
                current_native_line: None,
                function: None,
                symbol_id: None,
            }],
            reason,
            conflicts: Vec::new(),
        }
    }

    fn at_native_line(
        reason: impl Into<String>,
        code: &'static str,
        kind: &'static str,
        line_index: usize,
        baseline_line: &str,
        current_line: &str,
        function: Option<String>,
        symbol_id: Option<u64>,
    ) -> Self {
        let reason = reason.into();
        Self {
            diagnostics: vec![native_line_diagnostic(
                &reason,
                code,
                kind,
                line_index,
                baseline_line,
                current_line,
                function,
                symbol_id,
            )],
            reason,
            conflicts: Vec::new(),
        }
    }

    fn with_diagnostics(reason: impl Into<String>, diagnostics: Vec<ReverseDiagnostic>) -> Self {
        Self { reason: reason.into(), conflicts: Vec::new(), diagnostics }
    }

    fn for_function(reason: impl Into<String>, function: &str) -> Self {
        let mut error = Self::classified(reason, "UC-RV-0003", "ambiguous_symbol_mapping");
        if let Some(diagnostic) = error.diagnostics.first_mut() {
            diagnostic.function = Some(function.to_owned());
        }
        error
    }

    fn with_conflicts(reason: impl Into<String>, conflicts: Vec<MergeConflict>) -> Self {
        let reason = reason.into();
        Self {
            diagnostics: vec![ReverseDiagnostic {
                code: "UC-RV-0004",
                kind: "merge_conflict",
                message: reason.clone(),
                native_line: None,
                baseline_native_line: None,
                current_native_line: None,
                function: None,
                symbol_id: None,
            }],
            reason,
            conflicts,
        }
    }
}

fn native_line_diagnostic(
    message: &str,
    code: &'static str,
    kind: &'static str,
    line_index: usize,
    baseline_line: &str,
    current_line: &str,
    function: Option<String>,
    symbol_id: Option<u64>,
) -> ReverseDiagnostic {
    ReverseDiagnostic {
        code,
        kind,
        message: message.to_owned(),
        native_line: Some(line_index + 1),
        baseline_native_line: Some(baseline_line.to_owned()),
        current_native_line: Some(current_line.to_owned()),
        function,
        symbol_id,
    }
}

impl From<String> for ProposalError {
    fn from(reason: String) -> Self {
        Self::new(reason)
    }
}

impl From<&'static str> for ProposalError {
    fn from(reason: &'static str) -> Self {
        Self::new(reason)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum MappedValue {
    RustEmptyArray(String),
    Array(Vec<MappedValue>),
    Append { values: Box<MappedValue>, item: Box<MappedValue> },
    Index { value: Box<MappedValue>, index: Box<MappedValue>, string_helper: bool },
    Length { value: Box<MappedValue>, string_helper: bool },
    Integer(i64),
    Float(u64),
    String(String),
    Bool(bool),
    LocalReference { symbol_id: u64, name: String, cloned: bool },
    FunctionCall { symbol_id: u64, name: String, arguments: Vec<MappedValue> },
    Assertion { condition: Box<MappedValue>, message: Option<Box<MappedValue>> },
    Group(Box<MappedValue>),
    Unary { op: UnaryOperator, operand: Box<MappedValue> },
    Binary { op: BinaryOperator, mode: BinaryMode, left: Box<MappedValue>, right: Box<MappedValue> },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MappedSiteKey {
    Statement(ValueStatement, usize),
    Local(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ValueStatement {
    RustFloatPrint,
    RustIterable { string: bool },
    For { id: u64, name: String },
    Assignment { id: u64, name: String },
    Print,
    Call,
    Assert,
    Return,
    If,
    While,
}

impl ValueStatement {
    fn render(&self, target: Target, indentation: &str, value: &MappedValue) -> String {
        let terminator = if target == Target::Python { "" } else { ";" };
        let expression = value.native_expression(target);
        match self {
            Self::Print => format!("{indentation}_uc_print({expression}){terminator}"),
            Self::RustFloatPrint => format!("{indentation}_uc_print_float({expression});"),
            Self::RustIterable { .. } => format!("{indentation}let _uc_iterable = {expression};"),
            Self::Call | Self::Assert => format!("{indentation}{expression}{terminator}"),
            Self::Return => format!("{indentation}return {expression}{terminator}"),
            Self::For { id, name } => match target {
                Target::Python => format!("{indentation}for _uc_local_{id:016x}_{name} in {expression}:"),
                Target::JavaScript => format!("{indentation}for (const _uc_local_{id:016x}_{name} of {expression}) {{"),
                Target::Rust => unreachable!("Rust for loops map the preceding iterable binding"),
            },
            Self::Assignment { id, name } => format!("{indentation}_uc_local_{id:016x}_{name} = {expression}{terminator}"),
            Self::If | Self::While => {
                let keyword = if self == &Self::If { "if" } else { "while" };
                match target {
                    Target::Python => format!("{indentation}{keyword} {expression}:"),
                    Target::JavaScript => format!("{indentation}{keyword} ({expression}) {{"),
                    Target::Rust => format!("{indentation}{keyword} {expression} {{"),
                }
            }
        }
    }

    fn syntax_error(&self) -> &'static str {
        match self {
            Self::For { .. } | Self::RustIterable { .. } => "the edit does not match a canonical generated for loop",
            Self::RustFloatPrint => "the edit does not match a canonical generated Float print",
            Self::Assignment { .. } => "the edit does not match a canonical generated assignment",
            Self::Print => "the edit does not match canonical generated print-literal syntax or a supported print expression",
            Self::Return => "the edit does not match a canonical generated return expression",
            Self::Call => "the edit does not match a canonical generated function call",
            Self::Assert => "the edit does not match a canonical generated assertion",
            Self::If | Self::While => "the edit does not match a canonical generated condition",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinaryMode {
    JavaScriptArray,
    RustConcat,
    Infix,
    CheckedInt,
    CheckedFloat,
}

struct MappedSite {
    statement_start: usize,
    key: MappedSiteKey,
    symbol_id: u64,
    symbol_kind: &'static str,
    symbol_name: String,
    span: uc_core::diagnostic::Span,
    source_text: String,
    value: MappedValue,
    mutable: Option<bool>,
}

impl MappedValue {
    // Rust generation discards source-only parentheses. Restore the ones
    // required by UC precedence, associativity and non-chainable comparisons.
    fn uc_operand(&self, parent: Option<BinaryOperator>, right: bool) -> Option<String> {
        fn rank(op: BinaryOperator) -> u8 {
            use BinaryOperator::*;
            match op {
                Or => 1, And => 2, Equal | NotEqual => 3,
                Less | LessEqual | Greater | GreaterEqual => 4,
                Add | Subtract => 5, Multiply | Divide | Remainder => 6,
            }
        }
        let text = self.uc_expression()?;
        let Self::Binary { op, .. } = self else { return Some(text) };
        let wrap = parent.is_none_or(|outer|
            (outer.is_comparison() && op.is_comparison()) ||
            rank(*op) < rank(outer) || (right && rank(*op) == rank(outer)));
        Some(if wrap { format!("({text})") } else { text })
    }

    fn rust_operand(&self) -> String {
        let text = self.native_expression(Target::Rust);
        if matches!(self, Self::Binary { mode: BinaryMode::Infix, .. }) {
            format!("({text})")
        } else { text }
    }

    fn uc_expression(&self) -> Option<String> {
        match self {
            Self::RustEmptyArray(_) => Some("[]".to_owned()),
            Self::Array(items) => Some(format!("[{}]", items.iter()
                .map(Self::uc_expression).collect::<Option<Vec<_>>>()?.join(", "))),
            Self::Append { values, item } => Some(format!("arrayAppend({}, {})", values.uc_expression()?, item.uc_expression()?)),
            Self::Index { value, index, .. } => Some(format!("{}[{}]", value.uc_operand(None, false)?, index.uc_expression()?)),
            Self::Length { value, .. } => Some(format!("length({})", value.uc_expression()?)),
            Self::Integer(value) => Some(value.to_string()),
            Self::Float(bits) => Some(canonical_float_literal(Target::Python, *bits)),
            Self::String(value) => uc_string_literal(value),
            Self::Bool(value) => Some(value.to_string()),
            Self::LocalReference { name, .. } => Some(name.clone()),
            Self::Assertion { condition, message } => {
                let condition = condition.uc_expression()?;
                Some(match message {
                    Some(text) => format!("assert({condition}, {})", text.uc_expression()?),
                    None => format!("assert({condition})"),
                })
            }
            Self::FunctionCall { name, arguments, .. } => Some(format!(
                "{}({})",
                name,
                arguments
                    .iter()
                    .map(MappedValue::uc_expression)
                    .collect::<Option<Vec<_>>>()?
                    .join(", "),
            )),
            Self::Group(inner) => Some(format!("({})", inner.uc_expression()?)),
            Self::Unary { op, operand } => Some(format!(
                "{}{}",
                if *op == UnaryOperator::Negate { "-" } else { "!" },
                operand.uc_operand(None, false)?,
            )),
            Self::Binary { op, left, right, .. } => Some(format!(
                "{} {} {}",
                left.uc_operand(Some(*op), false)?,
                uc_binary_token(*op),
                right.uc_operand(Some(*op), true)?,
            )),
        }
    }

    fn native_expression(&self, target: Target) -> String {
        match self {
            Self::RustEmptyArray(ty) => format!("Vec::<{ty}>::new()"),
            Self::Integer(value) if *value < 0 && *value != i64::MIN => match target {
                Target::Python => format!("_uc_neg({})", value.unsigned_abs()),
                Target::JavaScript => format!("_uc_neg({}n)", value.unsigned_abs()),
                Target::Rust => format!("_uc_neg({}i64)", value.unsigned_abs()),
            },
            Self::Integer(value) => match target {
                Target::Python => value.to_string(),
                Target::JavaScript => format!("{value}n"),
                Target::Rust if *value == i64::MIN => "i64::MIN".to_owned(),
                Target::Rust => format!("{value}i64"),
            },
            Self::Float(bits) if target == Target::Rust => format!("f64::from_bits(0x{bits:016x}u64)"),
            Self::Float(bits) => canonical_float_literal(target, *bits),
            Self::String(value) => match target {
                Target::Python => python_string_literal(value),
                Target::JavaScript => javascript_string_literal(value),
                Target::Rust => format!("String::from({})", uc_string_literal(value).unwrap_or_default()),
            },
            Self::Bool(value) => match target {
                Target::Python => (if *value { "True" } else { "False" }).to_owned(),
                Target::JavaScript | Target::Rust => value.to_string(),
            },
            Self::LocalReference { symbol_id, name, cloned } =>
                format!("_uc_local_{symbol_id:016x}_{name}{}", if *cloned { ".clone()" } else { "" }),
            Self::Assertion { condition, message } => {
                let condition = condition.native_expression(target);
                match message {
                    Some(text) if target == Target::Rust => format!("_uc_assert_message({condition}, {})", text.native_expression(target)),
                    Some(text) => format!("_uc_assert({condition}, {})", text.native_expression(target)),
                    None => format!("_uc_assert({condition})"),
                }
            }
            Self::Array(items) => {
                let body = items.iter().map(|item| item.native_expression(target)).collect::<Vec<_>>().join(", ");
                match target {
                    Target::Python if items.len() == 1 => format!("({body},)"),
                    Target::Python => format!("({body})"),
                    Target::JavaScript => format!("Object.freeze([{body}])"),
                    Target::Rust => format!("vec![{body}]"),
                }
            }
            Self::Append { values, item } => {
                let values = values.native_expression(target);
                let item = item.native_expression(target);
                match target {
                    Target::Python => format!("({values} + ({item},))"),
                    Target::JavaScript => format!("Object.freeze([... {values}, {item}])"),
                    Target::Rust => format!("{{ let mut _uc_values = {values}; _uc_values.push({item}); _uc_values }}"),
                }
            }
            Self::Index { value, index, string_helper } => {
                let helper = if *string_helper { "_uc_string_index" } else { "_uc_index" };
                let borrow = if target == Target::Rust { "&" } else { "" };
                format!("{helper}({borrow}{}, {})", value.native_expression(target), index.native_expression(target))
            }
            Self::Length { value, string_helper } => {
                let helper = if target == Target::Python { "len" } else if *string_helper { "_uc_string_length" } else { "_uc_length" };
                let borrow = if target == Target::Rust && *string_helper { "&" } else { "" };
                format!("{helper}({borrow}{})", value.native_expression(target))
            }
            Self::FunctionCall { symbol_id, name, arguments } => format!(
                    "_uc_fn_{symbol_id:016x}_{name}({})",
                    arguments
                        .iter()
                        .map(|argument| argument.native_expression(target))
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
            Self::Group(inner) => format!("({})", inner.native_expression(target)),
            Self::Unary { op: UnaryOperator::Negate, operand } => {
                if matches!(operand.as_ref(), Self::Float(_)) {
                    if target == Target::Rust { format!("-{}", operand.rust_operand()) }
                    else { format!("(-{})", operand.native_expression(target)) }
                } else {
                    format!("_uc_neg({})", operand.native_expression(target))
                }
            }
            Self::Unary { op: UnaryOperator::Not, operand } => match target {
                Target::Python => format!("(not {})", operand.native_expression(target)),
                Target::JavaScript => format!("(!{})", operand.native_expression(target)),
                Target::Rust => format!("!{}", operand.rust_operand()),
            },
            Self::Binary { op, mode, left, right } => {
                if let Some(helper) = checked_binary_helper(*op, *mode) {
                    format!("{helper}({}, {})", left.native_expression(target), right.native_expression(target))
                } else if target == Target::Rust {
                    format!("{} {} {}", left.rust_operand(), native_binary_token(*op, target), right.rust_operand())
                } else {
                    format!(
                        "({} {} {})",
                        left.native_expression(target),
                        native_binary_token(*op, target),
                        right.native_expression(target),
                    )
                }
            }
        }
    }
}

fn canonical_float_literal(target: Target, bits: u64) -> String {
    let mut literal = uc_core::format_float_literal(f64::from_bits(bits))
        .expect("mapped UC Float values are finite");
    if target == Target::Python && !literal.contains('.') && !literal.contains('e') && !literal.contains('E') {
        literal.push_str(".0");
    }
    literal
}

fn merge_value<T: Clone + Eq>(baseline: &T, current: &T, proposed: &T) -> Option<T> {
    if proposed == baseline {
        Some(current.clone())
    } else if current == baseline || current == proposed {
        Some(proposed.clone())
    } else {
        None
    }
}

fn merge_mapped_value(
    baseline: &MappedValue,
    current: &MappedValue,
    proposed: &MappedValue,
) -> Option<MappedValue> {
    if proposed == baseline {
        return Some(current.clone());
    }
    if current == baseline || current == proposed {
        return Some(proposed.clone());
    }

    match (baseline, current, proposed) {
        (MappedValue::Array(b), MappedValue::Array(c), MappedValue::Array(p))
            if b.len() == c.len() && b.len() == p.len() => Some(MappedValue::Array(
                b.iter().zip(c).zip(p).map(|((old, local), native)| merge_mapped_value(old, local, native))
                    .collect::<Option<Vec<_>>>()?,
            )),
        (
            MappedValue::Append { values: b, item: bi },
            MappedValue::Append { values: c, item: ci },
            MappedValue::Append { values: p, item: pi },
        ) => Some(MappedValue::Append {
            values: Box::new(merge_mapped_value(b, c, p)?),
            item: Box::new(merge_mapped_value(bi, ci, pi)?),
        }),
        (
            MappedValue::Index { value: b, index: bi, string_helper: bs },
            MappedValue::Index { value: c, index: ci, string_helper: cs },
            MappedValue::Index { value: p, index: pi, string_helper: ps },
        ) => Some(MappedValue::Index {
            value: Box::new(merge_mapped_value(b, c, p)?),
            index: Box::new(merge_mapped_value(bi, ci, pi)?),
            string_helper: merge_value(bs, cs, ps)?,
        }),
        (
            MappedValue::Length { value: b, string_helper: bs },
            MappedValue::Length { value: c, string_helper: cs },
            MappedValue::Length { value: p, string_helper: ps },
        ) => Some(MappedValue::Length {
            value: Box::new(merge_mapped_value(b, c, p)?),
            string_helper: merge_value(bs, cs, ps)?,
        }),
        (
            MappedValue::Assertion { condition: b, message: bm },
            MappedValue::Assertion { condition: c, message: cm },
            MappedValue::Assertion { condition: p, message: pm },
        ) => Some(MappedValue::Assertion {
            condition: Box::new(merge_mapped_value(b, c, p)?),
            message: match (bm, cm, pm) {
                (Some(old), Some(local), Some(native)) => Some(Box::new(merge_mapped_value(old, local, native)?)),
                _ => merge_value(bm, cm, pm)?,
            },
        }),
        (
            MappedValue::FunctionCall { symbol_id: baseline_id, name: baseline_name, arguments: baseline_args },
            MappedValue::FunctionCall { symbol_id: current_id, name: current_name, arguments: current_args },
            MappedValue::FunctionCall { symbol_id: proposed_id, name: proposed_name, arguments: proposed_args },
        ) if baseline_id == current_id
            && baseline_id == proposed_id
            && baseline_name == current_name
            && baseline_name == proposed_name
            && baseline_args.len() == current_args.len()
            && baseline_args.len() == proposed_args.len() => Some(MappedValue::FunctionCall {
                symbol_id: *baseline_id,
                name: baseline_name.clone(),
                arguments: baseline_args
                    .iter()
                    .zip(current_args)
                    .zip(proposed_args)
                    .map(|((baseline, current), proposed)| merge_mapped_value(baseline, current, proposed))
                    .collect::<Option<Vec<_>>>()?,
            }),
        (MappedValue::Group(baseline), MappedValue::Group(current), MappedValue::Group(proposed)) => {
            Some(MappedValue::Group(Box::new(merge_mapped_value(baseline, current, proposed)?)))
        }
        (
            MappedValue::Unary { op: baseline_op, operand: baseline_operand },
            MappedValue::Unary { op: current_op, operand: current_operand },
            MappedValue::Unary { op: proposed_op, operand: proposed_operand },
        ) => Some(MappedValue::Unary {
            op: merge_value(baseline_op, current_op, proposed_op)?,
            operand: Box::new(merge_mapped_value(baseline_operand, current_operand, proposed_operand)?),
        }),
        (
            MappedValue::Binary {
                op: baseline_op,
                mode: baseline_mode,
                left: baseline_left,
                right: baseline_right,
            },
            MappedValue::Binary {
                op: current_op,
                mode: current_mode,
                left: current_left,
                right: current_right,
            },
            MappedValue::Binary {
                op: proposed_op,
                mode: proposed_mode,
                left: proposed_left,
                right: proposed_right,
            },
        ) => Some(MappedValue::Binary {
            op: merge_value(baseline_op, current_op, proposed_op)?,
            mode: merge_value(baseline_mode, current_mode, proposed_mode)?,
            left: Box::new(merge_mapped_value(baseline_left, current_left, proposed_left)?),
            right: Box::new(merge_mapped_value(baseline_right, current_right, proposed_right)?),
        }),
        _ => None,
    }
}

fn uc_binary_token(operator: BinaryOperator) -> &'static str {
    match operator {
        BinaryOperator::Add => "+",
        BinaryOperator::Subtract => "-",
        BinaryOperator::Multiply => "*",
        BinaryOperator::Divide => "/",
        BinaryOperator::Remainder => "%",
        BinaryOperator::Less => "<",
        BinaryOperator::LessEqual => "<=",
        BinaryOperator::Greater => ">",
        BinaryOperator::GreaterEqual => ">=",
        BinaryOperator::Equal => "==",
        BinaryOperator::NotEqual => "!=",
        BinaryOperator::And => "&&",
        BinaryOperator::Or => "||",
    }
}

fn native_binary_token(operator: BinaryOperator, target: Target) -> &'static str {
    match (operator, target) {
        (BinaryOperator::Equal, Target::JavaScript) => "===",
        (BinaryOperator::NotEqual, Target::JavaScript) => "!==",
        (BinaryOperator::And, Target::Python) => "and",
        (BinaryOperator::And, Target::JavaScript) => "&&",
        (BinaryOperator::Or, Target::Python) => "or",
        (BinaryOperator::Or, Target::JavaScript) => "||",
        (operator, _) => uc_binary_token(operator),
    }
}

fn checked_binary_helper(operator: BinaryOperator, mode: BinaryMode) -> Option<&'static str> {
    match (operator, mode) {
        (BinaryOperator::Equal, BinaryMode::JavaScriptArray) => Some(uc_core::JS_ARRAY_EQUAL),
        (BinaryOperator::NotEqual, BinaryMode::JavaScriptArray) => Some(uc_core::JS_ARRAY_NOT_EQUAL),
        (BinaryOperator::Add, BinaryMode::RustConcat) => Some("_uc_concat"),
        (BinaryOperator::Add, BinaryMode::CheckedInt) => Some("_uc_add"),
        (BinaryOperator::Subtract, BinaryMode::CheckedInt) => Some("_uc_sub"),
        (BinaryOperator::Multiply, BinaryMode::CheckedInt) => Some("_uc_mul"),
        (BinaryOperator::Divide, BinaryMode::CheckedInt) => Some("_uc_div"),
        (BinaryOperator::Remainder, BinaryMode::CheckedInt) => Some("_uc_rem"),
        (BinaryOperator::Add, BinaryMode::CheckedFloat) => Some("_uc_float_add"),
        (BinaryOperator::Subtract, BinaryMode::CheckedFloat) => Some("_uc_float_sub"),
        (BinaryOperator::Multiply, BinaryMode::CheckedFloat) => Some("_uc_float_mul"),
        (BinaryOperator::Divide, BinaryMode::CheckedFloat) => Some("_uc_float_div"),
        (BinaryOperator::Remainder, BinaryMode::CheckedFloat) => Some("_uc_float_rem"),
        _ => None,
    }
}

pub fn run(args: &[OsString]) -> Result<i32, String> {
    let action = args
        .first()
        .ok_or("usage: uc reverse <preview|apply|undo> <source.uc> <generated.py|js|rs> [--accept] [--json]")?
        .to_string_lossy()
        .into_owned();
    let project = args.get(1).is_some_and(|path| std::path::Path::new(path).extension().is_some_and(|ext| ext == "project"));
    if matches!(action.as_str(), "preview-undo" | "preview-finish" | "finish") && !project {
        return Err(format!("uc reverse {action} requires a project manifest"));
    }
    if !matches!(action.as_str(), "preview" | "preview-undo" | "preview-finish" | "finish" | "apply" | "undo") {
        return Err(format!("unknown reverse command '{action}'; choose preview, apply, or undo"));
    }

    if project {
        return project_import::run(&action, &args[1..]);
    }
    let mut paths = Vec::new();
    let mut json = false;
    let mut accept = false;
    for argument in &args[1..] {
        match argument.to_string_lossy().as_ref() {
            "--json" => json = true,
            "--accept" => accept = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if paths.len() < 2 => paths.push(PathBuf::from(argument)),
            _ => return Err(format!("uc reverse {action} accepts one source and one generated file")),
        }
    }
    if paths.len() != 2 {
        return Err(format!("usage: uc reverse {action} <source.uc> <generated.py|js|rs>{} [--json]", if action == "apply" { " --accept" } else { "" }));
    }
    if accept && action != "apply" {
        return Err("--accept applies only to 'uc reverse apply'".to_owned());
    }
    if action == "apply" && !accept {
        return Err("uc reverse apply requires explicit --accept; preview the proposal first".to_owned());
    }

    let source_path = &paths[0];
    let native_path = &paths[1];
    if action == "undo" {
        return run_undo(source_path, native_path, json);
    }
    let preview = output::reverse_preview(source_path, native_path)?;
    if action == "apply" {
        return run_apply(source_path, native_path, preview, json);
    }

    let proposal_result = if preview.native_changed {
        Some(propose_mapped_edits(&preview))
    } else {
        None
    };
    let proposal = proposal_result.as_ref().and_then(|result| result.as_ref().ok());
    let proposal_error = proposal_result.as_ref().and_then(|result| result.as_ref().err());
    let reason = proposal_error.map(|error| error.reason.as_str());
    let state = match (preview.source_changed, preview.native_changed) {
        (false, false) => "clean",
        (true, false) => "uc_changed",
        (false, true) => "native_changed",
        (true, true) => "both_changed",
    };

    if json {
        let proposal_json = proposal
            .map(|proposal| format!("\"{}\"", json_escape(&proposal.source)))
            .unwrap_or_else(|| "null".to_owned());
        let reason_json = reason
            .map(|reason| format!("\"{}\"", json_escape(reason)))
            .unwrap_or_else(|| "null".to_owned());
        let edits_json = proposal
            .map(proposal_edits_json)
            .unwrap_or_else(|| "[]".to_owned());
        let conflicts_json = proposal_error
            .map(proposal_conflicts_json)
            .unwrap_or_else(|| "[]".to_owned());
        let diagnostics_json = proposal_error
            .map(proposal_diagnostics_json)
            .unwrap_or_else(|| "[]".to_owned());
        println!(
            "{{\"target\":\"{}\",\"source\":\"{}\",\"native\":\"{}\",\"source_changed\":{},\"native_changed\":{},\"state\":\"{}\",\"proposal_available\":{},\"proposal_edit_count\":{},\"proposal_edits\":{},\"conflicts\":{},\"diagnostics\":{},\"proposal\":{},\"reason\":{},\"writes\":false}}",
            preview.target.name(),
            json_escape(&source_path.to_string_lossy()),
            json_escape(&native_path.to_string_lossy()),
            preview.source_changed,
            preview.native_changed,
            state,
            proposal.is_some(),
            proposal.map(|proposal| proposal.edit_count).unwrap_or(0),
            edits_json,
            conflicts_json,
            diagnostics_json,
            proposal_json,
            reason_json,
        );
    } else {
        println!("Reverse preview ({}, read-only)", preview.target.name());
        println!("  source: {}", source_path.display());
        println!("  native: {}", native_path.display());
        match state {
            "clean" => println!("  result: no changes since the recorded baseline"),
            "uc_changed" => println!("  result: UC changed; {} still matches the recorded baseline. Regenerate to publish UC edits.", preview.target.name()),
            "native_changed" => println!("  result: {} changed since the recorded baseline.", preview.target.name()),
            _ => println!("  result: both files changed since the recorded baseline."),
        }
        if let Some(proposal) = proposal {
            if proposal.already_present {
                println!("  merge: UC already contains all {} supported mapped edit(s) in '{}'", proposal.edit_count, proposal.function);
            } else {
                println!("  proposal: update {} mapped value(s) in '{}' near UC line {}", proposal.edit_count, proposal.function, proposal.line);
                print_proposal_edits(proposal);
                print_source_diff(&preview.source, &proposal.source);
            }
        } else if let Some(reason) = reason {
            println!("  proposal unavailable: {reason}");
            if let Some(error) = proposal_error {
                print_proposal_conflicts(error);
                print_proposal_diagnostics(error);
            }
        }
        println!("  writes: false");
    }
    Ok(0)
}

fn run_apply(
    source_path: &PathBuf,
    native_path: &PathBuf,
    preview: ReversePreview,
    json: bool,
) -> Result<i32, String> {
    if !preview.native_changed {
        return Err(format!("{} output has no changes against its recorded baseline; there is no proposal to apply", preview.target.name()));
    }
    let proposal = propose_mapped_edits(&preview)
        .map_err(|error| format!("no safe UC proposal is available: {}", error.reason))?;
    if proposal.already_present {
        if json {
            println!(
                "{{\"action\":\"apply\",\"target\":\"{}\",\"proposal_applied\":false,\"already_present\":true,\"edit_count\":{},\"writes\":false}}",
                preview.target.name(),
                proposal.edit_count,
            );
        } else {
            println!("The supported {} mapped edit is already present in UC; no files were written.", preview.target.name());
        }
        return Ok(0);
    }
    let result = output::apply_reverse_proposal(
        source_path,
        native_path,
        &preview.source,
        &preview.native,
        proposal.source.as_bytes(),
    )?;
    if json {
        println!(
            "{{\"action\":\"apply\",\"target\":\"{}\",\"proposal_applied\":true,\"edit_count\":{},\"checkpoint\":\"{}\",\"writes\":true}}",
            preview.target.name(),
            proposal.edit_count,
            json_escape(&result.checkpoint_path.to_string_lossy()),
        );
        if let Some(path) = result.backup_warning {
            eprintln!("uc: temporary source backup remains: {}", path.display());
        }
    } else {
        println!("Applied {} supported {} mapped edit(s) to {}", proposal.edit_count, preview.target.name(), source_path.display());
        println!("  undo checkpoint: {}", result.checkpoint_path.display());
        if let Some(path) = result.backup_warning {
            eprintln!("uc: temporary source backup remains: {}", path.display());
        }
    }
    Ok(0)
}

fn run_undo(source_path: &PathBuf, native_path: &PathBuf, json: bool) -> Result<i32, String> {
    let result = output::undo_reverse_proposal(source_path, native_path)?;
    let target = crate::output::target_for_native_path(native_path)?;
    if json {
        println!(
            "{{\"action\":\"undo\",\"target\":\"{}\",\"source_restored\":{},\"already_restored\":{},\"checkpoint\":\"{}\",\"writes\":{}}}",
            target.name(),
            !result.already_restored,
            result.already_restored,
            json_escape(&result.checkpoint_path.to_string_lossy()),
            !result.already_restored,
        );
        if let Some(warning) = result.warning {
            eprintln!("uc: {warning}");
        }
    } else if result.already_restored {
        println!("UC source was already restored; removed undo checkpoint {}", result.checkpoint_path.display());
    } else {
        println!("Restored UC source from undo checkpoint {}", result.checkpoint_path.display());
        if let Some(warning) = result.warning {
            eprintln!("uc: {warning}");
        }
    }
    Ok(0)
}

fn collect_native_line_diagnostics(
    changed_lines: &[usize],
    baseline_lines: &[&str],
    current_lines: &[&str],
    typed: &TypedProgram,
    target: Target,
) -> Vec<ReverseDiagnostic> {
    let mut diagnostics = Vec::new();
    for &line_index in changed_lines {
        let baseline_line = baseline_lines[line_index];
        let current_line = current_lines[line_index];
        let Some((baseline_symbol_id, baseline_function)) =
            generated_function_identity(&baseline_lines[..line_index], baseline_line)
        else {
            diagnostics.push(native_line_diagnostic(
                "changed line is not inside a generated UC function",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                None,
                None,
            ));
            continue;
        };
        let Some((current_symbol_id, current_function)) =
            generated_function_identity(&current_lines[..line_index], current_line)
        else {
            diagnostics.push(native_line_diagnostic(
                "changed line is not inside a generated UC function",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(baseline_symbol_id),
            ));
            continue;
        };
        if baseline_symbol_id != current_symbol_id || baseline_function != current_function {
            diagnostics.push(native_line_diagnostic(
                "the changed line moved between generated UC symbols",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(baseline_symbol_id),
            ));
            continue;
        }

        let baseline_indent = baseline_line.len() - baseline_line.trim_start().len();
        let current_indent = current_line.len() - current_line.trim_start().len();
        if baseline_indent != current_indent {
            diagnostics.push(native_line_diagnostic(
                "the generated-code edit changed indentation outside the supported mapping",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(baseline_symbol_id),
            ));
            continue;
        }
        let indentation = &baseline_line[..baseline_indent];
        if let Some((kind, old_value, new_value)) = parse_statement_edit(baseline_lines, line_index, current_line, target) {
            if !function_calls_resolve_to_typed_symbols(&new_value, typed) {
                diagnostics.push(native_line_diagnostic(
                    "a native function call has no matching unique UC function symbol ID",
                    "UC-RV-0003",
                    "ambiguous_symbol_mapping",
                    line_index,
                    baseline_line,
                    current_line,
                    Some(baseline_function),
                    Some(baseline_symbol_id),
                ));
                continue;
            }
            if baseline_line != kind.render(target, indentation, &old_value)
                || current_line != kind.render(target, indentation, &new_value)
                || old_value == new_value
            {
                diagnostics.push(native_line_diagnostic(
                    kind.syntax_error(),
                    "UC-RV-0001",
                    "unsupported_native_syntax",
                    line_index,
                    baseline_line,
                    current_line,
                    Some(baseline_function),
                    Some(baseline_symbol_id),
                ));
            }
            continue;
        }

        let (Some(old_local), Some(new_local)) = (
            parse_generated_local_statement(baseline_line, target),
            parse_generated_local_statement(current_line, target),
        ) else {
            diagnostics.push(native_line_diagnostic(
                "the changed line is outside the supported statement or local initializer syntax",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(baseline_symbol_id),
            ));
            continue;
        };
        if old_local.symbol_id != new_local.symbol_id
            || old_local.name != new_local.name
            || old_local.mutable != new_local.mutable
        {
            diagnostics.push(native_line_diagnostic(
                "the changed local line has a different symbol identity or declaration kind",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(old_local.symbol_id),
            ));
            continue;
        }
        if !function_calls_resolve_to_typed_symbols(&new_local.value, typed) {
            diagnostics.push(native_line_diagnostic(
                "a native function call has no matching unique UC function symbol ID",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(old_local.symbol_id),
            ));
            continue;
        }
        if old_local.value == new_local.value {
            diagnostics.push(native_line_diagnostic(
                "the native local line changed without a mapped expression change",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(old_local.symbol_id),
            ));
            continue;
        }
        let declaration_is_canonical = baseline_line
            == native_local_statement(
                target,
                indentation,
                old_local.symbol_id,
                &old_local.name,
                old_local.mutable.unwrap_or(false),
                &old_local.value,
            )
            && current_line
                == native_local_statement(
                    target,
                    indentation,
                    new_local.symbol_id,
                    &new_local.name,
                    new_local.mutable.unwrap_or(false),
                    &new_local.value,
                );
        if !declaration_is_canonical {
            diagnostics.push(native_line_diagnostic(
                "the changed local initializer is not canonical generated syntax",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(old_local.symbol_id),
            ));
            continue;
        }

    }
    diagnostics
}

fn propose_mapped_edits(preview: &ReversePreview) -> Result<Proposal, ProposalError> {
    propose_edits(preview, None)
}

fn propose_edits(
    preview: &ReversePreview,
    project: Option<(&[uc_core::SourceUnit], &[uc_core::SourceUnit])>,
) -> Result<Proposal, ProposalError> {
    let baseline_source = utf8(&preview.source_baseline, "UC baseline")?;
    let current_source = utf8(&preview.source, "current UC source")?;
    let baseline_native = utf8(&preview.native_baseline, "generated-code baseline")?;
    let current_native = utf8(&preview.native, "current generated output")?;
    let baseline_lines: Vec<_> = baseline_native.lines().collect();
    let current_lines: Vec<_> = current_native.lines().collect();
    if baseline_lines.len() != current_lines.len() {
        return Err(ProposalError::classified(
            format!(
                "the generated file changed its line count from {} to {}; this pilot accepts in-place edits only",
                baseline_lines.len(),
                current_lines.len(),
            ),
            "UC-RV-0002",
            "native_layout_changed",
        ));
    }
    let changed_lines: Vec<_> = baseline_lines
        .iter()
        .zip(&current_lines)
        .enumerate()
        .filter_map(|(index, (baseline, current))| (baseline != current).then_some(index))
        .collect();
    if changed_lines.is_empty() {
        return Err(ProposalError::classified(
            "native output bytes changed without an in-place mapped line change; formatting-only edits are outside this pilot",
            "UC-RV-0002",
            "native_layout_changed",
        ));
    }
    let baseline_typed = if let Some((units, _)) = project {
        uc_core::analyze_sources(units, false, preview.target).0.ok_or("project source analysis failed")?
    } else {
        checked_program(&parse_uc(baseline_source)?, preview.target, "baseline")?
    };
    let origins = uc_core::source_map::verified_line_origins(&baseline_typed, preview.target, baseline_native)
        .ok_or_else(|| ProposalError::classified(
            "the current compiler cannot reproduce the native baseline for source mapping",
            "UC-RV-0003", "ambiguous_symbol_mapping",
        ))?;
    let changed_typed = if preview.source_changed {
        Some(if let Some((_, units)) = project {
            uc_core::analyze_sources(units, false, preview.target).0.ok_or("current project source analysis failed")?
        } else {
            checked_program(&parse_uc(current_source)?, preview.target, "current")?
        })
    } else { None };
    let current_typed = changed_typed.as_ref().unwrap_or(&baseline_typed);
    let line_diagnostics = collect_native_line_diagnostics(
        &changed_lines,
        &baseline_lines,
        &current_lines,
        &baseline_typed,
        preview.target,
    );
    if !line_diagnostics.is_empty() {
        return Err(ProposalError::with_diagnostics(
            format!("{} changed native line(s) could not be mapped safely", line_diagnostics.len()),
            line_diagnostics,
        ));
    }
    struct NativeEdit {
        key: MappedSiteKey,
        symbol_id: u64,
        symbol_kind: &'static str,
        symbol_name: String,
        function: String,
        old_value: MappedValue,
        new_value: MappedValue,
        mutable: Option<bool>,
    }
    let mut edits = Vec::with_capacity(changed_lines.len());
    for line_index in changed_lines {
        let baseline_line = baseline_lines[line_index];
        let current_line = current_lines[line_index];
        let (baseline_symbol_id, baseline_function) =
            generated_function_identity(&baseline_lines[..line_index], baseline_line)
            .ok_or_else(|| ProposalError::at_native_line(
                "changed line is not inside a generated UC function",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                None,
                None,
            ))?;
        let (current_symbol_id, current_function) =
            generated_function_identity(&current_lines[..line_index], current_line)
            .ok_or_else(|| ProposalError::at_native_line(
                "changed line is not inside a generated UC function",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(baseline_symbol_id),
            ))?;
        if baseline_symbol_id != current_symbol_id || baseline_function != current_function {
            return Err(ProposalError::at_native_line(
                "the changed line moved between generated UC symbols",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function),
                Some(baseline_symbol_id),
            ));
        }
        let old_indent = baseline_line.len() - baseline_line.trim_start().len();
        let new_indent = current_line.len() - current_line.trim_start().len();
        if old_indent != new_indent {
            return Err(ProposalError::at_native_line(
                "the generated-code edit changed indentation outside the supported mapping",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(baseline_symbol_id),
            ));
        }
        let indentation = &baseline_line[..old_indent];
        if let Some((kind, old_value, new_value)) = parse_statement_edit(&baseline_lines, line_index, current_line, preview.target) {
            if baseline_line != kind.render(preview.target, indentation, &old_value)
                || current_line != kind.render(preview.target, indentation, &new_value)
            {
                return Err(ProposalError::at_native_line(
                    kind.syntax_error(),
                    "UC-RV-0001",
                    "unsupported_native_syntax",
                    line_index,
                    baseline_line,
                    current_line,
                    Some(baseline_function.clone()),
                    Some(baseline_symbol_id),
                ));
            }
            if old_value == new_value {
                return Err(ProposalError::new("no supported statement expression change was found"));
            }
            let sites = find_mapped_sites(
                baseline_source,
                &baseline_typed,
                &baseline_function,
                preview.target,
            )?;
            let matching: Vec<_> = sites
                .iter()
                .filter(|site| matches!(&site.key, MappedSiteKey::Statement(site_kind, _) if site_kind == &kind)
                    && site.value == old_value && origins.get(&line_index) == Some(&site.statement_start))
                .collect();
            if matching.len() != 1 {
                return Err(ProposalError::at_native_line(
                    "a generated expression has no unique matching UC statement in the baseline",
                    "UC-RV-0003",
                    "ambiguous_symbol_mapping",
                    line_index,
                    baseline_line,
                    current_line,
                    Some(baseline_function.clone()),
                    Some(baseline_symbol_id),
                ));
            }
            if matching[0].symbol_id != baseline_symbol_id {
                return Err(ProposalError::at_native_line(
                    "the generated statement does not match the baseline UC function identity",
                    "UC-RV-0003",
                    "ambiguous_symbol_mapping",
                    line_index,
                    baseline_line,
                    current_line,
                    Some(baseline_function.clone()),
                    Some(baseline_symbol_id),
                ));
            }
            edits.push(NativeEdit {
                key: matching[0].key.clone(),
                symbol_id: matching[0].symbol_id,
                symbol_kind: matching[0].symbol_kind,
                symbol_name: matching[0].symbol_name.clone(),
                function: baseline_function,
                old_value,
                new_value,
                mutable: None,
            });
            continue;
        }

        let old_local = parse_generated_local_statement(baseline_line, preview.target)
            .ok_or_else(|| ProposalError::at_native_line(
                "a changed baseline line is not a mapped statement or local initializer",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(baseline_symbol_id),
            ))?;
        let new_local = parse_generated_local_statement(current_line, preview.target)
            .ok_or_else(|| ProposalError::at_native_line(
                "a changed line uses syntax outside the supported statement or local initializer mapping",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(baseline_symbol_id),
            ))?;
        if old_local.symbol_id != new_local.symbol_id
            || old_local.name != new_local.name
            || old_local.mutable != new_local.mutable
        {
            return Err(ProposalError::at_native_line(
                "the generated local edit changed its symbol identity or declaration kind",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(baseline_symbol_id),
            ));
        }
        if old_local.value == new_local.value {
            return Err(ProposalError::new("no supported local-initializer change was found"));
        }
        let sites = find_mapped_sites(
            baseline_source,
            &baseline_typed,
            &baseline_function,
            preview.target,
        )?;
        let site = sites
            .iter()
            .find(|site| site.key == MappedSiteKey::Local(old_local.symbol_id)
                && origins.get(&line_index) == Some(&site.statement_start))
            .ok_or_else(|| ProposalError::at_native_line(
                "a generated local initializer has no matching UC variable symbol in the baseline",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(old_local.symbol_id),
            ))?;
        if site.symbol_name != old_local.name
            || site.value != old_local.value
            || find_unique_typed_function(&baseline_typed, &baseline_function).map(|function| function.id.0)
                != Some(baseline_symbol_id)
            || old_local.mutable.is_some_and(|mutable| site.mutable != Some(mutable))
        {
            return Err(ProposalError::at_native_line(
                "the generated local initializer does not match the baseline UC symbol",
                "UC-RV-0003",
                "ambiguous_symbol_mapping",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(old_local.symbol_id),
            ));
        }
        if baseline_line != native_local_statement(
            preview.target,
            indentation,
            old_local.symbol_id,
            &old_local.name,
            site.mutable.unwrap_or(false),
            &old_local.value,
        ) || current_line != native_local_statement(
            preview.target,
            indentation,
            new_local.symbol_id,
            &new_local.name,
            site.mutable.unwrap_or(false),
            &new_local.value,
        ) {
            return Err(ProposalError::at_native_line(
                "the edit does not match canonical generated local-initializer syntax",
                "UC-RV-0001",
                "unsupported_native_syntax",
                line_index,
                baseline_line,
                current_line,
                Some(baseline_function.clone()),
                Some(old_local.symbol_id),
            ));
        }

        edits.push(NativeEdit {
            key: MappedSiteKey::Local(old_local.symbol_id),
            symbol_id: site.symbol_id,
            symbol_kind: site.symbol_kind,
            symbol_name: site.symbol_name.clone(),
            function: baseline_function,
            old_value: old_local.value,
            new_value: new_local.value,
            mutable: old_local.mutable.or(site.mutable),
        });
    }

    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, edit) in edits.iter().enumerate() {
        grouped.entry(edit.function.clone()).or_default().push(index);
    }
    let mut replacements = Vec::new();
    let mut native_replacements = Vec::new();
    let mut current_spans = vec![None; edits.len()];
    let mut merged_values = vec![None; edits.len()];
    let mut conflicts = Vec::new();
    let mut first_line = None;
    for (function_name, indices) in &grouped {
        let baseline_function = find_unique_typed_function(&baseline_typed, function_name)
            .ok_or_else(|| format!("the generated {} function has no unique UC baseline", preview.target.name()))?;
        let current_function = find_unique_typed_function(current_typed, function_name)
            .ok_or_else(|| ProposalError::for_function("the current UC function is missing or ambiguous", function_name))?;
        if current_function.source_path != baseline_function.source_path {
            return Err(ProposalError::for_function("the edited function moved to a different source file", function_name));
        }
        first_line.get_or_insert(current_function.span.start.line);
        let baseline_function_text = span_text(baseline_source, baseline_function.span)?;
        let current_function_text = span_text(current_source, current_function.span)?;

        let baseline_sites = find_mapped_sites(baseline_source, &baseline_typed, function_name, preview.target)?;
        let current_sites = find_mapped_sites(current_source, current_typed, function_name, preview.target)
            .map_err(|_| ProposalError::for_function("the current UC function changed its mapped-site structure; mapping is ambiguous", function_name))?;
        let baseline_by_key: BTreeMap<_, _> = baseline_sites.iter().map(|site| (&site.key, site)).collect();
        let current_by_key: BTreeMap<_, _> = current_sites.iter().map(|site| (&site.key, site)).collect();
        if baseline_by_key.len() != baseline_sites.len()
            || current_by_key.len() != current_sites.len()
            || baseline_by_key.len() != current_by_key.len()
            || baseline_by_key.keys().ne(current_by_key.keys())
        {
            return Err(ProposalError::for_function("the UC function changed its mapped-site structure; mapping is ambiguous", function_name));
        }
        let mut rendered_current_function = baseline_function_text.to_owned();
        let mut current_value_replacements = baseline_sites
            .iter()
            .map(|baseline_site| {
                let current_site = current_by_key.get(&baseline_site.key)
                    .ok_or("the current UC mapping changed symbol identity")?;
                Ok((baseline_site.span, current_site.source_text.clone()))
            })
            .collect::<Result<Vec<_>, String>>()?;
        current_value_replacements.sort_by_key(|(span, _)| std::cmp::Reverse(span.start.offset));
        for (span, literal) in current_value_replacements {
            rendered_current_function = replace_span_in_function(
                &rendered_current_function,
                baseline_function.span,
                span,
                &literal,
            )?;
        }
        if rendered_current_function != current_function_text {
            return Err(ProposalError::for_function("the UC function changed beyond mapped values; manual review is required", function_name));
        }

        for index in indices {
            let edit = &edits[*index];
            let baseline_site = baseline_by_key.get(&edit.key)
                .ok_or("the baseline UC literal no longer matches its generated mapping")?;
            let current_site = current_by_key.get(&edit.key)
                .ok_or("the current UC mapping changed symbol identity")?;
            if baseline_site.value != edit.old_value {
                return Err(ProposalError::new("the baseline UC literal no longer matches its generated mapping"));
            }
            current_spans[*index] = Some(current_site.span);
            if project.is_some() && preview.source_changed {
                native_replacements.push((baseline_site.span, edit.new_value.uc_expression()
                    .ok_or("the native expression cannot be represented in UC")?));
            }
            if let Some(merged_value) = merge_mapped_value(&edit.old_value, &current_site.value, &edit.new_value) {
                merged_values[*index] = Some(merged_value.clone());
                if merged_value != current_site.value {
                    if contains_uc_comment(&current_site.source_text) {
                        return Err(ProposalError::new("the mapped expression contains an inline comment; refusing to discard it while replacing the mapped expression"));
                    }
                    let replacement = merged_value
                        .uc_expression()
                        .ok_or("the proposed string contains a control character without a UC escape")?;
                    replacements.push((current_site.span, replacement));
                }
            } else {
                conflicts.push(MergeConflict {
                    symbol_id: edit.symbol_id,
                    symbol_kind: edit.symbol_kind,
                    symbol_name: edit.symbol_name.clone(),
                    function: edit.function.clone(),
                    source_line: current_site.span.start.line,
                    source_column: current_site.span.start.column,
                    baseline_uc_literal: edit.old_value.uc_expression()
                        .ok_or("the baseline literal cannot be represented in UC source")?,
                    current_uc_literal: current_site.value.uc_expression()
                        .ok_or("the current literal cannot be represented in UC source")?,
                    native_proposed_uc_literal: edit.new_value.uc_expression()
                        .ok_or("the proposed literal cannot be represented in UC source")?,
                });
            }
        }
    }

    if !conflicts.is_empty() {
        let reason = if conflicts.iter().any(|conflict| conflict.symbol_kind == "local") {
            "UC and generated output changed the same local initializer differently"
        } else if edits.iter().any(|edit| matches!(&edit.key, MappedSiteKey::Statement(kind, _) if kind != &ValueStatement::Print)) {
            "UC and generated output made incompatible edits to a mapped statement expression"
        } else {
            "UC and generated output changed the same print literal differently or made incompatible edits to a print expression"
        };
        return Err(ProposalError::with_conflicts(
            reason,
            conflicts,
        ));
    }

    if let Some((baseline, _)) = project.filter(|_| preview.source_changed) {
        let native_only = project_import::apply_spans(baseline, &native_replacements)?;
        if project_import::compile(&native_only, preview.target)? != current_native {
            return Err(ProposalError::new("native edits do not reproduce the selected output against the saved baseline"));
        }
    }
    let project_sources = project.map(|(_, units)| project_import::apply_spans(units, &replacements)).transpose()?;
    let proposal_source = replace_spans(current_source, replacements)?;
    let already_present = proposal_source == current_source;
    let regenerated = if let Some(units) = &project_sources {
        if project_import::joined(units) != proposal_source { return Err(ProposalError::new("project span mismatch")); }
        project_import::compile(units, preview.target)?
    } else {
        let compilation = compile_for(&proposal_source, preview.target);
        if compilation.diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
            return Err(ProposalError::new("the proposed UC edit does not pass UC static checking"));
        }
        compilation.generated_source.ok_or("UC validation produced no generated output")?
    };
    if !preview.source_changed && regenerated != current_native {
        return Err(ProposalError::new(format!("forward regeneration does not round-trip the supported {} edit exactly", preview.target.name())));
    }
    // A regenerated line elsewhere in the program can match even when a
    // name binds to a different local or UC precedence changed the tree.
    if preview.source_changed {
        let typed = if let Some(units) = &project_sources {
            uc_core::analyze_sources(units, false, preview.target).0.ok_or("merged project source analysis failed")?
        } else {
            checked_program(&parse_uc(&proposal_source)?, preview.target, "proposed")?
        };
        for (function, indices) in &grouped {
            let sites = find_mapped_sites(&proposal_source, &typed, function, preview.target)?;
            for &index in indices {
                let edit = &edits[index];
                if !sites.iter().any(|site| {
                    site.key == edit.key && site.symbol_id == edit.symbol_id
                        && Some(&site.value) == merged_values[index].as_ref()
                }) {
                    return Err(ProposalError::new("the merged statement expression changed symbol binding or expression structure"));
                }
            }
        }
    }
    for (index, edit) in edits.iter().enumerate() {
        let merged_value = merged_values[index]
            .as_ref()
            .ok_or("the mapped edit has no merged UC expression")?;
        let expected = match edit.key {
            MappedSiteKey::Statement(ref kind, _) => kind.render(preview.target, "", merged_value),
            MappedSiteKey::Local(id) => native_local_statement(
                preview.target,
                "",
                id,
                &edit.symbol_name,
                edit.mutable.unwrap_or(false),
                merged_value,
            ),
        };
        if !regenerated.lines().any(|line| line.trim() == expected.trim()) {
                return Err(ProposalError::new("forward regeneration did not preserve every proposed mapped edit"));
        }
    }
    let function = grouped.keys().cloned().collect::<Vec<_>>().join(", ");
    let proposal_edits = edits
        .iter()
        .enumerate()
        .map(|(index, edit)| {
            let old_uc_literal = edit
                .old_value
                .uc_expression()
                .ok_or("the mapped string contains a control character without a UC escape")?;
            let new_uc_literal = merged_values[index]
                .as_ref()
                .ok_or("the mapped edit has no merged UC expression")?
                .uc_expression()
                .ok_or("the proposed string contains a control character without a UC escape")?;
            Ok(ProposalEdit {
                symbol_id: edit.symbol_id,
                symbol_kind: edit.symbol_kind,
                symbol_name: edit.symbol_name.clone(),
                function: edit.function.clone(),
                source_line: current_spans[index]
                    .ok_or("the proposed UC edit has no current source location")?
                    .start
                    .line,
                source_column: current_spans[index]
                    .ok_or("the proposed UC edit has no current source location")?
                    .start
                    .column,
                old_uc_literal,
                new_uc_literal,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Proposal {
        project_sources,
        source: proposal_source,
        function,
        line: first_line.unwrap_or(1),
        already_present,
        edit_count: edits.len(),
        edits: proposal_edits,
    })
}

fn proposal_edits_json(proposal: &Proposal) -> String {
    let edits = proposal
        .edits
        .iter()
        .map(|edit| {
            format!(
                "{{\"symbol_id\":\"{:016x}\",\"symbol_kind\":\"{}\",\"symbol_name\":\"{}\",\"function\":\"{}\",\"source_line\":{},\"source_column\":{},\"old_uc_expression\":\"{}\",\"new_uc_expression\":\"{}\",\"old_uc_literal\":\"{}\",\"new_uc_literal\":\"{}\"}}",
                edit.symbol_id,
                json_escape(edit.symbol_kind),
                json_escape(&edit.symbol_name),
                json_escape(&edit.function),
                edit.source_line,
                edit.source_column,
                json_escape(&edit.old_uc_literal),
                json_escape(&edit.new_uc_literal),
                json_escape(&edit.old_uc_literal),
                json_escape(&edit.new_uc_literal),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{edits}]")
}

fn proposal_conflicts_json(error: &ProposalError) -> String {
    let conflicts = error
        .conflicts
        .iter()
        .map(|conflict| {
            format!(
                "{{\"symbol_id\":\"{:016x}\",\"symbol_kind\":\"{}\",\"symbol_name\":\"{}\",\"function\":\"{}\",\"source_line\":{},\"source_column\":{},\"baseline_uc_expression\":\"{}\",\"current_uc_expression\":\"{}\",\"native_proposed_uc_expression\":\"{}\",\"baseline_uc_literal\":\"{}\",\"current_uc_literal\":\"{}\",\"native_proposed_uc_literal\":\"{}\"}}",
                conflict.symbol_id,
                json_escape(conflict.symbol_kind),
                json_escape(&conflict.symbol_name),
                json_escape(&conflict.function),
                conflict.source_line,
                conflict.source_column,
                json_escape(&conflict.baseline_uc_literal),
                json_escape(&conflict.current_uc_literal),
                json_escape(&conflict.native_proposed_uc_literal),
                json_escape(&conflict.baseline_uc_literal),
                json_escape(&conflict.current_uc_literal),
                json_escape(&conflict.native_proposed_uc_literal),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{conflicts}]")
}

fn proposal_diagnostics_json(error: &ProposalError) -> String {
    let diagnostics = error
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let native_line = diagnostic.native_line
                .map(|line| line.to_string())
                .unwrap_or_else(|| "null".to_owned());
            let symbol_id = diagnostic.symbol_id
                .map(|id| format!("\"{id:016x}\""))
                .unwrap_or_else(|| "null".to_owned());
            format!(
                "{{\"code\":\"{}\",\"kind\":\"{}\",\"message\":\"{}\",\"native_line\":{},\"baseline_native_line\":{},\"current_native_line\":{},\"function\":{},\"symbol_id\":{}}}",
                json_escape(diagnostic.code),
                json_escape(diagnostic.kind),
                json_escape(&diagnostic.message),
                native_line,
                json_optional_string(&diagnostic.baseline_native_line),
                json_optional_string(&diagnostic.current_native_line),
                json_optional_string(&diagnostic.function),
                symbol_id,
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{diagnostics}]")
}

fn json_optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map(|value| format!("\"{}\"", json_escape(value)))
        .unwrap_or_else(|| "null".to_owned())
}

fn print_proposal_edits(proposal: &Proposal) {
    for edit in &proposal.edits {
        let label = if edit.symbol_kind == "function" {
            format!("{}#{:016x}", edit.function, edit.symbol_id)
        } else {
            format!("{}.{}#{:016x}", edit.function, edit.symbol_name, edit.symbol_id)
        };
        println!("  edit: {label} at UC {}:{}: {} -> {}", edit.source_line, edit.source_column, edit.old_uc_literal, edit.new_uc_literal);
    }
}

fn print_proposal_conflicts(error: &ProposalError) {
    for conflict in &error.conflicts {
        println!(
            "  conflict: {} at UC {}:{}: baseline {} / UC {} / native proposal {}",
            if conflict.symbol_kind == "function" {
                format!("{}#{:016x}", conflict.function, conflict.symbol_id)
            } else {
                format!("{}.{}#{:016x}", conflict.function, conflict.symbol_name, conflict.symbol_id)
            },
            conflict.source_line,
            conflict.source_column,
            conflict.baseline_uc_literal,
            conflict.current_uc_literal,
            conflict.native_proposed_uc_literal,
        );
    }
}

fn print_proposal_diagnostics(error: &ProposalError) {
    for diagnostic in &error.diagnostics {
        let location = diagnostic
            .native_line
            .map(|line| format!(" at native line {line}"))
            .unwrap_or_default();
        let function = diagnostic
            .function
            .as_deref()
            .map(|function| format!(" in '{function}'"))
            .unwrap_or_default();
        println!("  diagnostic: {} [{}]{}{}", diagnostic.code, diagnostic.kind, location, function);
        if let Some(line) = &diagnostic.baseline_native_line {
            println!("    baseline: {line}");
        }
        if let Some(line) = &diagnostic.current_native_line {
            println!("    current:  {line}");
        }
    }
}



fn span_text(source: &str, span: uc_core::diagnostic::Span) -> Result<&str, String> {
    let start = span.start.offset;
    let end = span.end.offset;
    if start > end || end > source.len() || !source.is_char_boundary(start) || !source.is_char_boundary(end) {
        return Err("UC function span is invalid; refusing to create a proposal".to_owned());
    }
    Ok(&source[start..end])
}

fn contains_uc_comment(expression: &str) -> bool {
    let bytes = expression.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
            index += 1;
        } else if byte == b'/' && matches!(bytes.get(index + 1), Some(b'/') | Some(b'*')) {
            return true;
        } else {
            index += 1;
        }
    }
    false
}

fn replace_span_in_function(
    function_source: &str,
    function_span: uc_core::diagnostic::Span,
    value_span: uc_core::diagnostic::Span,
    replacement: &str,
) -> Result<String, String> {
    let relative_start = value_span.start.offset.checked_sub(function_span.start.offset)
        .ok_or("mapped UC expression is outside its function")?;
    let relative_end = value_span.end.offset.checked_sub(function_span.start.offset)
        .ok_or("mapped UC expression is outside its function")?;
    let relative_span = uc_core::diagnostic::Span {
        start: uc_core::diagnostic::Position { offset: relative_start, ..value_span.start },
        end: uc_core::diagnostic::Position { offset: relative_end, ..value_span.end },
    };
    replace_span(function_source, relative_span, replacement)
}

fn generated_function_identity(
    lines_before_change: &[&str],
    changed_line: &str,
) -> Option<(u64, String)> {
    let definition_index = lines_before_change.iter().rposition(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("def _uc_fn_") || trimmed.starts_with("function _uc_fn_") || trimmed.starts_with("fn _uc_fn_")
    })?;
    let definition = lines_before_change[definition_index];
    let definition_indent = definition.len() - definition.trim_start().len();
    let text = definition.trim_start();
    let rest = text.strip_prefix("def _uc_fn_")
        .or_else(|| text.strip_prefix("fn _uc_fn_"))
        .or_else(|| text.strip_prefix("function _uc_fn_"))?;
    if rest.len() < 18 || !rest.as_bytes()[..16].iter().all(u8::is_ascii_hexdigit) || rest.as_bytes()[16] != b'_' {
        return None;
    }
    let symbol_id = u64::from_str_radix(&rest[..16], 16).ok()?;
    let (name, _) = rest[17..].split_once('(')?;
    if name.is_empty() {
        return None;
    }
    for line in lines_before_change[definition_index + 1..].iter().copied().chain(std::iter::once(changed_line)) {
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent <= definition_indent {
            return None;
        }
    }
    Some((symbol_id, name.to_owned()))
}

fn native_local_statement(
    target: Target,
    indentation: &str,
    symbol_id: u64,
    name: &str,
    mutable: bool,
    value: &MappedValue,
) -> String {
    match target {
        Target::Python => format!("{indentation}_uc_local_{symbol_id:016x}_{name} = {}", value.native_expression(target)),
        Target::JavaScript => format!(
            "{indentation}{} _uc_local_{symbol_id:016x}_{name} = {};",
            if mutable { "let" } else { "const" },
            value.native_expression(target),
        ),
        Target::Rust => format!("{indentation}let {}_uc_local_{symbol_id:016x}_{name} = {};",
            if mutable { "mut " } else { "" }, value.native_expression(target)),
    }
}

struct ParsedLocalStatement {
    symbol_id: u64,
    name: String,
    mutable: Option<bool>,
    value: MappedValue,
}

fn parse_generated_local_statement(line: &str, target: Target) -> Option<ParsedLocalStatement> {
    let statement = line.trim_start();
    let (mutable, assignment) = match target {
        Target::Python => (None, statement),
        Target::JavaScript => {
            if let Some(assignment) = statement.strip_prefix("const ") {
                (Some(false), assignment.strip_suffix(';')?)
            } else if let Some(assignment) = statement.strip_prefix("let ") {
                (Some(true), assignment.strip_suffix(';')?)
            } else {
                return None;
            }
        }
        Target::Rust => {
            let binding = statement.strip_prefix("let ")?.strip_suffix(';')?;
            (Some(binding.starts_with("mut ")), binding.strip_prefix("mut ").unwrap_or(binding))
        }
    };
    let (generated_name, value_text) = assignment.split_once(" = ")?;
    let (symbol_id, name) = parse_generated_local_name(generated_name)?;
    Some(ParsedLocalStatement {
        symbol_id,
        name,
        mutable,
        value: parse_generated_local_value(value_text, target)?,
    })
}

fn uc_string_literal(value: &str) -> Option<String> {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\0' => output.push_str("\\0"),
            ch if ch.is_control() => return None,
            ch => output.push(ch),
        }
    }
    output.push('"');
    Some(output)
}

fn python_string_literal(value: &str) -> String {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\0' => output.push_str("\\x00"),
            ch if ch.is_control() && (ch as u32) <= 0xffff => {
                output.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch if ch.is_control() => output.push_str(&format!("\\U{:08x}", ch as u32)),
            ch => output.push(ch),
        }
    }
    output.push('"');
    output
}

fn javascript_string_literal(value: &str) -> String {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\0' => output.push_str("\\u0000"),
            '\u{2028}' => output.push_str("\\u2028"),
            '\u{2029}' => output.push_str("\\u2029"),
            ch if ch.is_control() && (ch as u32) <= 0xffff => {
                output.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch if ch.is_control() => output.push_str(&format!("\\u{{{:x}}}", ch as u32)),
            ch => output.push(ch),
        }
    }
    output.push('"');
    output
}

fn parse_statement_edit(lines: &[&str], index: usize, after: &str, target: Target) -> Option<(ValueStatement, MappedValue, MappedValue)> {
    let before = lines[index];
    // Rust evaluates the iterable on one line and selects its iterator on the next.
    // Keep that selection in the typed site key during concurrent merges.
    if target == Target::Rust && before.trim_start().starts_with("let _uc_iterable = ") {
        let header = lines.get(index + 1)?;
        let string = header.ends_with(" in _uc_iterable.chars().map(String::from) {");
        if !string && !header.ends_with(" in _uc_iterable.iter().cloned() {") { return None; }
        let parse = |line: &str| parse_generated_expression(
            line.trim_start().strip_prefix("let _uc_iterable = ")?.strip_suffix(';')?, target, 0,
        );
        return Some((ValueStatement::RustIterable { string }, parse(before)?, parse(after)?));
    }
    // Python emits the same syntax for the initial binding and subsequent writes.
    // Only the first assignment to this generated symbol is a declaration.
    if target == Target::Python && before.trim_start().starts_with("_uc_local_") {
        let (binding, _) = before.trim_start().split_once(" = ")?;
        if !lines[..index].iter().any(|line| line.trim_start().split_once(" = ").is_some_and(|(name, _)| name == binding)) {
            return None;
        }
    }
    let (kind, old) = parse_statement_value(before, target)?;
    let (new_kind, new) = parse_statement_value(after, target)?;
    (kind == new_kind).then_some((kind, old, new))
}

fn parse_statement_value(line: &str, target: Target) -> Option<(ValueStatement, MappedValue)> {
    let statement = line.trim_start();
    if let Some(header) = statement.strip_prefix("for ") {
        let (binding, iterable) = match target {
            Target::Python => header.strip_suffix(':')?.split_once(" in ")?,
            Target::JavaScript => header.strip_prefix("(const ")?.strip_suffix(") {")?.split_once(" of ")?,
            Target::Rust => return None,
        };
        let (id, name) = parse_generated_local_name(binding)?;
        return Some((ValueStatement::For { id, name }, parse_generated_expression(iterable, target, 0)?));
    }
    for (prefix, kind) in [("if ", ValueStatement::If), ("while ", ValueStatement::While)] {
        if let Some(header) = statement.strip_prefix(prefix) {
            let condition = match target {
                Target::Python => header.strip_suffix(':')?,
                Target::JavaScript => header.strip_prefix('(')?.strip_suffix(") {")?,
                Target::Rust => header.strip_suffix(" {")?,
            };
            return Some((kind, parse_generated_expression(condition, target, 0)?));
        }
    }
    let statement = if target != Target::Python {
        statement.strip_suffix(';')?
    } else {
        statement
    };
    let (kind, value) = if let Some(value) = statement.strip_prefix("_uc_print_float(").filter(|_| target == Target::Rust) {
        (ValueStatement::RustFloatPrint, value.strip_suffix(')')?)
    } else if statement.starts_with("_uc_local_") {
        let (binding, value) = statement.split_once(" = ")?;
        let (id, name) = parse_generated_local_name(binding)?;
        (ValueStatement::Assignment { id, name }, value)
    } else if let Some(value) = statement.strip_prefix("return ") {
        (ValueStatement::Return, value)
    } else if let Some(args) = statement.strip_prefix("_uc_assert(")
        .or_else(|| statement.strip_prefix("_uc_assert_message(").filter(|_| target == Target::Rust)) {
        let args = split_generated_argument_list(args.strip_suffix(')')?)?;
        let assertion = map_assertion(&args, |arg| parse_generated_expression(arg, target, 0))?;
        return Some((ValueStatement::Assert, assertion));
    } else if statement.starts_with("_uc_fn_") {
        let call = parse_generated_expression(statement, target, 0)?;
        return matches!(call, MappedValue::FunctionCall { .. }).then_some((ValueStatement::Call, call));
    } else {
        (ValueStatement::Print, statement.strip_prefix("_uc_print(")?.strip_suffix(')')?)
    };
    Some((kind, parse_generated_expression(value, target, 0)?))
}

fn map_assertion<T>(args: &[T], map: impl Fn(&T) -> Option<MappedValue>) -> Option<MappedValue> {
    let message = match args {
        [_] => None,
        [_, text] => Some(Box::new(map(text)?)),
        _ => return None,
    };
    Some(MappedValue::Assertion { condition: Box::new(map(&args[0])?), message })
}

fn parse_generated_literal(value: &str, target: Target) -> Option<MappedValue> {
    if target == Target::Rust {
        if value == "i64::MIN" { return Some(MappedValue::Integer(i64::MIN)); }
        if let Some(inner) = value.strip_prefix("String::from(\"").and_then(|v| v.strip_suffix("\")")) {
            return Some(MappedValue::String(decode_native_string(inner, target)?));
        }
        if let Some(hex) = value.strip_prefix("f64::from_bits(0x").and_then(|v| v.strip_suffix("u64)")) {
            let bits = u64::from_str_radix(hex, 16).ok()?;
            let number = f64::from_bits(bits);
            return (number.is_finite() && !number.is_sign_negative()).then_some(MappedValue::Float(bits));
        }
    }
    if value.starts_with('"') && value.ends_with('"') {
        let text = value.strip_prefix('"')?.strip_suffix('"')?;
        return Some(MappedValue::String(decode_native_string(text, target)?));
    }
    match (target, value) {
        (Target::Python, "True") | (Target::JavaScript | Target::Rust, "true") => return Some(MappedValue::Bool(true)),
        (Target::Python, "False") | (Target::JavaScript | Target::Rust, "false") => return Some(MappedValue::Bool(false)),
        _ => {}
    }
    if target != Target::Rust && !value.starts_with('-') {
        if let Ok(number) = value.parse::<f64>() {
            if number.is_finite() {
                let float = MappedValue::Float(number.to_bits());
                if float.native_expression(target) == value {
                    return Some(float);
                }
            }
        }
    }
    if let Some(magnitude) = value.strip_prefix("_uc_neg(").and_then(|value| value.strip_suffix(')')) {
        let magnitude = match target {
            Target::Python => magnitude,
            Target::JavaScript => magnitude.strip_suffix('n')?,
            Target::Rust => magnitude.strip_suffix("i64")?,
        };
        let magnitude = magnitude.parse::<u64>().ok()?;
        if magnitude == 0 || magnitude > i64::MAX as u64 {
            return None;
        }
        return Some(MappedValue::Integer(-(magnitude as i64)));
    }
    let integer_text = match target {
        Target::Python => value,
        Target::JavaScript => value.strip_suffix('n')?,
        Target::Rust => value.strip_suffix("i64")?,
    };
    let integer = integer_text.parse::<i64>().ok()?;
    if integer < 0 && integer != i64::MIN {
        return None;
    }
    (MappedValue::Integer(integer).native_expression(target) == value)
        .then_some(MappedValue::Integer(integer))
}

fn parse_generated_local_value(value: &str, target: Target) -> Option<MappedValue> {
    parse_generated_expression(value, target, 0)
}

fn parse_generated_expression(value: &str, target: Target, depth: usize) -> Option<MappedValue> {
    if depth > 64 {
        return None;
    }
    let value = value.trim();
    let parse_child = |text: &str| parse_generated_expression(text, target, depth + 1);
    if target == Target::Rust {
        // Only a single infix operator is emitted at each nesting level.
        // The canonical rendering check rejects ambiguous ungrouped edits.
        if let Some((left, op, right)) = split_generated_binary(value, target) {
            return Some(MappedValue::Binary {
                op, mode: BinaryMode::Infix,
                left: Box::new(parse_child(left)?),
                right: Box::new(parse_child(right)?),
            });
        }
        if let Some(inner) = outer_parentheses_content(value) {
            return parse_child(inner);
        }
        if let Some(operand) = value.strip_prefix('!') {
            return Some(MappedValue::Unary { op: UnaryOperator::Not, operand: Box::new(parse_child(operand)?) });
        }
    }
    if target == Target::JavaScript {
        for (prefix, op) in [(uc_core::JS_ARRAY_EQUAL, BinaryOperator::Equal),
                             (uc_core::JS_ARRAY_NOT_EQUAL, BinaryOperator::NotEqual)] {
            if let Some(call) = value.strip_prefix(prefix) {
                let (left, right) = split_generated_arguments(call.strip_prefix('(')?.strip_suffix(')')?)?;
                return Some(MappedValue::Binary { op, mode:BinaryMode::JavaScriptArray,
                    left:Box::new(parse_child(left)?), right:Box::new(parse_child(right)?) });
            }
        }
    }
    if let Some((values, item)) = split_generated_append(value, target) {
        return Some(MappedValue::Append {
            values: Box::new(parse_child(values)?),
            item: Box::new(parse_child(item)?),
        });
    }
    let array_body = match target {
        Target::Python => outer_parentheses_content(value)
            .filter(|inner| inner.is_empty() || find_top_level_separator(inner, ",").is_some())
            .map(|inner| inner.strip_suffix(',').unwrap_or(inner)),
        Target::JavaScript => value.strip_prefix("Object.freeze([").and_then(|s| s.strip_suffix("])")),
        Target::Rust => {
            if let Some(ty) = value.strip_prefix("Vec::<").and_then(|v| v.strip_suffix(">::new()")) {
                return matches!(ty, "i64" | "f64" | "bool" | "String").then(|| MappedValue::RustEmptyArray(ty.to_owned()));
            }
            value.strip_prefix("vec![").and_then(|v| v.strip_suffix(']'))
        }
    };
    if let Some(body) = array_body {
        let items = split_generated_argument_list(body)?.into_iter().map(parse_child).collect::<Option<Vec<_>>>()?;
        return Some(MappedValue::Array(items));
    }
    if let Some((helper, args)) = value.strip_suffix(')').and_then(|s| s.split_once('(')) {
        match (target, helper) {
            (_, "_uc_index") | (Target::JavaScript | Target::Rust, "_uc_string_index") => {
                let args = if target == Target::Rust { args.strip_prefix('&')? } else { args };
                let (array, index) = split_generated_arguments(args)?;
                return Some(MappedValue::Index {
                    value: Box::new(parse_child(array)?),
                    index: Box::new(parse_child(index)?),
                    string_helper: helper == "_uc_string_index",
                });
            }
            (Target::Python, "len") | (Target::JavaScript | Target::Rust, "_uc_length" | "_uc_string_length") => {
                let args = if target == Target::Rust && helper == "_uc_string_length" { args.strip_prefix('&')? } else { args };
                return Some(MappedValue::Length {
                    value: Box::new(parse_child(args)?),
                    string_helper: helper == "_uc_string_length",
                });
            }
            _ => {}
        }
    }
    if let Some(operand) = value.strip_prefix('-') {
        if let Some(MappedValue::Float(bits)) = parse_generated_literal(operand, target) {
            return Some(MappedValue::Unary {
                op: UnaryOperator::Negate,
                operand: Box::new(MappedValue::Float(bits)),
            });
        }
    }
    if let Some(inner) = value.strip_prefix("_uc_neg(").and_then(|inner| inner.strip_suffix(')')) {
        return Some(MappedValue::Unary {
            op: UnaryOperator::Negate,
            operand: Box::new(parse_generated_expression(inner, target, depth + 1)?),
        });
    }
    for (helper, operator, mode) in [
        ("_uc_concat(", BinaryOperator::Add, BinaryMode::RustConcat),
        ("_uc_add(", BinaryOperator::Add, BinaryMode::CheckedInt),
        ("_uc_sub(", BinaryOperator::Subtract, BinaryMode::CheckedInt),
        ("_uc_mul(", BinaryOperator::Multiply, BinaryMode::CheckedInt),
        ("_uc_div(", BinaryOperator::Divide, BinaryMode::CheckedInt),
        ("_uc_rem(", BinaryOperator::Remainder, BinaryMode::CheckedInt),
        ("_uc_float_add(", BinaryOperator::Add, BinaryMode::CheckedFloat),
        ("_uc_float_sub(", BinaryOperator::Subtract, BinaryMode::CheckedFloat),
        ("_uc_float_mul(", BinaryOperator::Multiply, BinaryMode::CheckedFloat),
        ("_uc_float_div(", BinaryOperator::Divide, BinaryMode::CheckedFloat),
        ("_uc_float_rem(", BinaryOperator::Remainder, BinaryMode::CheckedFloat),
    ] {
        if let Some(arguments) = value.strip_prefix(helper).and_then(|rest| rest.strip_suffix(')')) {
            if mode == BinaryMode::RustConcat && target != Target::Rust { return None; }
            let (left, right) = split_generated_arguments(arguments)?;
            return Some(MappedValue::Binary {
                op: operator,
                mode,
                left: Box::new(parse_generated_expression(left, target, depth + 1)?),
                right: Box::new(parse_generated_expression(right, target, depth + 1)?),
            });
        }
    }
    let cloned = target == Target::Rust && value.ends_with(".clone()");
    if let Some((symbol_id, name)) = parse_generated_local_name(if cloned { value.strip_suffix(".clone()")? } else { value }) {
        return Some(MappedValue::LocalReference { symbol_id, name, cloned });
    }
    if let Some(inner) = outer_parentheses_content(value) {
        if inner.starts_with('-') {
            if let Some(parsed) = parse_generated_expression(inner, target, depth + 1) {
                if matches!(&parsed, MappedValue::Unary { op: UnaryOperator::Negate, operand } if matches!(operand.as_ref(), MappedValue::Float(_)))
                    && parsed.native_expression(target) == value {
                    return Some(parsed);
                }
            }
        }
        if let Some(operand) = inner.strip_prefix("not ").filter(|_| target == Target::Python) {
            return Some(MappedValue::Unary {
                op: UnaryOperator::Not,
                operand: Box::new(parse_generated_expression(operand, target, depth + 1)?),
            });
        }
        if let Some(operand) = inner.strip_prefix('!').filter(|_| target != Target::Python) {
            return Some(MappedValue::Unary {
                op: UnaryOperator::Not,
                operand: Box::new(parse_generated_expression(operand, target, depth + 1)?),
            });
        }
        if let Some((left, operator, right)) = split_generated_binary(inner, target) {
            return Some(MappedValue::Binary {
                op: operator,
                mode: BinaryMode::Infix,
                left: Box::new(parse_generated_expression(left, target, depth + 1)?),
                right: Box::new(parse_generated_expression(right, target, depth + 1)?),
            });
        }
        return Some(MappedValue::Group(Box::new(parse_generated_expression(inner, target, depth + 1)?)));
    }
    if let Some((symbol_id, name, arguments)) = parse_generated_function_call(value) {
        return Some(MappedValue::FunctionCall {
            symbol_id,
            name,
            arguments: arguments
                .into_iter()
                .map(|argument| parse_generated_expression(argument, target, depth + 1))
                .collect::<Option<Vec<_>>>()?,
        });
    }
    parse_generated_literal(value, target)
}

fn parse_generated_function_call(value: &str) -> Option<(u64, String, Vec<&str>)> {
    let open = value.find('(')?;
    let callee = &value[..open];
    let (symbol_id, name) = parse_generated_function_name(callee)?;
    let arguments = value[open + 1..].strip_suffix(')')?;
    Some((symbol_id, name, split_generated_argument_list(arguments)?))
}

fn split_generated_argument_list(value: &str) -> Option<Vec<&str>> {
    if value.trim().is_empty() {
        return Some(Vec::new());
    }
    let mut arguments = Vec::new();
    let mut remainder = value;
    while let Some(index) = find_top_level_separator(remainder, ",") {
        let argument = remainder[..index].trim();
        if argument.is_empty() {
            return None;
        }
        arguments.push(argument);
        remainder = &remainder[index + 1..];
    }
    let final_argument = remainder.trim();
    if final_argument.is_empty() {
        return None;
    }
    arguments.push(final_argument);
    Some(arguments)
}

fn parse_generated_function_name(value: &str) -> Option<(u64, String)> {
    let rest = value.strip_prefix("_uc_fn_")?;
    if rest.len() < 18
        || !rest.as_bytes()[..16].iter().all(u8::is_ascii_hexdigit)
        || rest.as_bytes()[16] != b'_' {
        return None;
    }
    let symbol_id = u64::from_str_radix(&rest[..16], 16).ok()?;
    let name = &rest[17..];
    if name.is_empty()
        || (!name.as_bytes()[0].is_ascii_alphabetic() && name.as_bytes()[0] != b'_')
        || !name.as_bytes().iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        return None;
    }
    Some((symbol_id, name.to_owned()))
}

// Match only the compiler's value-producing append forms. Delimiters in
// strings or nested appends must not split the outer operands.
fn split_generated_append(value: &str, target: Target) -> Option<(&str, &str)> {
    let (body, separator) = match target {
        Target::Python => (outer_parentheses_content(value)?.strip_suffix(",)")?, " + ("),
        Target::JavaScript => return split_generated_arguments(
            value.strip_prefix("Object.freeze([... ")?.strip_suffix("])")?
        ),
        Target::Rust => (value.strip_prefix("{ let mut _uc_values = ")?
            .strip_suffix("); _uc_values }")?, "; _uc_values.push("),
    };
    let split = find_top_level_separator(body, separator)?;
    Some((&body[..split], &body[split + separator.len()..]))
}

fn split_generated_arguments(value: &str) -> Option<(&str, &str)> {
    let index = find_top_level_separator(value, ",")?;
    let left = value[..index].trim();
    let right = value[index + 1..].trim();
    if left.is_empty() || right.is_empty() || find_top_level_separator(right, ",").is_some() {
        return None;
    }
    Some((left, right))
}

fn split_generated_binary(value: &str, target: Target) -> Option<(&str, BinaryOperator, &str)> {
    let operators: &[(&str, BinaryOperator)] = match target {
        Target::Python => &[
            (" == ", BinaryOperator::Equal),
            (" != ", BinaryOperator::NotEqual),
            (" <= ", BinaryOperator::LessEqual),
            (" >= ", BinaryOperator::GreaterEqual),
            (" < ", BinaryOperator::Less),
            (" > ", BinaryOperator::Greater),
            (" + ", BinaryOperator::Add),
            (" - ", BinaryOperator::Subtract),
            (" * ", BinaryOperator::Multiply),
            (" / ", BinaryOperator::Divide),
            (" % ", BinaryOperator::Remainder),
            (" and ", BinaryOperator::And),
            (" or ", BinaryOperator::Or),
        ],
        Target::JavaScript => &[
            (" === ", BinaryOperator::Equal),
            (" !== ", BinaryOperator::NotEqual),
            (" <= ", BinaryOperator::LessEqual),
            (" >= ", BinaryOperator::GreaterEqual),
            (" < ", BinaryOperator::Less),
            (" > ", BinaryOperator::Greater),
            (" + ", BinaryOperator::Add),
            (" - ", BinaryOperator::Subtract),
            (" * ", BinaryOperator::Multiply),
            (" / ", BinaryOperator::Divide),
            (" % ", BinaryOperator::Remainder),
            (" && ", BinaryOperator::And),
            (" || ", BinaryOperator::Or),
        ],
        Target::Rust => &[
            (" == ", BinaryOperator::Equal), (" != ", BinaryOperator::NotEqual),
            (" <= ", BinaryOperator::LessEqual), (" >= ", BinaryOperator::GreaterEqual),
            (" < ", BinaryOperator::Less), (" > ", BinaryOperator::Greater),
            (" && ", BinaryOperator::And), (" || ", BinaryOperator::Or),
        ],
    };
    for (token, operator) in operators {
        if let Some(index) = find_top_level_separator(value, token) {
            let left = &value[..index];
            let right = &value[index + token.len()..];
            if !left.is_empty() && !right.is_empty() {
                return Some((left, *operator, right));
            }
        }
    }
    None
}

fn find_top_level_separator(value: &str, separator: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    let separator = separator.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.checked_sub(1)?,
            _ if depth == 0 && bytes[index..].starts_with(separator) => return Some(index),
            _ => {}
        }
        index += 1;
    }
    None
}

fn outer_parentheses_content(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    if bytes.first() != Some(&b'(') || bytes.last() != Some(&b')') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'(' => depth += 1,
            b')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 && index + 1 != bytes.len() {
                    return None;
                }
            }
            _ => {}
        }
    }
    (depth == 0 && !in_string).then_some(&value[1..value.len() - 1])
}

fn parse_generated_local_name(value: &str) -> Option<(u64, String)> {
    let rest = value.strip_prefix("_uc_local_")?;
    if rest.len() < 18
        || !rest.as_bytes()[..16].iter().all(u8::is_ascii_hexdigit)
        || rest.as_bytes()[16] != b'_'
    {
        return None;
    }
    let symbol_id = u64::from_str_radix(&rest[..16], 16).ok()?;
    let name = &rest[17..];
    if name.is_empty()
        || (!name.as_bytes()[0].is_ascii_alphabetic() && name.as_bytes()[0] != b'_')
        || !name.as_bytes().iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        return None;
    }
    Some((symbol_id, name.to_owned()))
}

fn decode_native_string(value: &str, target: Target) -> Option<String> {
    let mut chars = value.chars();
    let mut decoded = String::new();
    while let Some(ch) = chars.next() {
        if ch == '"' || ch.is_control() {
            return None;
        }
        if ch != '\\' {
            decoded.push(ch);
            continue;
        }
        let escaped = chars.next()?;
        match escaped {
            '"' => decoded.push('"'),
            '\\' => decoded.push('\\'),
            'n' => decoded.push('\n'),
            'r' => decoded.push('\r'),
            't' => decoded.push('\t'),
            '0' if target == Target::Rust => decoded.push('\0'),
            'x' if target == Target::Python => {
                let codepoint = parse_fixed_hex(&mut chars, 2)?;
                decoded.push(char::from_u32(codepoint)?);
            }
            'u' if target == Target::Python => {
                let codepoint = parse_fixed_hex(&mut chars, 4)?;
                decoded.push(char::from_u32(codepoint)?);
            }
            'U' if target == Target::Python => {
                let codepoint = parse_fixed_hex(&mut chars, 8)?;
                decoded.push(char::from_u32(codepoint)?);
            }
            'u' if target == Target::JavaScript => {
                let codepoint = if chars.clone().next() == Some('{') {
                    chars.next();
                    let mut digits = String::new();
                    loop {
                        let digit = chars.next()?;
                        if digit == '}' {
                            break;
                        }
                        if !digit.is_ascii_hexdigit() || digits.len() >= 6 {
                            return None;
                        }
                        digits.push(digit);
                    }
                    if digits.is_empty() {
                        return None;
                    }
                    u32::from_str_radix(&digits, 16).ok()?
                } else {
                    parse_fixed_hex(&mut chars, 4)?
                };
                decoded.push(char::from_u32(codepoint)?);
            }
            _ => return None,
        }
    }
    Some(decoded)
}

fn parse_fixed_hex(chars: &mut std::str::Chars<'_>, digits: usize) -> Option<u32> {
    let mut value = String::with_capacity(digits);
    for _ in 0..digits {
        let ch = chars.next()?;
        if !ch.is_ascii_hexdigit() {
            return None;
        }
        value.push(ch);
    }
    u32::from_str_radix(&value, 16).ok()
}

fn parse_uc(source: &str) -> Result<Program, String> {
    let (tokens, lexical_diagnostics) = lexer::lex(source);
    if lexical_diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
        return Err("UC lexer errors were found".to_owned());
    }
    let (program, parse_diagnostics) = parser::parse(&tokens);
    if parse_diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
        return Err("UC parser errors were found".to_owned());
    }
    Ok(program)
}

fn checked_program(program: &Program, target: Target, label: &str) -> Result<TypedProgram, ProposalError> {
    let selected_name = target.name();
    let selected_program = Program {
        models: program.models.clone(),
        functions: program.functions.iter()
            .filter(|function| function.target.as_deref().is_none_or(|selected| selected == selected_name))
            .cloned()
            .collect(),
        imports: program.imports.clone(),
    };
    let (typed, diagnostics) = semantic::check(&selected_program);
    if diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
        return Err(ProposalError::new(format!("the {label} UC source does not pass static checking")));
    }
    Ok(typed)
}

fn find_mapped_sites(
    source: &str,
    typed: &TypedProgram,
    function_name: &str,
    target: Target,
) -> Result<Vec<MappedSite>, String> {
    let typed_function = find_unique_typed_function(typed, function_name)
        .ok_or_else(|| format!("typed UC function '{function_name}' is missing or ambiguous"))?;
    let mut sites = Vec::new();
    let mut expressions = Vec::new();
    collect_statement_values(&typed_function.body, typed, target, &mut expressions);
    for (ordinal, (statement_start, kind, span, value)) in expressions.into_iter().enumerate() {
        sites.push(MappedSite {
            statement_start,
            key: MappedSiteKey::Statement(kind, ordinal),
            symbol_id: typed_function.id.0,
            symbol_kind: "function",
            symbol_name: typed_function.name.clone(),
            span,
            source_text: span_text(source, span)?.to_owned(),
            value,
            mutable: None,
        });
    }
    collect_typed_local_initializers(source, typed, target, &typed_function.body, &mut sites)?;
    Ok(sites)
}

fn find_unique_typed_function<'a>(typed: &'a TypedProgram, name: &str) -> Option<&'a TypedFunction> {
    let mut functions = typed.functions.iter().filter(|function| function.name == name);
    let function = functions.next()?;
    functions.next().is_none().then_some(function)
}

fn collect_typed_local_initializers(
    source: &str,
    typed: &TypedProgram,
    target: Target,
    statements: &[TypedStatement],
    sites: &mut Vec<MappedSite>,
) -> Result<(), String> {
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Let { id, name, mutable, initializer, .. } => {
                if let Some(value) = typed_initializer_value(initializer, typed, target) {
                    sites.push(MappedSite {
                        statement_start: statement.span.start.offset,
                        key: MappedSiteKey::Local(id.0),
                        symbol_id: id.0,
                        symbol_kind: "local",
                        symbol_name: name.clone(),
                        span: initializer.span,
                        source_text: span_text(source, initializer.span)?.to_owned(),
                        value,
                        mutable: Some(*mutable),
                    });
                }
            }
            TypedStatementKind::If { then_branch, else_branch, .. } => {
                collect_typed_local_initializers(source, typed, target, then_branch, sites)?;
                if let Some(else_branch) = else_branch {
                    collect_typed_local_initializers(source, typed, target, else_branch, sites)?;
                }
            }
            TypedStatementKind::While { body, .. } => collect_typed_local_initializers(source, typed, target, body, sites)?,
            TypedStatementKind::For { body, .. } => collect_typed_local_initializers(source, typed, target, body, sites)?,
            TypedStatementKind::Assignment { .. }
            | TypedStatementKind::Return(_)
            | TypedStatementKind::Break
            | TypedStatementKind::Continue
            | TypedStatementKind::Call(_) => {}
        }
    }
    Ok(())
}

fn typed_initializer_value(expression: &TypedExpression, typed: &TypedProgram, target: Target) -> Option<MappedValue> {
    // The reverse value schema cannot preserve nominal model identities.
    if expression.ty.model_dependency().is_some() { return None; }
    match &expression.kind {
        TypedExpressionKind::Integer(value) => Some(MappedValue::Integer(*value)),
        TypedExpressionKind::String(value) => Some(MappedValue::String(value.clone())),
        TypedExpressionKind::Bool(value) => Some(MappedValue::Bool(*value)),
        TypedExpressionKind::Float(bits) => Some(MappedValue::Float(*bits)),
        TypedExpressionKind::Name { name, symbol } => Some(MappedValue::LocalReference {
            symbol_id: symbol.0, name: name.clone(),
            cloned: target == Target::Rust && matches!(expression.ty, uc_core::ast::Type::String | uc_core::ast::Type::Array(_)),
        }),
        TypedExpressionKind::Construct(_) | TypedExpressionKind::Field { .. } => None,
        TypedExpressionKind::Array(items) if target == Target::Rust && items.is_empty() => {
            use uc_core::ast::{ArrayElementType, Type};
            let Type::Array(element) = &expression.ty else { return None };
            Some(MappedValue::RustEmptyArray(match element {
                ArrayElementType::Int => "i64", ArrayElementType::Float => "f64",
                ArrayElementType::Bool => "bool", ArrayElementType::String => "String",
                ArrayElementType::Model(_) => return None,
            }.to_owned()))
        }
        TypedExpressionKind::Array(items) => Some(MappedValue::Array(items.iter()
            .map(|item| typed_initializer_value(item, typed, target)).collect::<Option<Vec<_>>>()?)),
        TypedExpressionKind::Index { array, index } => Some(MappedValue::Index {
            value: Box::new(typed_initializer_value(array, typed, target)?),
            index: Box::new(typed_initializer_value(index, typed, target)?),
            string_helper: target != Target::Python && array.ty == uc_core::ast::Type::String,
        }),
        TypedExpressionKind::Call { name, arguments } if name == "arrayAppend" => {
            let [values, item] = arguments.as_slice() else { return None };
            Some(MappedValue::Append {
                values: Box::new(typed_initializer_value(values, typed, target)?),
                item: Box::new(typed_initializer_value(item, typed, target)?),
            })
        }
        TypedExpressionKind::Call { name, arguments } if name == "length" => {
            let [value] = arguments.as_slice() else { return None };
            Some(MappedValue::Length {
                value: Box::new(typed_initializer_value(value, typed, target)?),
                string_helper: target != Target::Python && value.ty == uc_core::ast::Type::String,
            })
        }
        TypedExpressionKind::Call { name, arguments } => {
            let function = find_unique_typed_function(typed, name)?;
            Some(MappedValue::FunctionCall {
                symbol_id: function.id.0,
                name: name.clone(),
                arguments: arguments
                    .iter()
                    .map(|argument| typed_initializer_value(argument, typed, target))
                    .collect::<Option<Vec<_>>>()?,
            })
        }
        TypedExpressionKind::Group(inner) if target == Target::Rust => typed_initializer_value(inner, typed, target),
        TypedExpressionKind::Group(inner) => Some(MappedValue::Group(Box::new(typed_initializer_value(inner, typed, target)?))),
        TypedExpressionKind::Unary { op: UnaryOperator::Negate, operand } if expression.ty == uc_core::ast::Type::Float => {
            let TypedExpressionKind::Float(bits) = &operand.kind else { return None };
            Some(MappedValue::Unary {
                op: UnaryOperator::Negate,
                operand: Box::new(MappedValue::Float(*bits)),
            })
        }
        TypedExpressionKind::Unary { op, operand } => Some(MappedValue::Unary {
            op: *op,
            operand: Box::new(typed_initializer_value(operand, typed, target)?),
        }),
        TypedExpressionKind::Binary { left, op, right } => Some(MappedValue::Binary {
            op: *op,
            mode: match (op, &left.ty) {
                (BinaryOperator::Equal | BinaryOperator::NotEqual, uc_core::ast::Type::Array(_))
                    if target == Target::JavaScript => BinaryMode::JavaScriptArray,
                (
                    BinaryOperator::Add
                    | BinaryOperator::Subtract
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
                    | BinaryOperator::Remainder,
                    uc_core::ast::Type::Int,
                ) => BinaryMode::CheckedInt,
                (
                    BinaryOperator::Add
                    | BinaryOperator::Subtract
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
                    | BinaryOperator::Remainder,
                    uc_core::ast::Type::Float,
                ) => BinaryMode::CheckedFloat,
                (BinaryOperator::Add, uc_core::ast::Type::String) if target == Target::Rust => BinaryMode::RustConcat,
                _ => BinaryMode::Infix,
            },
            left: Box::new(typed_initializer_value(left, typed, target)?),
            right: Box::new(typed_initializer_value(right, typed, target)?),
        }),
    }
}

fn function_calls_resolve_to_typed_symbols(value: &MappedValue, typed: &TypedProgram) -> bool {
    match value {
        MappedValue::Array(items) => items.iter().all(|item| function_calls_resolve_to_typed_symbols(item, typed)),
        MappedValue::Index { value, index, .. }
        | MappedValue::Append { values: value, item: index } => function_calls_resolve_to_typed_symbols(value, typed)
            && function_calls_resolve_to_typed_symbols(index, typed),
        MappedValue::Length { value, .. } => function_calls_resolve_to_typed_symbols(value, typed),
        MappedValue::Assertion { condition, message } => {
            function_calls_resolve_to_typed_symbols(condition, typed)
                && message.as_ref().is_none_or(|text| function_calls_resolve_to_typed_symbols(text, typed))
        }
        MappedValue::FunctionCall { symbol_id, name, arguments } => {
            find_unique_typed_function(typed, name).map(|function| function.id.0) == Some(*symbol_id)
                && arguments.iter().all(|argument| function_calls_resolve_to_typed_symbols(argument, typed))
        }
        MappedValue::Group(inner) | MappedValue::Unary { operand: inner, .. } => {
            function_calls_resolve_to_typed_symbols(inner, typed)
        }
        MappedValue::Binary { left, right, .. } => {
            function_calls_resolve_to_typed_symbols(left, typed)
                && function_calls_resolve_to_typed_symbols(right, typed)
        }
        MappedValue::Integer(_)
        | MappedValue::Float(_)
        | MappedValue::String(_)
        | MappedValue::Bool(_)
        | MappedValue::RustEmptyArray(_)
        | MappedValue::LocalReference { .. } => true,
    }
}

fn collect_statement_values(
    statements: &[TypedStatement],
    typed: &TypedProgram,
    target: Target,
    values: &mut Vec<(usize, ValueStatement, uc_core::diagnostic::Span, MappedValue)>,
) {
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Return(Some(expression)) => {
                if let Some(value) = typed_initializer_value(expression, typed, target) {
                    values.push((statement.span.start.offset, ValueStatement::Return, expression.span, value));
                }
            }
            TypedStatementKind::Call(call) => {
                let TypedExpressionKind::Call { name, arguments } = &call.kind else { continue };
                if name == "print" {
                    let [argument] = arguments.as_slice() else { continue };
                    if let Some(value) = typed_initializer_value(argument, typed, target) {
                        let kind = if target == Target::Rust && argument.ty == uc_core::ast::Type::Float {
                            ValueStatement::RustFloatPrint
                        } else { ValueStatement::Print };
                        values.push((statement.span.start.offset, kind, argument.span, value));
                    }
                } else if name == "assert" {
                    if let Some(value) = map_assertion(arguments, |arg| typed_initializer_value(arg, typed, target)) {
                        values.push((statement.span.start.offset, ValueStatement::Assert, call.span, value));
                    }
                } else if let Some(value @ MappedValue::FunctionCall { .. }) = typed_initializer_value(call, typed, target) {
                    values.push((statement.span.start.offset, ValueStatement::Call, call.span, value));
                }
            }
            TypedStatementKind::If { condition, then_branch, else_branch } => {
                if let Some(value) = typed_initializer_value(condition, typed, target) {
                    values.push((statement.span.start.offset, ValueStatement::If, condition.span, value));
                }
                collect_statement_values(then_branch, typed, target, values);
                if let Some(branch) = else_branch {
                    collect_statement_values(branch, typed, target, values);
                }
            }
            TypedStatementKind::While { condition, body } => {
                if let Some(value) = typed_initializer_value(condition, typed, target) {
                    values.push((statement.span.start.offset, ValueStatement::While, condition.span, value));
                }
                collect_statement_values(body, typed, target, values);
            }
            TypedStatementKind::Assignment { id, name, value } => {
                if let Some(mapped) = typed_initializer_value(value, typed, target) {
                    values.push((statement.span.start.offset, ValueStatement::Assignment { id: id.0, name: name.clone() }, value.span, mapped));
                }
            }
            TypedStatementKind::For { id, name, iterable, body, .. } => {
                if let Some(mapped) = typed_initializer_value(iterable, typed, target) {
                    let kind = if target == Target::Rust { ValueStatement::RustIterable { string: iterable.ty == uc_core::ast::Type::String } }
                        else { ValueStatement::For { id: id.0, name: name.clone() } };
                    values.push((statement.span.start.offset, kind, iterable.span, mapped));
                }
                collect_statement_values(body, typed, target, values);
            }
            _ => {}
        }
    }
}

fn replace_span(source: &str, span: uc_core::diagnostic::Span, replacement: &str) -> Result<String, String> {
    let start = span.start.offset;
    let end = span.end.offset;
    if start > end || end > source.len() || !source.is_char_boundary(start) || !source.is_char_boundary(end) {
        return Err("UC source span is invalid; refusing to create a proposal".to_owned());
    }
    let mut result = String::with_capacity(source.len() + replacement.len());
    result.push_str(&source[..start]);
    result.push_str(replacement);
    result.push_str(&source[end..]);
    Ok(result)
}

fn replace_spans(
    source: &str,
    mut replacements: Vec<(uc_core::diagnostic::Span, String)>,
) -> Result<String, String> {
    replacements.sort_by_key(|(span, _)| std::cmp::Reverse(span.start.offset));
    let mut previous_start = source.len();
    let mut result = source.to_owned();
    for (span, replacement) in replacements {
        if span.end.offset > previous_start {
            return Err("mapped UC expression edits overlap; refusing to create a proposal".to_owned());
        }
        result = replace_span(&result, span, &replacement)?;
        previous_start = span.start.offset;
    }
    Ok(result)
}

fn utf8<'a>(bytes: &'a [u8], label: &str) -> Result<&'a str, String> {
    std::str::from_utf8(bytes).map_err(|_| format!("{label} is not valid UTF-8"))
}

fn print_source_diff(before: &[u8], after: &str) {
    let Ok(before) = std::str::from_utf8(before) else { return };
    let before_lines: Vec<_> = before.lines().collect();
    let after_lines: Vec<_> = after.lines().collect();
    let common = before_lines.len().min(after_lines.len());
    for index in 0..common {
        if before_lines[index] != after_lines[index] {
            println!("  - {}", before_lines[index]);
            println!("  + {}", after_lines[index]);
        }
    }
}

fn json_escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}
