use uc_core::format::{apply, edits};

fn check(source: &str, expected: &str) {
    let changes = edits(source, "    ").unwrap();
    assert!(changes.iter().all(|edit| source[edit.from..edit.to].trim().is_empty()));
    let result = apply(source, &changes);
    assert_eq!(result, expected);
    assert!(edits(&result, "    ").unwrap().is_empty(), "{result}");
}

#[test]
fn model_fields_and_member_access() {
    check("model Order{item:Product\n previous:Product}",
        "model Order {\n    item: Product\n    previous: Product\n}\n");
    check("model Item{id:Int\n name:String;tags:Array <String>}\nfn main(){print(Item(1,\"x\",[]) . name);}",
        "model Item {\n    id: Int\n    name: String;\n    tags: Array<String>\n}\n\nfn main() {\n    print(Item(1, \"x\", []).name);\n}\n");
}

#[test]
fn nested_blocks_types_unary_operators_and_indexing() {
    check("fn main(){let a:Array <Int> =[-1,2];if(a[0]<0){print(-a[0]);}else{print(1- -2);}}",
        "fn main() {\n    let a: Array<Int> = [-1, 2];\n    if (a[0] < 0) {\n        print(-a[0]);\n    } else {\n        print(1 - -2);\n    }\n}\n");
}

#[test]
fn comments_raw_literals_and_windows_line_endings() {
    check("fn main(){\r\n// 🌱  \r\nprint( \" // two  spaces /* */ \" );// next  \r\n/* a\r\n b */\r\n}",
        "fn main() {\r\n    // 🌱  \r\n    print(\" // two  spaces /* */ \"); // next  \r\n    /* a\r\n b */\r\n}\r\n");
}

#[test]
fn directives_imports_and_function_boundaries() {
    check("@target(python)@api(\"/api/greeting\")export fn greet(name:String)->String{return name;}",
        "@target(python)\n@api(\"/api/greeting\")\nexport fn greet(name: String) -> String {\n    return name;\n}\n");
    check("import \"lib.uc\";@target(python)@file(\"a.py\")export fn f(x:Int)->Int{return x;}fn main(){}",
        "import \"lib.uc\";\n@target(python)\n@file(\"a.py\")\nexport fn f(x: Int) -> Int {\n    return x;\n}\n\nfn main() {}\n");
}

#[test]
fn incomplete_code_and_non_whitespace_indentation_are_rejected() {
    assert!(edits("fn main() { print(1) }", "  ").is_err());
    assert!(edits("fn main() {} /*", "  ").is_err());
    assert!(edits("fn main() {}", "token").is_err());
}
