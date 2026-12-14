use super::{resolve_source, MAX_SOURCE_BYTES};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::Path,
    sync::Mutex,
};

#[derive(Deserialize)]
pub(super) struct Edit {
    pub path: String,
    pub expected: String,
    pub contents: String,
}

#[derive(Debug, PartialEq)]
pub(super) enum Outcome {
    Saved(Vec<String>),
    Conflict { path: String, disk: String },
}

struct Pending<'a> {
    edit: &'a Edit,
    file: File,
    written: usize,
    resized: bool,
}

fn read(file: &mut File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.rewind()?;
    file.take(MAX_SOURCE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err(io::Error::other("source on disk exceeds the 10 MiB editor limit"));
    }
    Ok(bytes)
}

fn replace(item: &mut Pending<'_>) -> io::Result<()> {
    let bytes = item.edit.contents.as_bytes();
    item.file.rewind()?;
    while item.written < bytes.len() {
        match item.file.write(&bytes[item.written..]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => item.written += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    item.file.set_len(bytes.len() as u64)?;
    item.resized = true;
    item.file.sync_data()
}

fn restore(item: &mut Pending<'_>) -> io::Result<()> {
    let original = item.edit.expected.as_bytes();
    let now = read(&mut item.file)?;
    if now == original { return Ok(()); }
    let prefix = &item.edit.contents.as_bytes()[..item.written];
    let suffix = if item.resized { &[][..] } else { &original[item.written.min(original.len())..] };
    if now.strip_prefix(prefix) != Some(suffix) {
        return Err(io::Error::other("unexpected external contents preserved"));
    }
    item.file.rewind()?;
    item.file.write_all(original)?;
    item.file.set_len(original.len() as u64)?;
    item.file.sync_data()
}

// Keep handles open from comparison through commit. On Windows this excludes
// other writers and renames. Elsewhere recheck each file just before writing.
pub(super) fn save(
    root: &Path, edits: &[Edit], history: impl FnMut(&str, &[u8]) -> Option<String>,
) -> Result<Outcome, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "source save lock is unavailable")?;
    save_with(root, edits, history, replace)
}

