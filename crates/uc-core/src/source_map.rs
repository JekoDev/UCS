//! Ephemeral statement locations tied to one immutable compilation.
use crate::{SourceDiagnostic, SourceUnit, Target};
use std::collections::BTreeMap;

#[derive(Default, Debug)]
pub struct Trace {
    cursor: Option<usize>,
    destination: Option<(usize, String, usize)>,
    enabled: bool,
    current: String,
    offsets: Vec<(usize, usize)>,
    files: BTreeMap<String, Vec<(usize, usize)>>,
}

impl Trace {
    /// Follow a zero-based UTF-16 editor position during a single compilation.
    /// No per-statement table is retained in this mode.
    pub fn at_cursor(sources: &[SourceUnit], path: &str, line: usize, character: usize) -> Option<Self> {
        let mut base = 0;
        for unit in sources {
            if unit.path != path {
                base += unit.source.len() + 1;
                continue;
            }
            let start = if line == 0 { 0 } else { unit.source.match_indices('\n').nth(line - 1)?.0 + 1 };
            let row = unit.source[start..].split(['\n', '\r']).next()?;
            let mut remaining = character;
            let mut byte = start;
            for ch in row.chars() {
                if remaining == 0 { break; }
                remaining = remaining.checked_sub(ch.len_utf16())?;
                byte += ch.len_utf8();
            }
            if remaining != 0 { return None; }
            return Some(Self { cursor: Some(base + byte), ..Self::default() });
        }
        None
    }

    /// A one-based output line. Use the empty name for a single-file compilation.
    pub fn destination_line(&self, name: &str, contents: &str) -> Option<usize> {
        let (_, selected, offset) = self.destination.as_ref()?;
        if selected != name { return None; }
        Some(contents.get(..*offset)?.bytes().filter(|&b| b == b'\n').count() + 1)
    }

    pub(crate) fn select(&mut self, path: &str) {
        if self.cursor.is_some() {
            self.current = path.to_owned();
            return;
        }
        if !self.enabled { return; }
        if !self.offsets.is_empty() {
            self.files.insert(std::mem::take(&mut self.current), std::mem::take(&mut self.offsets));
        }
        self.current = path.to_owned();
    }

    pub(crate) fn mark(&mut self, generated: usize, span: &crate::diagnostic::Span) {
        let start = span.start.offset;
        if self.enabled { self.offsets.push((generated, start)); }
        // Prefer the innermost statement. For several native lines implementing
        // the same UC statement keep the first one.
        if let Some(cursor) = self.cursor {
            if start <= cursor && cursor < span.end.offset
                && self.destination.as_ref().is_none_or(|(previous, _, _)| start > *previous)
            {
                self.destination = Some((start, self.current.clone(), generated));
            }
        }
    }
}

#[derive(Debug)]
pub struct MappedOutput<'a> {
    sources: &'a [SourceUnit],
    files: Vec<(String, String)>,
    trace: Trace,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Origin<'a> {
    pub path: &'a str,
    /// Zero-based line and UTF-16 column, as used by the editor.
    pub line: usize,
    pub character: usize,
}

impl MappedOutput<'_> {
    pub fn files(&self) -> &[(String, String)] { &self.files }

    /// Look up a one-based native line. Never fall back to a preceding statement.
    pub fn origin(&self, path: &str, line: usize) -> Option<Origin<'_>> {
        let marks = self.trace.files.get(path)?;
        let text = &self.files.iter().find(|(file, _)| file == path)?.1;
        let start = if line == 1 { 0 } else { text.match_indices('\n').nth(line.checked_sub(2)?)?.0 + 1 };
        let index = marks.binary_search_by_key(&start, |pair| pair.0).ok()?;
        let mut offset = marks[index].1;
        for unit in self.sources {
            if offset <= unit.source.len() {
                let before = unit.source.get(..offset)?;
                return Some(Origin {
                    path: &unit.path,
                    line: before.bytes().filter(|&b| b == b'\n').count(),
                    character: before.rsplit('\n').next()?.encode_utf16().count(),
                });
            }
            offset -= unit.source.len() + 1;
        }
        None
    }
}

/// Map zero-based native lines to UC statement byte offsets only when the
/// checked program reproduces the complete direct-build baseline exactly.
pub fn verified_line_origins(
    typed: &crate::semantic::TypedProgram,
    target: Target,
    baseline: &str,
) -> Option<BTreeMap<usize, usize>> {
    let mut trace = Trace { enabled: true, ..Trace::default() };
    if crate::generate_single(typed, target, &mut trace) != baseline {
        return None;
    }
    let mut origins = BTreeMap::new();
    let mut position = 0;
    let mut marks = trace.offsets.into_iter().peekable();
    for (line, text) in baseline.split_inclusive('\n').enumerate() {
        while let Some(&(offset, source)) = marks.peek() {
            if offset >= position + text.len() { break; }
            if offset != position || origins.insert(line, source).is_some() { return None; }
            marks.next();
        }
        position += text.len();
    }
    marks.next().is_none().then_some(origins)
}

/// Standalone launch snapshot, including for projects with split output.
/// Marks are (generated byte, byte in newline-joined sources).
pub fn debug_program(suite: &crate::TestSuite, test: Option<&str>) -> Option<(String, Vec<(usize, usize)>)> {
    if let Some(name) = test {
        if !suite.cases().iter().any(|case| case.name == name) { return None; }
    }
    let mut trace = Trace { enabled:true, ..Trace::default() };
    let text = crate::generate_entry(&suite.program, suite.target, &mut trace, test.unwrap_or("main"));
    Some((text, trace.offsets))
}

