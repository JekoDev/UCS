use uc_core::{compile, compile_for, diagnostic::Position, Target};

struct DiagnosticCase {
    name: &'static str,
    source: &'static str,
    code: &'static str,
    marker: &'static str,
    last_occurrence: bool,
}

fn expected_position(source: &str, offset: usize) -> Position {
    let before = &source[..offset];
    let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
    Position { offset, line, column }
}

#[test]
fn models_have_nominal_types_and_checked_fields() {
    for (source, code) in [
        ("model Item { a: Int b: Int } fn main() {}", "UC1120"),
        ("model Item { a: Int } model Item { b: Bool } fn main() {}", "UC2090"),
        ("model Item {} fn main() {}", "UC2091"),
        ("model Item { a: Int; a: String } fn main() {}", "UC2092"),
        ("model Item { child: Item } fn main() {}", "UC2096"),
        ("model Item { child: Unknown } fn main() {}", "UC2094"),
        ("model A { b: B } model B { c: C } model C { a: A } fn main() {}", "UC2096"),
        ("model Item { child: Unit } fn main() {}", "UC2093"),
        ("fn f(a: Unknown) {} fn main() {}", "UC2094"),
        ("fn main() { let a: Unknown = 3; }", "UC2094"),
        ("model Item { a: Int } fn main() { print(Item(1).b); }", "UC2095"),
        ("fn main() { print(true.b); }", "UC2095"),
        ("model Item { a: Int } fn main() { let i = Item(); }", "UC2043"),
    ] {
        let result = compile(source);
        assert!(result.generated_source.is_none() && result.diagnostics.iter().any(|d| d.code == code),
            "{source}: {:?}", result.diagnostics);
    }
    for bad in ["let a: A = B(1);", "let a = A(true);", "let a = A(1); a.x = 2;", "print(A(1));", "let a = [A(1), B(1)];"] {
        let source = format!("model A {{ x: Int }} model B {{ x: Int }} fn main() {{ {bad} }}");
        assert!(compile(&source).generated_source.is_none(), "{bad}");
    }
}

#[test]
fn model_arrays_are_nominal_immutable_and_non_recursive() {
    let schema = "model A { x: Int } model B { x: Int } model Bag { values: Array<A> }";
    for (body, code) in [
        ("let a: Array<Missing> = [];", "UC2094"),
        ("let a = [A(1), B(2)];", "UC2072"),
        ("let a: Array<A> = [B(1)];", "UC2051"),
        ("let a = Bag([B(1)]);", "UC2051"),
        ("let a = [A(1)] == [B(1)];", "UC2050"),
        ("let a = [A(1)] != A(1);", "UC2050"),
        ("let a = A(1) == B(1);", "UC2050"),
        ("let a = A(1) != B(1);", "UC2050"),
        ("let a = A(1) < A(2);", "UC2050"),
        ("let a = [A(1)] >= [A(2)];", "UC2050"),
        ("let a = Bag([]).values[0].missing;", "UC2095"),
    ] {
        let result = compile(&format!("{schema} fn main() {{ {body} }}"));
        assert!(result.generated_source.is_none() && result.diagnostics.iter().any(|d| d.code == code),
            "{body}: {:?}", result.diagnostics);
    }
    for body in ["let a = [A(1)]; a[0] = A(2);", "let a = [A(1)]; a[0].x = 2;"] {
        assert!(compile(&format!("{schema} fn main() {{ {body} }}")).generated_source.is_none());
    }
    for (definition, code) in [
        ("model Tree { children: Array<Tree> }", "UC2096"),
        ("model Root { kids: Array<Kid> } model Kid { parent: Root }", "UC2096"),
        ("model Missing { values: Array<Unknown> }", "UC2094"),
        ("fn f(items: Array<Unknown>) {}", "UC2094"),
        ("fn f() -> Array<Unknown> { return []; }", "UC2094"),
    ] {
        let result = compile(&format!("{definition} fn main() {{}}"));
        assert!(result.generated_source.is_none() && result.diagnostics.iter().any(|d| d.code == code), "{definition}");
    }
}

