//! Observe only compiler-planned destinations. Metadata is a hint, never permission to write.
use std::{
    collections::{HashSet, VecDeque},
    fs, io,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

const BATCH: usize = 96;

#[derive(Debug, PartialEq, Eq, Hash)]
enum Stamp {
    File(u64, Option<SystemTime>, Option<SystemTime>, Option<i128>),
    Missing,
    Unsafe,
    Error(io::ErrorKind),
}

// An editor can preserve both the file length and mtime. The filesystem's
// change time can still signal a write without rereading file contents.
#[cfg(unix)]
fn change_time(_: &Path, meta: &fs::Metadata) -> Option<i128> {
    use std::os::unix::fs::MetadataExt;
    Some(i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec()))
}

#[cfg(windows)]
fn change_time(path: &Path, _: &fs::Metadata) -> Option<i128> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::ffi::c_void;
    const FILE_READ_ATTRIBUTES: u32 = 0x0080;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_BASIC_INFO_CLASS: i32 = 0;
    #[repr(C)]
    #[derive(Default)]
    struct FileBasicInfo {
        creation: i64,
        access: i64,
        write: i64,
        change: i64,
        attributes: u32,
    }
    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: *mut c_void, class: i32, info: *mut c_void, size: u32,
        ) -> i32;
    }
    let handle = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    let mut info = FileBasicInfo::default();
    // SAFETY: the owned handle outlives the call. The selected FILE_BASIC_INFO
    // layout, writable buffer and byte count match the Windows SDK declaration.
    let ok = unsafe {
        GetFileInformationByHandleEx(handle.as_raw_handle(), FILE_BASIC_INFO_CLASS,
            std::ptr::from_mut(&mut info).cast(), std::mem::size_of::<FileBasicInfo>() as u32)
    };
    (ok != 0 && info.change != 0).then_some(i128::from(info.change))
}

#[cfg(not(any(unix, windows)))]
fn change_time(_: &Path, _: &fs::Metadata) -> Option<i128> { None }

fn stamp(root: &Path, path: &Path) -> Stamp {
    let mut current = root.to_path_buf();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else { return Stamp::Unsafe };
        current.push(name);
        let meta = match fs::symlink_metadata(&current) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Stamp::Missing,
            Err(e) => return Stamp::Error(e.kind()),
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 { return Stamp::Unsafe; }
        }
        if parts.peek().is_none() {
            if !meta.is_file() { return Stamp::Unsafe; }
            return Stamp::File(meta.len(), meta.modified().ok(), meta.created().ok(), change_time(&current, &meta));
        }
        if !meta.is_dir() { return Stamp::Unsafe; }
    }
    Stamp::Unsafe
}

pub(super) fn missing_source(root: &Path, relative: &str) -> bool {
    matches!(stamp(root, Path::new(relative)), Stamp::Missing)
}

pub(super) fn source_revision(root: &Path, relative: &str) -> Option<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let path = Path::new(relative);
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) { return None; }
    let meta = stamp(root, path);
    if !matches!(meta, Stamp::File(..)) { return None; }
    let mut hash = DefaultHasher::new();
    meta.hash(&mut hash);
    Some(format!("{:016x}", hash.finish()))
}

pub(super) struct Watch {
    root: PathBuf,
    files: Vec<(PathBuf, Stamp)>,
    cursor: usize,
    revision: u64,
}

impl Watch {
    pub(super) fn new<'a>(root: &Path, paths: impl Iterator<Item = &'a str>) -> Self {
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if !seen.insert(path) { continue; }
            for relative in [PathBuf::from(path), PathBuf::from(format!("{path}.ucmanifest"))] {
                let initial = stamp(root, &relative);
                files.push((relative, initial));
            }
        }
        let checkpoint = PathBuf::from(".uc-reverse.ucundo");
        files.push((checkpoint.clone(), stamp(root, &checkpoint)));
        Self { root: root.into(), files, cursor: 0, revision: 0 }
    }

    fn poll(&mut self, acknowledged: u64) -> Option<u64> {
        let mut changed = false;
        for _ in 0..self.files.len().min(BATCH) {
            let (path, old) = &mut self.files[self.cursor];
            let next = stamp(&self.root, path);
            if *old != next {
                *old = next;
                changed = true;
            }
            self.cursor = (self.cursor + 1) % self.files.len();
        }
        if changed { self.revision += 1; }
        (acknowledged != self.revision).then_some(self.revision)
    }
}

