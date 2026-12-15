//! Explicit data-only checks over the compiler's typed graph.
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::PathBuf,
};
use uc_core::{ProjectGraph, SourceUnit, Target, project_graph};
use uc_project::{SplitMode, resolve_project};

const TEMPLATE: &str = include_str!("team-lint.ucplugin.json");
const USAGE: &str =
    "usage: uc plugin init <id> | test <file|-> | lint <file|-> [uc.project] [--deny-warnings]";
const LIMIT: u64 = 65536;

fn fields(v: &Value, keys: &[&str]) -> Result<(), String> {
    if v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
    {
        Ok(())
    } else {
        Err(format!(
            "expected exactly these plugin fields: {}",
            keys.join(", ")
        ))
    }
}
fn string<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str, String> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
        .ok_or_else(|| format!("invalid {k} (expected nonempty text up to {max} bytes)"))
}
fn slug(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.len() <= 48
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

enum Check<'a> {
    Function(&'a str),
    Model(&'a str),
    Fields(usize),
    Callees(usize),
}
struct Rule<'a> {
    code: &'a str,
    message: &'a str,
    check: Check<'a>,
}

#[derive(Default)]
struct Report {
    findings: Vec<Value>,
    total: usize,
}
impl Report {
    fn inspect(&mut self, graph: &ProjectGraph, rules: &[Rule], target: Target) {
        for rule in rules {
            let mut add = |source: &str, symbol: &str, line: usize, column: usize| {
                self.total += 1;
                if self.findings.len() < 200 {
                    self.findings.push(
                        json!({"code":rule.code,"message":rule.message,"target":target.name(),
                        "source":source,"symbol":symbol,"line":line,"column":column}),
                    );
                }
            };
            match rule.check {
                Check::Function(_) | Check::Callees(_) => {
                    for (i, (path, name, line, column)) in graph.functions.iter().enumerate() {
                        if match rule.check {
                            Check::Function(p) => name.starts_with(p),
                            Check::Callees(n) => graph.calls[i].len() > n,
                            _ => false,
                        } {
                            add(path, name, *line, *column)
                        }
                    }
                }
                Check::Model(_) | Check::Fields(_) => {
                    for m in &graph.models {
                        if match rule.check {
                            Check::Model(p) => m.name.starts_with(p),
                            Check::Fields(n) => m.fields.len() > n,
                            _ => false,
                        } {
                            add(&m.path, &m.name, m.line, m.column)
                        }
                    }
                }
            }
        }
    }
}

fn validate(v: &Value) -> Result<Vec<Rule<'_>>, String> {
    fields(
        v,
        &[
            "api",
            "id",
            "version",
            "description",
            "documentation",
            "capabilities",
            "dependencies",
            "permissions",
            "entryPoints",
            "tests",
        ],
    )?;
    if v["api"] != 1
        || v["capabilities"] != json!(["lint"])
        || v["dependencies"] != json!([])
        || v["permissions"] != json!([])
    {
        return Err("expected lint API 1 with no dependencies or permissions".into());
    }
    let version = string(v, "version", 32)?;
    if !slug(string(v, "id", 48)?)
        || version.split('.').count() != 3
        || !version
            .split('.')
            .all(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == s))
    {
        return Err("expected lowercase plugin id and numeric major.minor.patch version".into());
    }
    string(v, "description", 200)?;
    string(v, "documentation", 1024)?;
    fields(&v["entryPoints"], &["lint"])?;
    let mut rules = Vec::new();
    let mut uncovered = std::collections::BTreeSet::new();
    for r in v["entryPoints"]["lint"]
        .as_array()
        .filter(|a| (1..=16).contains(&a.len()))
        .ok_or("expected 1..16 rules")?
    {
        let code = string(r, "code", 48)?;
        if !slug(code) || !uncovered.insert(code) {
            return Err("invalid or duplicate rule code".into());
        }
        let kind = string(r, "kind", 32)?;
        let check = match kind {
            "function-prefix" | "model-prefix" => {
                fields(r, &["code", "message", "kind", "prefix"])?;
                let p = string(r, "prefix", 64)?;
                if kind == "function-prefix" {
                    Check::Function(p)
                } else {
                    Check::Model(p)
                }
            }
            "max-fields" | "max-callees" => {
                fields(r, &["code", "message", "kind", "limit"])?;
                let n = r["limit"]
                    .as_u64()
                    .filter(|n| *n <= 10000)
                    .ok_or("expected limit 0..10000")? as usize;
                if kind == "max-fields" {
                    Check::Fields(n)
                } else {
                    Check::Callees(n)
                }
            }
            _ => return Err("unknown lint rule kind".into()),
        };
        rules.push(Rule {
            code,
            message: string(r, "message", 240)?,
            check,
        });
    }
    let mut clean = false;
    for (i, t) in v["tests"]
        .as_array()
        .filter(|a| (2..=8).contains(&a.len()))
        .ok_or("expected 2..8 tests")?
        .iter()
        .enumerate()
    {
        fields(t, &["source", "expect"])?;
        let source = t["source"]
            .as_str()
            .filter(|s| s.len() <= 4096)
            .ok_or("expected UC fixture up to 4096 bytes")?;
        let graph = project_graph(
            &[SourceUnit {
                path: "test.uc".into(),
                source: source.into(),
            }],
            false,
            Target::Python,
        )
        .map_err(|_| format!("plugin test {} has invalid UC source", i + 1))?;
        let mut report = Report::default();
        report.inspect(&graph, &rules, Target::Python);
        let mut actual = Vec::new();
        for f in &report.findings {
            let code = f["code"].as_str().unwrap();
            uncovered.remove(code);
            actual.push(format!("{code}:{}", f["symbol"].as_str().unwrap()));
        }
        if report.total > 200 || t["expect"] != json!(actual) {
            return Err(format!(
                "plugin test {} failed: found {} warnings (first: {:?})",
                i + 1,
                report.total,
                actual.first()
            ));
        }
        clean |= actual.is_empty();
    }
    if !clean || !uncovered.is_empty() {
        return Err("tests must cover every rule and include a clean example".into());
    }
    Ok(rules)
}

