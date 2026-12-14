use super::LiveCompilation;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_OUTPUTS: usize = 8192;
static REVISION: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(super) struct Cache {
    revision: Option<String>,
    contents: Vec<String>,
}

impl Cache {
    // A null body references the same slot in the acknowledged revision.
    // Always transfer fresh paths, dependencies and owner information.
    pub(super) fn encode(&mut self, result: &mut LiveCompilation, base: Option<&str>) {
        let size = result.outputs.iter().try_fold(0usize, |total, file| {
            total.checked_add(file["contents"].as_str()?.len())
        });
        if result.outputs.len() > MAX_OUTPUTS || size.is_none_or(|bytes| bytes > MAX_BYTES) {
            *self = Self::default();
            return;
        }
        let matches = base.is_some() && self.revision.as_deref() == base;
        self.contents.truncate(result.outputs.len());
        for (index, file) in result.outputs.iter_mut().enumerate() {
            let body = file["contents"].as_str().expect("checked above");
            if let Some(previous) = self.contents.get_mut(index) {
                if previous == body {
                    if matches {
                        file["contents"] = serde_json::Value::Null;
                        if result.preview_base.is_none() {
                            result.preview_base.clone_from(&self.revision);
                        }
                    }
                    continue;
                }
                *previous = body.to_owned();
            } else {
                self.contents.push(body.to_owned());
            }
        }
        self.revision = Some(REVISION.fetch_add(1, Ordering::Relaxed).to_string());
        result.preview_revision.clone_from(&self.revision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compile_live_sources, SourceUnit, Target};
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn preview_transfer_compares_real_split_bodies_and_resends_after_skipped_reply() {
        let mut cache = Cache::default();
        let build = |suffix: &str| {
            let mut source = String::new();
            for n in 0..32 {
                source.push_str(&format!("fn unit{n}() -> Int {{ return {n}; }}\n"));
            }
            source.push_str(&format!("fn main() {{ print(\"Hello from UC{suffix}\"); }}"));
            compile_live_sources(
                &mut Default::default(), Path::new("."),
                &[SourceUnit { path: "main.uc".into(), source }],
                vec![Target::Python, Target::JavaScript, Target::Rust], None, "function",
                Some(&json!({"python":"py", "javascript":"js", "rust":"rs"})), None, None,
            )
        };
        let mut first = build(" xx");
        cache.encode(&mut first, None);
        assert!(first.outputs.len() >= 99);
        let base = first.preview_revision.as_deref().unwrap();
        let mut second = build(" xD");
        let expected = second.outputs.clone();
        let full = serde_json::to_vec(&second).unwrap().len();
        cache.encode(&mut second, Some(base));
        let delta = serde_json::to_vec(&second).unwrap().len();
        println!("preview payload {full} -> {delta} bytes");
        assert!(delta < full / 2);
        assert_eq!(second.preview_base.as_deref(), Some(base));
        for (index, output) in second.outputs.iter_mut().enumerate() {
            if output["contents"].is_null() {
                output["contents"] = first.outputs[index]["contents"].clone();
            }
        }
        assert_eq!(second.outputs, expected);
        let mut skipped = build(" xD");
        cache.encode(&mut skipped, Some(base));
        assert!(skipped.preview_base.is_none());
        assert_eq!(skipped.outputs, expected);
        let mut reset = build(" xD");
        Cache::default().encode(&mut reset, skipped.preview_revision.as_deref());
        assert_eq!(reset.outputs, expected);
    }
}