#[test]
fn nested_models_reuse_layouts_and_bound_expansion() {
    for (count, repeated) in [(32, false), (10, true)] {
        let mut source = String::from("model M0 { x: Int } fn main() {}");
        for i in 1..=count {
            let other = if repeated { format!("; y: M{}", i - 1) } else { String::new() };
            source.push_str(&format!(" model M{i} {{ x: M{}{other} }}", i - 1));
            if i == count - 1 { assert!(compile(&source).generated_source.is_some()); }
        }
        let result = compile(&source);
        assert!(result.generated_source.is_none());
        assert!(result.diagnostics.iter().any(|d| d.code == "UC2097"));
    }
    let schema = "model A { x: Int } model B { x: Int } model C { inner: A }";
    for bad in ["let c = C(B(1));", "let c = C(A(1)); c.inner.x = 2;", "print(C(A(1)).inner.bad);"] {
        assert!(compile(&format!("{schema} fn main() {{ {bad} }}")).generated_source.is_none());
    }
}

#[test]
fn nested_models_resolve_forward_across_sources_and_localize_cycles() {
    let mut units = [
        uc_core::SourceUnit { path: "main.uc".into(), source: "model Boxed { item: Item } fn main() { print(Boxed(Item(5)).item.id); }".into() },
        uc_core::SourceUnit { path: "schema.uc".into(), source: "model Item { id: Int }".into() },
    ];
    assert!(uc_core::compile_sources(&units, Target::Rust).generated_source.is_some());
    units[1].source = "model Item {\n parent: Boxed\n}".into();
    let result = uc_core::compile_sources(&units, Target::Rust);
    let issue = result.diagnostics.iter().find(|d| d.diagnostic.code == "UC2096").unwrap();
    assert_eq!(issue.path, "schema.uc");
    assert_eq!(issue.diagnostic.span.start.line, 2);
    assert!(result.generated_source.is_none());
}