pub fn run(args: &[OsString]) -> Result<i32, String> {
    let [cmd, file, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if cmd == "init" && rest.is_empty() {
        let id = file
            .to_str()
            .filter(|s| {
                slug(s)
                    && !matches!(*s, "con" | "aux" | "prn" | "nul")
                    && !((s.starts_with("com") || s.starts_with("lpt"))
                        && s.len() == 4
                        && s.as_bytes()[3].is_ascii_digit())
            })
            .ok_or("expected lowercase plugin id")?;
        let path = format!("{id}.ucplugin.json");
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("{path}: {e}"))?;
        output
            .write_all(TEMPLATE.replace("team-lint", id).as_bytes())
            .map_err(|e| e.to_string())?;
        println!("{path}");
        return Ok(0);
    }
    if !(cmd == "test" && rest.is_empty() || cmd == "lint") {
        return Err(USAGE.into());
    }
    let reader: Box<dyn Read> = if file == "-" {
        Box::new(std::io::stdin())
    } else {
        if !std::path::Path::new(file).is_file() {
            return Err("expected a plugin file".into());
        }
        Box::new(fs::File::open(file).map_err(|e| e.to_string())?)
    };
    let mut data = String::new();
    reader
        .take(LIMIT + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > LIMIT as usize {
        return Err("plugin exceeds 64 KiB".into());
    }
    let manifest: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    let rules = validate(&manifest)?;
    if cmd == "test" {
        println!("{manifest}");
        return Ok(0);
    }
    let deny = rest.last().is_some_and(|s| s == "--deny-warnings");
    let path = match &rest[..rest.len() - usize::from(deny)] {
        [] => PathBuf::from("uc.project"),
        [p] if !p.to_string_lossy().starts_with('-') => PathBuf::from(p),
        _ => return Err(USAGE.into()),
    };
    let project = resolve_project(path)?;
    let sources = crate::project::read_project_sources(&project)?;
    let mut report = Report::default();
    for &target in &project.config.targets {
        let split = matches!(project.for_target(target).config.split, SplitMode::Function);
        match project_graph(&sources, split, target) {
            Ok(graph) => report.inspect(&graph, &rules, target),
            Err(diagnostics) => {
                crate::project::print_source_diagnostics(&project.root, &diagnostics, false);
                return Ok(1);
            }
        }
    }
    println!(
        "{}",
        json!({"id":manifest["id"],"findings":report.findings,"total":report.total,"truncated":report.total>200})
    );
    Ok(i32::from(deny && report.total > 0))
}

#[test]
fn graph_rules_test_models_and_distinct_callees() {
    let mut plugin: Value = serde_json::from_str(TEMPLATE).unwrap();
    plugin["entryPoints"]["lint"] = json!([
        {"code":"model","kind":"model-prefix","prefix":"Old","message":"Rename"},
        {"code":"size","kind":"max-fields","limit":1,"message":"Split"},
        {"code":"calls","kind":"max-callees","limit":0,"message":"Review"}
    ]);
    plugin["tests"][0] = json!({"source":"model OldItem { id: Int; name: String } fn work() {} fn main() { work(); work(); }","expect":["model:OldItem","size:OldItem","calls:main"]});
    assert!(validate(&plugin).is_ok());
    plugin["entryPoints"]["lint"][2]["limit"] = json!(1);
    plugin["tests"][0]["expect"] = json!(["model:OldItem", "size:OldItem"]);
    assert_eq!(
        validate(&plugin).err().unwrap(),
        "tests must cover every rule and include a clean example"
    );
}