/// Recover a statement only from the exact standalone test launcher that ran.
/// A split project also emits a single file for each test.
pub fn verified_test_output<'a>(
    suite: &crate::TestSuite, sources: &'a [SourceUnit], name: &str, program: &str,
) -> Option<MappedOutput<'a>> {
    if !suite.cases().iter().any(|case| case.name == name) { return None; }
    let mut trace = Trace { enabled:true, ..Trace::default() };
    trace.select("case");
    let text = crate::generate_entry(&suite.program, suite.target, &mut trace, name);
    if text != program { return None; }
    trace.select("");
    Some(MappedOutput { sources, files:vec![("case".into(), text)], trace })
}

/// Compile the files staged by native validation. Single-file names are local to staging.
pub fn compile(sources: &[SourceUnit], target: Target, split: bool) -> Result<MappedOutput<'_>, Vec<SourceDiagnostic>> {
    let mut trace = Trace { enabled: true, ..Trace::default() };
    let files = if split {
        let result = crate::compile_split_sources_inspecting_traced(&mut trace, sources, target, |_| {});
        result.generated_files.ok_or(result.diagnostics)?.into_iter().map(|f| (f.path, f.contents)).collect()
    } else {
        let name = format!("main.{}", target.extension());
        trace.select(&name);
        let result = crate::compile_sources_inspecting_traced(&mut trace, sources, target, |_| {});
        vec![(name, result.generated_source.ok_or(result.diagnostics)?)]
    };
    trace.select("");
    Ok(MappedOutput { sources, files, trace })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_map_requires_exact_selected_launcher_and_maps_split_inputs() {
        let sources = [SourceUnit { path:"checks.uc".into(), source:
            "fn main() {}\n@test fn one() { assert(false); }\n@test fn two() {}".into() }];
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let suite = crate::TestSuite::discover(&sources, true, target).0.unwrap();
            let program = suite.emit("one").unwrap();
            let output = verified_test_output(&suite, &sources, "one", &program).unwrap();
            let line = program.lines().position(|line| line.trim_start().starts_with("_uc_assert(")).unwrap() + 1;
            let location = output.origin("case", line).unwrap();
            assert_eq!((location.path, location.line, location.character), ("checks.uc", 1, 17));
            assert!(verified_test_output(&suite, &sources, "two", &program).is_none());
            assert!(verified_test_output(&suite, &sources, "main", &program).is_none());
            assert!(verified_test_output(&suite, &sources, "one", &(program + " ")).is_none());
        }
    }

    #[test]
    fn verified_origins_require_exact_output_and_distinguish_same_line_calls() {
        let source = "fn main() { print(\"🌱\"); print(1); print(1); }";
        for target in [Target::Python, Target::JavaScript] {
            let (typed, _) = crate::typecheck(source, target).unwrap();
            let baseline = crate::compile_for(source, target).generated_source.unwrap();
            let origins = verified_line_origins(&typed, target, &baseline).unwrap();
            let calls = baseline.lines().enumerate()
                .filter(|(_, line)| line.trim_start().starts_with("_uc_print(1"))
                .map(|(line, _)| origins[&line]).collect::<Vec<_>>();
            assert_eq!(calls, [source.find("print(1)").unwrap(), source.rfind("print(1)").unwrap()]);
            assert!(!origins.contains_key(&0));
            assert!(verified_line_origins(&typed, target, &baseline.replace("🌱", "x")).is_none());
            assert!(verified_line_origins(&typed, target, &format!("{baseline}\n")).is_none());
        }
    }

    #[test]
    fn cursor_trace_rejects_missing_sources_invalid_lines_and_partial_surrogates() {
        let sources = [SourceUnit {path:"src/main.uc".into(), source:"🌱\r\nabc".into()}];
        assert!(Trace::at_cursor(&sources, "missing", 0, 0).is_none());
        assert!(Trace::at_cursor(&sources, "src/main.uc", 0, 1).is_none());
        assert!(Trace::at_cursor(&sources, "src/main.uc", 0, 3).is_none());
        assert!(Trace::at_cursor(&sources, "src/main.uc", 2, 0).is_none());
        assert_eq!(Trace::at_cursor(&sources, "src/main.uc", 1, 2).unwrap().cursor, Some(8));
    }

    #[test]
    fn nested_statements_map_to_utf16_in_their_source_without_changing_output() {
        let sources = [
            SourceUnit { path: "main.uc".into(), source: "import \"helpers.uc\"; fn main() { helper(); }".into() },
            SourceUnit { path: "helpers.uc".into(), source: "export fn helper() {\r\n if (true) {\r\n /* 🌱 */ print(\"inside\"); print(\"second\");\r\n }\r\n}".into() },
        ];
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            for split in [true, false] {
                let output = compile(&sources, target, split).unwrap();
                let expected: Vec<_> = if split {
                    crate::compile_function_split_sources(&sources, target).generated_files.unwrap()
                        .into_iter().map(|f| (f.path, f.contents)).collect()
                } else {
                    vec![(format!("main.{}", target.extension()), crate::compile_sources(&sources, target).generated_source.unwrap())]
                };
                assert_eq!(output.files(), expected);
                let (path, text) = output.files().iter().find(|(_, text)| text.contains("\"inside\"")).unwrap();
                let line = text.lines().position(|s| s.contains("\"inside\"")).unwrap() + 1;
                for (i, prefix) in [" /* 🌱 */ ", " /* 🌱 */ print(\"inside\"); "].iter().enumerate() {
                    assert_eq!(output.origin(path, line + i), Some(Origin {
                        path: "helpers.uc", line: 2, character: prefix.encode_utf16().count(),
                    }), "{target:?} split={split}");
                }
                for invalid in [0, 1, line + 2, usize::MAX] {
                    assert_eq!(output.origin(path, invalid), None);
                }
                assert!(output.origin("unrelated", line).is_none());
            }
        }
    }
}