#[test]
fn post_requires_a_single_typed_json_body_and_distinct_route() {
    for signature in [
        "fn f() -> Item { return Item(1); }",
        "fn f(a: String) -> String { return a; }",
        "fn f(a: Array<Int>) -> String { return \"\"; }",
        "fn f(a: Item, b: Item) -> Item { return b; }",
        "fn f(a: Item) -> Int { return a.id; }",
    ] {
        let source = format!(r#"model Item {{ id: Int }} @post("/api/item") {signature} fn main() {{}}"#);
        let result = compile(&source);
        assert!(result.generated_source.is_none() && result.diagnostics.iter().any(|d| d.code == "UC2083"), "{signature}");
    }
    let source = r#"model Item { id: Int } @post("/api/i") fn post(a: Item) -> Item { return a; } fn main() {}"#;
    let duplicate = format!(r#"{source} @api("/api/i") fn fetch() -> String {{ return ""; }}"#);
    assert!(compile(&duplicate).diagnostics.iter().any(|d| d.code == "UC2081"));
    assert!(compile_for(source, Target::Rust).diagnostics.iter().any(|d| d.code == "UC3003"));
    assert!(compile(source).generated_source.unwrap().contains("_uc_post_routes = ("));
}

#[test]
fn model_routes_keep_typed_calls_and_validate_results() {
    let source = include_str!("../../../examples/api_models.uc");
    let result = compile(source);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert!(result.generated_source.unwrap().contains("_uc_wire_handler("));
    for (signature, code) in [
        ("fn f() -> Int { return 1; }", "UC2082"),
        ("fn f() -> Array<String> { return []; }", "UC2082"),
        ("fn f(arg: Item) -> Item { return arg; }", "UC2082"),
        ("fn f() -> Array<Missing> { return []; }", "UC2094"),
    ] {
        let src = format!(r#"model Item {{ id: Int }} @api("/api/x") {signature} fn main() {{}}"#);
        let result = compile(&src);
        assert!(result.generated_source.is_none() && result.diagnostics.iter().any(|d| d.code == code), "{signature}");
    }
}

#[test]
fn api_directive_checks_routes_and_target_support() {
    let example = include_str!("../../../examples/api.uc");
    let generated = compile(example).generated_source.unwrap();
    assert!(generated.contains("_uc_api_routes = ("));
    assert!(generated.contains("(\"/api/people/full-name\", (\"first\",\"last\",),"));
    assert!(!compile("fn main() {}").generated_source.unwrap().contains("_uc_api_routes"));
    for (decl, code) in [
        ("@api(1) fn read() {}", "UC1112"),
        ("@api(\"/api/a\") @test fn read() {}", "UC1119"),
        ("@api(\"/api/a\") fn read(n: Int) -> String { return \"x\"; }", "UC2082"),
        ("@api(\"/api/a\") fn read() {}", "UC2082"),
        ("@api(\"/api/a\") fn read() -> String { return \"x\"; } @api(\"/api/a\") fn other() -> String { return \"y\"; }", "UC2081"),
    ] {
        let result = compile(&format!("{decl} fn main() {{}}"));
        assert!(result.generated_source.is_none());
        assert!(result.diagnostics.iter().any(|d| d.code == code), "{decl}: {:?}", result.diagnostics);
    }
    for path in ["/", "/docs", "/api", "/api/", "/api/.", "/api/../a", "/api/a/", "/api/a//b", "/api/{x}", "/api/q?x", "/api/<x>", "/api/%61"] {
        let result = compile(&format!("@api(\"{path}\") fn read() -> String {{ return \"x\"; }} fn main() {{}}"));
        assert!(result.generated_source.is_none() && result.diagnostics.iter().any(|d| d.code == "UC2080"), "{path}");
    }
    for target in [Target::JavaScript, Target::Rust] {
        let result = compile_for(example, target);
        assert!(result.generated_source.is_none());
        assert!(result.diagnostics.iter().any(|d| d.code == "UC3003"));
        let filtered = "@target(python) @api(\"/api/a\") fn read() -> String { return \"x\"; } fn main() {}";
        assert!(compile_for(filtered, target).generated_source.is_some());
    }
    let split = uc_core::compile_function_split(example, Target::Python);
    assert!(split.generated_files.is_none() && split.diagnostics.iter().any(|d| d.code == "UC3003"));
}

#[test]
fn model_schema_is_shared_and_errors_point_to_the_offending_file() {
    let mut units = [
        uc_core::SourceUnit { path: "schema.uc".into(), source: "model Item { id: Int }".into() },
        uc_core::SourceUnit { path: "main.uc".into(), source: "fn main() { print(Item(5).id); }".into() },
    ];
    assert!(uc_core::compile_sources(&units, Target::Python).generated_source.is_some());
    for (source, code) in [("fn main() { print(Item(5).missing); }", "UC2095"),
        ("model Item { id: Int } fn main() {}", "UC2090"),
        ("fn Item() {} fn main() {}", "UC2002")] {
        units[1].source = source.into();
        let result = uc_core::compile_sources(&units, Target::Python);
        assert!(result.generated_source.is_none());
        assert!(result.diagnostics.iter().any(|d| d.path == "main.uc" && d.diagnostic.code == code), "{code}");
    }
}

#[test]
fn api_duplicates_are_localized_after_target_selection() {
    let units = ["@api(\"/api/x\") fn a() -> String { return \"a\"; } fn main() {}",
        "// other 🌿\n@api(\"/api/x\") export fn b() -> String { return \"b\"; }"]
        .into_iter().enumerate().map(|(i, s)| uc_core::SourceUnit { path:format!("{i}.uc"), source:s.into() }).collect::<Vec<_>>();
    let result = uc_core::compile_sources(&units, Target::Python);
    assert!(result.generated_source.is_none());
    let issue = result.diagnostics.iter().find(|d| d.diagnostic.code == "UC2081").unwrap();
    assert_eq!(issue.path, "1.uc");
    assert_eq!(issue.diagnostic.span.start.line, 2);
}

#[test]
fn semantic_errors_have_stable_codes_and_source_spans() {
    let cases = [
        DiagnosticCase {
            name: "missing entry point",
            source: "fn helper() {}",
            code: "UC2003",
            marker: "fn helper",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "invalid entry point signature",
            source: "fn main(value: Int) {}",
            code: "UC2004",
            marker: "fn main",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "duplicate function",
            source: "fn helper() {} fn helper() {} fn main() {}",
            code: "UC2002",
            marker: "fn helper",
            last_occurrence: true,
        },
        DiagnosticCase {
            name: "local shadows a function",
            source: "fn helper() {} fn main() { let helper = 1; }",
            code: "UC2010",
            marker: "let helper",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "parameter shadows a function",
            source: "fn helper() {} fn use(helper: Int) { print(helper); } fn main() { use(1); }",
            code: "UC2010",
            marker: "helper: Int",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "duplicate parameter",
            source: "fn pair(value: Int, value: Int) -> Int { return value; } fn main() {}",
            code: "UC2011",
            marker: "value: Int",
            last_occurrence: true,
        },
        DiagnosticCase {
            name: "duplicate local in one scope",
            source: "fn main() { let item = 1; let item = 2; }",
            code: "UC2011",
            marker: "let item = 2",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "non-Unit function can fall through",
            source: "fn value() -> Int {} fn main() {}",
            code: "UC2012",
            marker: "fn value",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "statement after return",
            source: "fn main() { return; print(1); }",
            code: "UC2020",
            marker: "print(1)",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "Unit local is forbidden",
            source: "fn unit() {} fn main() { let value: Unit = unit(); }",
            code: "UC2021",
            marker: "let value",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "assignment to immutable local",
            source: "fn main() { let fixed = 1; fixed = 2; }",
            code: "UC2022",
            marker: "fixed = 2",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "assignment to unknown local",
            source: "fn main() { missing = 1; }",
            code: "UC2023",
            marker: "missing",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "value return required",
            source: "fn value() -> Int { return; } fn main() {}",
            code: "UC2024",
            marker: "return;",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "unknown local read",
            source: "fn main() { print(missing); }",
            code: "UC2031",
            marker: "missing",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "print requires one argument",
            source: "fn main() { print(); }",
            code: "UC2040",
            marker: "print()",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "print rejects Unit",
            source: "fn unit() {} fn main() { print(unit()); }",
            code: "UC2041",
            marker: "unit()",
            last_occurrence: true,
        },
        DiagnosticCase {
            name: "unknown function call",
            source: "fn main() { missing(); }",
            code: "UC2042",
            marker: "missing()",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "function call arity mismatch",
            source: "fn one(value: Int) {} fn main() { one(); }",
            code: "UC2043",
            marker: "one()",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "incompatible operator operands",
            source: "fn main() { let value = 1 + true; }",
            code: "UC2050",
            marker: "1 + true",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "initializer type mismatch",
            source: "fn main() { let value: Int = false; }",
            code: "UC2051",
            marker: "false",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "Float literal outside finite binary64 range",
            source: "fn main() { print(1e309); }",
            code: "UC2032",
            marker: "1e309",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "mixed Int and Float arithmetic",
            source: "fn main() { let value = 1.0 + 1; }",
            code: "UC2050",
            marker: "1.0 + 1",
            last_occurrence: false,
        },
        DiagnosticCase {
            name: "implicit Float to Int conversion is rejected",
            source: "fn main() { let value: Int = 1.0; }",
            code: "UC2051",
            marker: "1.0",
            last_occurrence: false,
        },
    ];

    for case in cases {
        let result = compile(case.source);
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == case.code)
            .unwrap_or_else(|| {
                panic!(
                    "{} should report {}: {:?}",
                    case.name, case.code, result.diagnostics
                )
            });
        let marker_offset = if case.last_occurrence {
            case.source.rfind(case.marker).unwrap()
        } else {
            case.source.find(case.marker).unwrap()
        };
        assert_eq!(
            diagnostic.span.start,
            expected_position(case.source, marker_offset),
            "{} reported the wrong source span",
            case.name
        );
        assert!(
            result.generated_source.is_none(),
            "{} must not generate output after an error",
            case.name
        );
    }
}

#[test]
fn lexical_shadowing_is_allowed_and_target_duplicate_names_remain_selective() {
    let shadowing = compile(
        "fn main() { let value = 1; if (true) { let value = 2; print(value); } print(value); }",
    );
    assert!(shadowing.diagnostics.is_empty(), "{:?}", shadowing.diagnostics);

    let target_source = "@target(python) fn message() -> String { return \"py\"; } \
                        @target(javascript) fn message() -> String { return \"js\"; } \
                        fn main() { print(message()); }";
    for target in [Target::Python, Target::JavaScript] {
        let target_specific = compile_for(target_source, target);
        assert!(
            target_specific.diagnostics.is_empty(),
            "{}: {:?}",
            target.name(),
            target_specific.diagnostics
        );
    }
}

#[test]
fn array_equality_rejects_mixed_elements_ordering_and_untyped_empty_pairs() {
    for (expression, code) in [
        ("[1] == [1.0]", "UC2050"), ("[true] != [1]", "UC2050"),
        ("[1] == 1", "UC2050"), ("[1] < [2]", "UC2050"),
        ("[] == ([])", "UC2070"), ("[1] != [1, true]", "UC2072"),
    ] {
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let source = format!("fn main() {{ print({expression}); }}");
            let result = compile_for(&source, target);
            assert!(result.diagnostics.iter().any(|d| d.code == code), "{expression}: {:?}", result.diagnostics);
            assert!(result.generated_source.is_none());
            assert!(uc_core::compile_function_split(&source, target).generated_files.is_none());
        }
    }
}

#[test]
fn arrays_have_homogeneous_primitive_elements_and_checked_index_types() {
    for (source, expected_code) in [
        ("fn main() { let values = [1, true]; }", "UC2072"),
        ("fn no_value() {} fn main() { let values = [no_value()]; }", "UC2071"),
        ("fn main() { let values: Array<Array<Int>> = []; }", "UC1102"),
        ("fn main() { let values = [1]; print(values[true]); }", "UC2051"),
        ("fn main() { print(\"x\"[true]); }", "UC2051"),
        ("fn main() { print(1[0]); }", "UC2073"),
        ("fn main() { let values = []; }", "UC2070"),
        ("fn main() { print(length()); }", "UC2045"),
        ("fn main() { print(length(1)); }", "UC2046"),
        ("fn main() { print(length(true)); }", "UC2046"),
        ("fn length() {} fn main() {}", "UC2001"),
    ] {
        let result = compile(source);
        assert!(
            result.diagnostics.iter().any(|diagnostic| diagnostic.code == expected_code),
            "expected {expected_code} for {source:?}, got {:?}",
            result.diagnostics,
        );
        assert!(result.generated_source.is_none(), "invalid array source generated code: {source:?}");
    }

    let values_with_context = compile(
        "fn use_values(values: Array<Int>) -> Int { return length(values); } fn main() { print(use_values([])); }",
    );
    assert!(values_with_context.diagnostics.is_empty(), "{:?}", values_with_context.diagnostics);

    let compact_annotation = compile("fn main() { let values:Array<Int>=[]; print(length(values)); }");
    assert!(compact_annotation.diagnostics.is_empty(), "{:?}", compact_annotation.diagnostics);
}

#[test]
fn assert_signatures_and_reserved_bindings_are_checked_before_generation() {
    for (source, code) in [
        ("fn main() { assert(); }", "UC2047"),
        ("fn main() { assert(true, \"x\", \"y\"); }", "UC2047"),
        ("fn main() { assert(1); }", "UC2048"),
        ("fn main() { assert(true, false); }", "UC2049"),
        ("fn main() { let x = assert(true); }", "UC2021"),
        ("fn assert() {} fn main() {}", "UC2001"),
        ("fn main() { let assert = 0; }", "UC2010"),
        ("fn f(assert: Bool) {} fn main() {}", "UC2010"),
        ("fn main() { for assert in [1] {} }", "UC2010"),
    ] {
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.generated_source.is_none());
            assert!(result.diagnostics.iter().any(|d| d.code == code), "{source}: {:?}", result.diagnostics);
        }
    }
}

