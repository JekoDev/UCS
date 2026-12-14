#[path = "../../test_python.rs"]
mod test_python;

use std::{fs, process::Command};

use uc_core::{
    ast::{BinaryOperator, ExpressionKind, StatementKind},
    compile_for, lexer, parser, Target,
};

fn parse_source(source: &str) -> (uc_core::ast::Program, Vec<uc_core::diagnostic::Diagnostic>) {
    let (tokens, mut diagnostics) = lexer::lex(source);
    let (program, parse_diagnostics) = parser::parse(&tokens);
    diagnostics.extend(parse_diagnostics);
    (program, diagnostics)
}

fn expected_position(source: &str, offset: usize) -> uc_core::diagnostic::Position {
    let before = &source[..offset];
    let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
    uc_core::diagnostic::Position { offset, line, column }
}

fn assert_fixture_output(target: &str, stdout: &[u8]) {
    let output = String::from_utf8_lossy(stdout).replace("\r\n", "\n");
    assert_eq!(output, "UC!\n6\ntrue\n", "{target} runtime output differs from UC semantics");
}

#[test]
fn v0_1_fixture_covers_accepted_productions_and_runs_on_native_targets() {
    let source = include_str!("fixtures/v0_1_all_productions.uc");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock is after Unix epoch")
        .as_nanos();
    let temporary_directory = std::env::temp_dir()
        .join(format!("uc_native_grammar_{}_{}", std::process::id(), nonce));
    fs::create_dir(&temporary_directory).expect("create native syntax test directory");

    for target in [Target::Python, Target::JavaScript, Target::Rust] {
        let result = compile_for(source, target);
        assert!(
            result.diagnostics.is_empty(),
            "{} diagnostics: {:?}",
            target.name(),
            result.diagnostics
        );
        let generated_source = result.generated_source.expect(
            "accepted grammar should generate source for each native target",
        );
        let extension = match target {
            Target::Python => "py",
            Target::JavaScript => "js",
            Target::Rust => "rs",
        };
        let source_path = temporary_directory.join(format!("fixture.{extension}"));
        fs::write(&source_path, generated_source).expect("write generated native fixture");

        match target {
            Target::Python => {
                if let Some(python) = test_python::python_command() {
                    let check = Command::new(python)
                        .args([
                            "-c",
                            "import ast, pathlib, sys; ast.parse(pathlib.Path(sys.argv[1]).read_text(encoding='utf-8'))",
                        ])
                        .arg(&source_path)
                        .output()
                        .expect("parse generated Python syntax");
                    assert!(
                        check.status.success(),
                        "Python syntax check failed: {}",
                        String::from_utf8_lossy(&check.stderr)
                    );
                    let run = Command::new(python)
                        .arg(&source_path)
                        .output()
                        .expect("run generated Python fixture");
                    assert!(
                        run.status.success(),
                        "Python fixture failed: {}",
                        String::from_utf8_lossy(&run.stderr)
                    );
                    assert_fixture_output("Python", &run.stdout);
                } else {
                    eprintln!("skipping generated Python fixture: Python is unavailable");
                }
            }
            Target::JavaScript => {
                if Command::new("node").arg("--version").output().is_ok() {
                    let check = Command::new("node")
                        .arg("--check")
                        .arg(&source_path)
                        .output()
                        .expect("check generated JavaScript syntax");
                    assert!(
                        check.status.success(),
                        "JavaScript syntax check failed: {}",
                        String::from_utf8_lossy(&check.stderr)
                    );
                    let run = Command::new("node")
                        .arg(&source_path)
                        .output()
                        .expect("run generated JavaScript fixture");
                    assert!(
                        run.status.success(),
                        "JavaScript fixture failed: {}",
                        String::from_utf8_lossy(&run.stderr)
                    );
                    assert_fixture_output("JavaScript", &run.stdout);
                } else {
                    eprintln!("skipping generated JavaScript fixture: Node.js is unavailable");
                }
            }
            Target::Rust => {
                if Command::new("rustc").arg("--version").output().is_ok() {
                    let executable_path = temporary_directory.join(if cfg!(windows) {
                        "fixture.exe"
                    } else {
                        "fixture"
                    });
                    let check = Command::new("rustc")
                        .args(["--edition=2021"])
                        .arg(&source_path)
                        .arg("-o")
                        .arg(&executable_path)
                        .output()
                        .expect("compile generated Rust source");
                    assert!(
                        check.status.success(),
                        "Rust native build failed: {}",
                        String::from_utf8_lossy(&check.stderr)
                    );
                    let run = Command::new(&executable_path)
                        .output()
                        .expect("run generated Rust fixture");
                    assert!(
                        run.status.success(),
                        "Rust fixture failed: {}",
                        String::from_utf8_lossy(&run.stderr)
                    );
                    assert_fixture_output("Rust", &run.stdout);
                } else {
                    eprintln!("skipping generated Rust fixture: rustc is unavailable");
                }
            }
        }
    }

    fs::remove_dir_all(temporary_directory).expect("remove native syntax test directory");
}

