use crate::{ast::Program, diagnostic::Diagnostic, lexer, parser, SourceUnit};
use std::collections::HashMap;

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 65_536;
const MAX_FILES: usize = 1024;

type LocalParse = (Program, Vec<Diagnostic>, usize);

struct Entry {
    text: String,
    items: usize,
    local: LocalParse,
}

/// Keeps file-local syntax from the last compilation. Every target still
/// checks imports, types and layout against the complete current project.
#[derive(Default)]
pub struct ParseCache {
    entries: HashMap<String, Entry>,
    bytes: usize,
    items: usize,
    disabled: bool,
    #[cfg(test)]
    hits: usize,
}

impl ParseCache {
    pub(crate) fn disabled() -> Self {
        Self { disabled: true, ..Self::default() }
    }

    pub(crate) fn start_revision(&mut self) -> Self {
        std::mem::replace(self, Self { disabled: self.disabled, ..Self::default() })
    }

    fn fits(&self, source: &SourceUnit, items: usize) -> bool {
        !self.disabled && self.entries.len() < MAX_FILES
            && self.bytes + source.source.len() + source.path.len() <= MAX_BYTES
            && self.items + items <= MAX_ITEMS
    }

    fn insert(&mut self, source: &SourceUnit, entry: Entry) {
        self.bytes += source.source.len() + source.path.len();
        self.items += entry.items;
        self.entries.insert(source.path.clone(), entry);
    }

    pub(crate) fn parse(&mut self, previous: &mut Self, source: &SourceUnit) -> LocalParse {
        if let Some(entry) = previous.entries.remove(&source.path).filter(|e| e.text == source.source) {
            #[cfg(test)]
            { self.hits += 1; }
            if !self.fits(source, entry.items) {
                return entry.local;
            }
            let local = entry.local.clone();
            self.insert(source, entry);
            return local;
        }
        let (tokens, mut diagnostics) = lexer::lex(&source.source);
        let (program, errors) = parser::parse(&tokens);
        diagnostics.extend(errors);
        let items = tokens.len() + diagnostics.len();
        let lines = source.source.bytes().filter(|&b| b == b'\n').count() + 1;
        let local = (program, diagnostics, lines);
        if self.fits(source, items) {
            self.insert(source, Entry { text: source.source.clone(), items, local: local.clone() });
        }
        local
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compile_sources, compile_function_split_sources, Target};

    fn unit(path: &str, text: &str) -> SourceUnit {
        SourceUnit { path: path.into(), source: text.into() }
    }

    #[test]
    fn cached_imports_recheck_edited_definitions_and_target_selection() {
        let mut cache = ParseCache::default();
        let mut units = [
            unit("lib.uc", "@target(python) export fn get() -> Int { return 1; } @target(rust) export fn get() -> Int { return 2; }"),
            unit("main.uc", "import \"lib.uc\";\nfn main() { print(get() + 1); }"),
        ];
        for target in [Target::Python, Target::Rust] {
            let result = cache.compile(&mut Default::default(), &units, target, |_| {});
            assert!(result.generated_source.is_some(), "{:?}", result.diagnostics);
            assert_eq!(result.generated_source, compile_sources(&units, target).generated_source);
        }
        assert_eq!(cache.hits, 2);
        units[0].source = "// 🌱\nexport fn get() -> Bool { return true; }".into();
        let broken = cache.compile_split(&mut Default::default(), &units, Target::Python, |_| {});
        assert_eq!(cache.hits, 1);
        assert!(broken.generated_files.is_none());
        assert!(broken.diagnostics.iter().any(|d| d.path == "main.uc" && d.diagnostic.span.start.line == 2));
        units[0].source = "export fn get() -> Int { return 3; }".into();
        let fixed = cache.compile_split(&mut Default::default(), &units, Target::Python, |_| {});
        let fresh = compile_function_split_sources(&units, Target::Python);
        assert!(fixed.generated_files.is_some());
        assert_eq!(format!("{fixed:?}"), format!("{fresh:?}"));
    }

    #[test]
    fn local_errors_survive_reordering_and_same_size_edits_invalidate_syntax() {
        let mut cache = ParseCache::default();
        let mut units = vec![unit("a.uc", "// 🐾\n\n"), unit("main.uc", "fn main() { print(1)@ }")];
        for hits in [0, 2, 1] {
            let result = cache.compile(&mut Default::default(), &units, Target::Python, |_| {});
            assert_eq!(cache.hits, hits);
            assert!(result.generated_source.is_none());
            assert_eq!(format!("{result:?}"), format!("{:?}", compile_sources(&units, Target::Python)));
            if hits == 0 { units.reverse(); }
            if hits == 2 { units.pop(); }
        }
        assert_eq!(cache.entries.len(), 1);
        units[0].source = units[0].source.replace('@', ";");
        let result = cache.compile(&mut Default::default(), &units, Target::Python, |_| {});
        assert_eq!(cache.hits, 0);
        assert!(result.generated_source.is_some());
    }

    #[test]
    fn multi_target_edit_matches_uncached_compilation() {
        let bench = std::env::var_os("UC_BENCH_PARSE").is_some();
        let mut units: Vec<_> = (0..if bench { 256 } else { 8 }).map(|i| {
            unit(&format!("lib{i}.uc"), &format!("fn f{i}(n: Int) -> Int {{ let x = n + {i}; return x * 2; }}"))
        }).collect();
        units.push(unit("main.uc", ""));
        let mut warm = ParseCache::default();
        let mut cold = ParseCache::disabled();
        let mut samples = [Vec::new(), Vec::new()];
        for i in 0..if bench { 32 } else { 3 } {
            units.last_mut().unwrap().source = format!("fn main() {{ print(\"Hello from UC {i}\"); }}");
            let mut reference = None;
            for idx in [i % 2, 1 - i % 2] {
                let cache = if idx == 0 { &mut cold } else { &mut warm };
                let start = std::time::Instant::now();
                let mut output = Vec::new();
                for target in [Target::Python, Target::JavaScript, Target::Rust] {
                    let result = cache.compile(&mut Default::default(), &units, target, |_| {});
                    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
                    output.push(result.generated_source.unwrap());
                }
                if i >= 2 { samples[idx].push(start.elapsed().as_micros()); }
                if let Some(expected) = &reference { assert_eq!(expected, &output); }
                reference = Some(output);
            }
        }
        if bench {
            for (name, mut times) in ["uncached", "cached"].into_iter().zip(samples) {
                times.sort_unstable();
                eprintln!("{name} median {} us, p95 {} us", (times[14] + times[15]) / 2, times[28]);
            }
        }
    }

    #[test]
    fn oversized_sources_compile_without_retention() {
        let mut cache = ParseCache::default();
        let large = unit("main.uc", &format!("//{}\nfn main() {{}}", "a".repeat(MAX_BYTES)));
        let result = cache.compile(&mut Default::default(), &[large], Target::Python, |_| {});
        assert!(result.generated_source.is_some());
        assert!(cache.entries.is_empty());
    }
}