#[test]
fn for_in_requires_an_array_or_string_and_binds_an_immutable_scoped_local() {
    for (source, expected_code) in [
        ("fn main() { for item in \"text\" { item = \"x\"; } }", "UC2022"),
        ("fn main() { for item in \"text\" {} print(item); }", "UC2031"),
        ("fn first() -> String { for item in \"text\" { return item; } } fn main() {}", "UC2012"),
        ("fn main() { for item in false {} }", "UC2074"),
        ("fn main() { for item in 4 { print(item); } }", "UC2074"),
        ("fn main() { for item in [1] { item = 2; } }", "UC2022"),
        ("fn main() { for item in [1] { print(item); } print(item); }", "UC2031"),
        ("fn first() -> Int { for item in [1] { return item; } } fn main() {}", "UC2012"),
    ] {
        let result = compile(source);
        assert!(
            result.diagnostics.iter().any(|diagnostic| diagnostic.code == expected_code),
            "expected {expected_code} for {source:?}, got {:?}",
            result.diagnostics,
        );
        assert!(result.generated_source.is_none(), "invalid for-in source generated: {source:?}");
    }

    let shadowing = compile(
        "fn main() { let item = 0; for item in [1] { print(item); } print(item); }",
    );
    assert!(shadowing.diagnostics.is_empty(), "{:?}", shadowing.diagnostics);
}

#[test]
fn loop_control_requires_a_loop_and_does_not_prove_a_function_returns() {
    for (source, code) in [
        ("fn main() { break; }", "UC2075"),
        ("fn main() { continue; }", "UC2076"),
        ("fn value() -> Int { while (true) { continue; } } fn main() {}", "UC2012"),
    ] {
        let result = compile(source);
        assert!(
            result.diagnostics.iter().any(|diagnostic| diagnostic.code == code),
            "expected {code} for {source:?}, got {:?}",
            result.diagnostics,
        );
        assert!(result.generated_source.is_none(), "invalid loop-control source generated: {source:?}");
    }

    let valid = compile(
        "fn main() { for outer in [1, 2] { while (true) { if (outer == 1) { continue; } break; } } }",
    );
    assert!(valid.diagnostics.is_empty(), "{:?}", valid.diagnostics);
}