fn save_with(
    root: &Path, edits: &[Edit], mut history: impl FnMut(&str, &[u8]) -> Option<String>,
    mut write: impl FnMut(&mut Pending<'_>) -> io::Result<()>,
) -> Result<Outcome, String> {
    if edits.is_empty() { return Err("no source files supplied".into()); }
    let mut paths = HashSet::new();
    #[cfg(unix)]
    let mut identities = HashSet::new();
    let mut unchanged = Vec::new();
    let mut pending = Vec::new();
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    for edit in edits {
        if edit.contents.len() as u64 > MAX_SOURCE_BYTES {
            return Err(format!("{} exceeds the 10 MiB editor limit", edit.path));
        }
        let path = resolve_source(root, &edit.path)?;
        if !paths.insert(path.clone()) { return Err(format!("duplicate source {}", edit.path)); }
        let mut file = options.open(&path).map_err(|e| format!("cannot open {} for saving: {e}", edit.path))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = file.metadata().map_err(|e| format!("cannot identify {}: {e}", edit.path))?;
            if !identities.insert((meta.dev(), meta.ino())) {
                return Err(format!("duplicate source file {}", edit.path));
            }
        }
        let previous = read(&mut file).map_err(|e| format!("cannot verify {}: {e}", edit.path))?;
        if previous == edit.contents.as_bytes() {
            unchanged.push(file);
            continue;
        }
        if previous != edit.expected.as_bytes() {
            let disk = String::from_utf8(previous).map_err(|_| format!("{} is no longer UTF-8", edit.path))?;
            return Ok(Outcome::Conflict { path: edit.path.clone(), disk });
        }
        pending.push(Pending { edit, file, written: 0, resized: false });
    }
    let mut warnings = Vec::new();
    for i in 0..pending.len() {
        let Pending { edit, file, .. } = &mut pending[i];
        let path = edit.path.clone();
        let original = edit.expected.as_bytes();
        if let Some(message) = history(&path, original) {
            warnings.push(format!("{path}: {message}"));
        }
        let verified = read(file).and_then(|now| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let current = std::fs::symlink_metadata(root.join(&path))?;
                let opened = file.metadata()?;
                if (current.dev(), current.ino()) != (opened.dev(), opened.ino()) {
                    return Err(io::Error::other("source replaced during save"));
                }
            }
            if now == original { Ok(()) } else { Err(io::Error::other("source changed during save")) }
        });
        let started = verified.is_ok();
        if let Err(error) = verified.and_then(|_| write(&mut pending[i])) {
            let mut failed = Vec::new();
            for item in pending[..i + usize::from(started)].iter_mut().rev() {
                if let Err(e) = restore(item) { failed.push(format!("{} ({e})", item.edit.path)); }
            }
            let detail = if failed.is_empty() { String::new() }
                else { format!(". Check these files after incomplete rollback: {}", failed.join(", ")) };
            return Err(format!("cannot save {path}: {error}{detail}"));
        }
    }
    Ok(Outcome::Saved(warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};

    fn fixture() -> (std::path::PathBuf, Vec<Edit>) {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-save-{}-{id}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let edits = [("a.uc", "first source", "a"), ("b.uc", "second", "longer replacement")]
            .into_iter().map(|(path, expected, contents)| {
                fs::write(root.join(path), expected).unwrap();
                Edit { path: path.into(), expected: expected.into(), contents: contents.into() }
            }).collect();
        (root, edits)
    }

    #[test]
    fn late_conflict_or_missing_source_preserves_all_files_and_history() {
        let (root, edits) = fixture();
        fs::write(root.join("b.uc"), "external").unwrap();
        let result = save(&root, &edits, |_, _| panic!("history before verification")).unwrap();
        assert_eq!(result, Outcome::Conflict { path: "b.uc".into(), disk: "external".into() });
        assert_eq!(fs::read_to_string(root.join("a.uc")).unwrap(), "first source");
        assert_eq!(fs::read_to_string(root.join("b.uc")).unwrap(), "external");
        fs::remove_file(root.join("b.uc")).unwrap();
        assert!(save(&root, &edits, |_, _| panic!("history before verification")).is_err());
        assert_eq!(fs::read_to_string(root.join("a.uc")).unwrap(), "first source");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn partial_write_restores_both_sources_then_retry_records_only_changes() {
        let (root, edits) = fixture();
        let result = save_with(&root, &edits, |_, _| None, |item| {
            if item.edit.path == "a.uc" { return replace(item); }
            item.file.rewind()?;
            item.file.write_all(b"lon")?;
            item.written = 3;
            Err(io::Error::other("injected failure"))
        });
        assert_eq!(result.unwrap_err(), "cannot save b.uc: injected failure");
        for edit in &edits { assert_eq!(fs::read_to_string(root.join(&edit.path)).unwrap(), edit.expected); }
        let mut history = Vec::new();
        save(&root, &edits, |path, data| {
            history.push((path.to_owned(), data.to_vec()));
            None
        }).unwrap();
        assert_eq!(history.len(), 2);
        for edit in &edits { assert_eq!(fs::read_to_string(root.join(&edit.path)).unwrap(), edit.contents); }
        assert_eq!(save(&root, &edits, |_, _| panic!("unchanged")).unwrap(), Outcome::Saved(vec![]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicate_paths_and_hard_link_aliases_cannot_overwrite_an_unchanged_source() {
        let (root, mut edits) = fixture();
        edits[0].contents = edits[0].expected.clone();
        edits[1].path = "a.uc".into();
        edits[1].expected = edits[0].expected.clone();
        assert!(save(&root, &edits, |_, _| panic!("duplicate path")).is_err());
        fs::hard_link(root.join("a.uc"), root.join("alias.uc")).unwrap();
        edits[1].path = "alias.uc".into();
        assert!(save(&root, &edits, |_, _| panic!("duplicate identity")).is_err());
        assert_eq!(fs::read_to_string(root.join("a.uc")).unwrap(), "first source");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rollback_refuses_to_replace_unexpected_bytes() {
        let (root, edits) = fixture();
        let result = save_with(&root, &edits, |_, _| None, |item| {
            if item.edit.path == "a.uc" { return replace(item); }
            item.file.rewind()?;
            item.file.write_all(b"foreign")?;
            Err(io::Error::other("injected failure"))
        });
        let message = result.unwrap_err();
        assert!(message.contains("incomplete rollback") && message.contains("b.uc"));
        assert_eq!(fs::read_to_string(root.join("b.uc")).unwrap(), "foreign");
        assert_eq!(fs::read_to_string(root.join("a.uc")).unwrap(), "first source");
        fs::remove_dir_all(root).unwrap();
    }
}