#[derive(Default)]
pub(super) struct Registry {
    next: u64,
    recent: VecDeque<(u64, Watch)>,
}

impl Registry {
    pub(super) fn register(&mut self, watch: Watch) -> u64 {
        // A preflight snapshot may be discarded, leaving the previous plan visible.
        self.next += 1;
        self.recent.push_front((self.next, watch));
        self.recent.truncate(4);
        self.next
    }

    pub(super) fn poll(&mut self, root: &Path, id: u64, acknowledged: u64) -> Result<Option<u64>, String> {
        let (_, watch) = self.recent.iter_mut().find(|(key, w)| *key == id && w.root == root)
            .ok_or("Output watch expired. Refresh the project plan.")?;
        Ok(watch.poll(acknowledged))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_output_sidecar_and_checkpoint_until_acknowledged() {
        let root = std::env::temp_dir().join(format!("uc-watch-{}-{:?}", std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let mut registry = Registry::default();
        let id = registry.register(Watch::new(&root, ["main.py"].into_iter()));
        assert_eq!(registry.poll(&root, id, 0).unwrap(), None);
        assert!(registry.poll(&root.join("other"), id, 0).is_err());
        let mut revision = 0;
        for name in ["main.py", "main.py.ucmanifest", ".uc-reverse.ucundo"] {
            let path = root.join(name);
            for text in ["first", "longer"] {
                fs::write(&path, text).unwrap();
                assert_eq!(registry.poll(&root, id, revision).unwrap(), Some(revision + 1));
                assert_eq!(registry.poll(&root, id, revision).unwrap(), Some(revision + 1));
                revision += 1;
                assert_eq!(registry.poll(&root, id, revision).unwrap(), None);
            }
            fs::remove_file(path).unwrap();
            revision += 1;
            assert_eq!(registry.poll(&root, id, revision - 1).unwrap(), Some(revision));
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn equal_length_edit_with_restored_mtime_still_changes_revision() {
        let root = std::env::temp_dir().join(format!("uc-watch-preserved-{}-{}", std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let path = root.join("main.py");
        fs::write(&path, "first").unwrap();
        let original = fs::metadata(&path).unwrap();
        let mut watch = Watch::new(&root, ["main.py"].into_iter());
        assert_eq!(watch.poll(0), None);
        std::thread::sleep(std::time::Duration::from_millis(40));
        fs::write(&path, "other").unwrap();
        fs::OpenOptions::new().write(true).open(&path).unwrap()
            .set_modified(original.modified().unwrap()).unwrap();
        let updated = fs::metadata(&path).unwrap();
        assert_eq!(original.modified().unwrap(), updated.modified().unwrap());
        assert_eq!(original.created().ok(), updated.created().ok());
        assert_eq!(original.len(), updated.len());
        assert_eq!(watch.poll(0), Some(1));
        assert_eq!(watch.poll(1), None);
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn source_revisions_track_available_uc_files_only() {
        let root = std::env::temp_dir().join(format!("uc-watch-source-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let file = root.join("source.uc");
        assert_eq!(source_revision(&root, "source.uc"), None);
        fs::write(&file, "first").unwrap();
        let token = source_revision(&root, "source.uc").unwrap();
        assert_eq!(source_revision(&root, "source.uc").unwrap(), token);
        assert_eq!(source_revision(&root, "../source.uc"), None);
        fs::write(root.join("notes.txt"), "not UC").unwrap();
        assert_eq!(source_revision(&root, "notes.txt"), None);
        fs::write(&file, "longer").unwrap();
        assert_ne!(source_revision(&root, "source.uc").unwrap(), token);
        fs::remove_file(file).unwrap();
        assert_eq!(source_revision(&root, "source.uc"), None);
        fs::remove_file(root.join("notes.txt")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn rejects_escape_and_rotates_over_large_plans() {
        let root = std::env::temp_dir();
        assert_eq!(stamp(&root, Path::new("../outside")), Stamp::Unsafe);
        assert_eq!(stamp(&root, &root), Stamp::Unsafe);
        let names = (0..BATCH).map(|i| format!("missing-{}-{i}.rs", std::process::id())).collect::<Vec<_>>();
        let mut watch = Watch::new(&root, names.iter().map(String::as_str));
        watch.files[BATCH].1 = Stamp::Unsafe;
        assert_eq!(watch.poll(0), None);
        assert_eq!(watch.poll(0), Some(1));
    }
}
