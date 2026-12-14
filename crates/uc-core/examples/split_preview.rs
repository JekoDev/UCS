//! Measure three-target function-split refreshes after a single edit.
use std::time::Instant;
use uc_core::{ParseCache, SourceUnit, Target};

fn main() {
    for size in [256, 1024, 2048] {
        let mut sources: Vec<_> = (0..size)
            .map(|i| SourceUnit {
                path: format!("src/unit{i}.uc"),
                source: format!("fn unit{i}() -> Int {{ return {i}; }}"),
            })
            .collect();
        sources.push(SourceUnit {
            path: "src/app.uc".into(),
            source: String::new(),
        });
        let mut cache = ParseCache::default();
        let mut samples = Vec::new();
        for edit in 0..12 {
            sources[size].source = format!("fn main() {{ print({edit}); }}");
            let start = Instant::now();
            for target in [Target::Python, Target::JavaScript, Target::Rust] {
                let result = cache.compile_split(&mut Default::default(), &sources, target, |_| {});
                let files = result.generated_files.expect("valid project");
                assert!(files.len() > size);
                std::hint::black_box(files);
            }
            if edit > 0 {
                samples.push(start.elapsed());
            }
        }
        samples.sort_unstable();
        println!("{} sources, median {:?}", sources.len(), samples[5]);
    }
}