#[test]
fn imports_directives_exports_and_optional_function_parts_are_parsed() {
    let source = r#"
import "src/library.uc";
@folder("modules")
@target(rust)
@file("modules/main.rs")
export fn main() {}
"#;
    let (program, diagnostics) = parse_source(source);
    assert!(diagnostics.is_empty(), "unexpected diagnostics: {diagnostics:?}");
    assert_eq!(program.imports.len(), 1);
    assert_eq!(program.imports[0].path, "src/library.uc");
    assert_eq!(program.functions.len(), 1);
    let function = &program.functions[0];
    assert!(function.exported);
    assert_eq!(function.target.as_deref(), Some("rust"));
    assert_eq!(function.folder_path.as_deref(), Some("modules"));
    assert_eq!(function.file_path.as_deref(), Some("modules/main.rs"));
    assert!(function.parameters.is_empty());
    assert_eq!(function.return_type, None);
}

#[test]
fn explicit_grouping_ends_a_comparison_chain() {
    for expr in ["(1 < 2) == true", "(false == true) != (1 < 3)", "((1 == 2)) == false"] {
        let (_, diagnostics) = parse_source(&format!("fn main() {{ let ok = {expr}; }}"));
        assert!(diagnostics.is_empty(), "{expr}: {diagnostics:?}");
    }
    for expr in ["1 < 2 < 3", "true == false == true", "1 < 2 == true"] {
        let (_, diagnostics) = parse_source(&format!("fn main() {{ let bad = {expr}; }}"));
        assert!(diagnostics.iter().any(|d| d.code == "UC1104"), "{expr}");
    }
}

#[test]
fn binary_operators_follow_specified_precedence_and_left_associativity() {
    let source = "fn main() { let arithmetic = 1 - 2 - 3 + 4 * 5; let logical = true || false && true == false; }";
    let (program, diagnostics) = parse_source(source);
    assert!(diagnostics.is_empty(), "unexpected diagnostics: {diagnostics:?}");
    let body = &program.functions[0].body;
    let StatementKind::Let { initializer: arithmetic, .. } = &body[0].kind else {
        panic!("expected arithmetic declaration");
    };
    let ExpressionKind::Binary { left, op: BinaryOperator::Add, right } = &arithmetic.kind else {
        panic!("addition should have lower precedence than multiplication and equal precedence with subtraction");
    };
    assert!(matches!(right.kind, ExpressionKind::Binary { op: BinaryOperator::Multiply, .. }));
    let ExpressionKind::Binary { left: left_subtract, op: BinaryOperator::Subtract, .. } = &left.kind else {
        panic!("subtraction should associate left to right before the final addition");
    };
    assert!(matches!(left_subtract.kind, ExpressionKind::Binary { op: BinaryOperator::Subtract, .. }));

    let StatementKind::Let { initializer: logical, .. } = &body[1].kind else {
        panic!("expected logical declaration");
    };
    let ExpressionKind::Binary { op: BinaryOperator::Or, right, .. } = &logical.kind else {
        panic!("logical OR should have the lowest precedence");
    };
    let ExpressionKind::Binary { op: BinaryOperator::And, right, .. } = &right.kind else {
        panic!("logical AND should bind more tightly than OR");
    };
    assert!(matches!(right.kind, ExpressionKind::Binary { op: BinaryOperator::Equal, .. }));
}

#[test]
fn for_in_parses_a_named_binding_and_expression_before_its_body() {
    let source = "fn main() { for entry in create([1, 2]) { print(entry); } }";
    let (program, diagnostics) = parse_source(source);
    assert!(diagnostics.is_empty(), "unexpected diagnostics: {diagnostics:?}");
    let uc_core::ast::StatementKind::For { name, name_span, iterable, body } = &program.functions[0].body[0].kind else {
        panic!("expected a for-in statement");
    };
    assert_eq!(name, "entry");
    assert_eq!(&source[name_span.start.offset..name_span.end.offset], "entry");
    assert!(matches!(iterable.kind, ExpressionKind::Call { ref name, .. } if name == "create"));
    assert_eq!(body.len(), 1);
    assert!(matches!(body[0].kind, uc_core::ast::StatementKind::Call(_)));
}

#[test]
fn break_and_continue_parse_as_loop_control_statements() {
    let source = "fn main() { while (true) { break; continue; } }";
    let (program, diagnostics) = parse_source(source);
    assert!(diagnostics.is_empty(), "unexpected diagnostics: {diagnostics:?}");
    let uc_core::ast::StatementKind::While { body, .. } = &program.functions[0].body[0].kind else {
        panic!("expected a while statement");
    };
    assert!(matches!(body[0].kind, uc_core::ast::StatementKind::Break));
    assert!(matches!(body[1].kind, uc_core::ast::StatementKind::Continue));
}

#[test]
fn malformed_and_unsupported_syntax_reports_stable_codes_and_locations() {
    let cases = [
        ("fn main() { let value = ; }", "UC1105", ";"),
        ("fn main() { let values = [1]; # }", "UC1001", "#"),
        (r#"fn main() { print("bad\q"); }"#, "UC1005", "q"),
        ("/* unterminated", "UC1002", "/*"),
        ("fn main() { print(\"line\nbreak\"); }", "UC1004", "\"line"),
        ("fn main() { let value = 1 < 2 < 3; }", "UC1104", "second comparison"),
        ("@target(php) fn main() {}", "UC1115", "php"),
        ("fn main() {} import \"src/lib.uc\";", "UC1113", "\"src/lib.uc\""),
        ("fn main() { print(1,); }", "UC1105", "last )"),
        ("fn main(value: Int,) { }", "UC1106", "last )"),
        ("fn main() { let value =", "UC1105", "eof"),
        ("fn main() { print(1);", "UC1107", "eof"),
        ("let outside = 1;", "UC1101", "let"),
    ];

    for (source, code, marker) in cases {
        let (_, diagnostics) = parse_source(source);
        let diagnostic = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == code)
            .unwrap_or_else(|| panic!("expected {code} for {source:?}, got {diagnostics:?}"));
        let marker_offset = match marker {
            "second comparison" => source.match_indices('<').nth(1).unwrap().0,
            "last )" => source.rfind(')').unwrap(),
            "eof" => source.len(),
            _ => source.find(marker).unwrap(),
        };
        assert_eq!(
            diagnostic.span.start,
            expected_position(source, marker_offset),
            "wrong span for {code} in {source:?}"
        );
    }
}

#[test]
fn parser_positions_treat_lf_crlf_and_bare_cr_as_logical_newlines() {
    let source = "// comment\rfn main() {}\r\nfn helper() {}\nfn last() {}";
    let (program, diagnostics) = parse_source(source);
    assert!(diagnostics.is_empty(), "unexpected diagnostics: {diagnostics:?}");
    assert_eq!(program.functions.iter().map(|function| function.span.start.line).collect::<Vec<_>>(), [2, 3, 4]);
}
