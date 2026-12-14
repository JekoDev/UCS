use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process,
};

use uc_core::{SourceUnit, Target};

/// A project stores one digest for its entire input set. Only direct builds
/// need to retain the original bytes for a reversible source snapshot.
#[derive(Clone, Copy)]
pub(crate) struct SourceFingerprint<'a> {
    digest: u64,
    snapshot: Option<&'a [u8]>,
}

impl<'a> SourceFingerprint<'a> {
    pub(crate) fn digest(&self) -> u64 { self.digest }

    pub fn direct(bytes: &'a [u8]) -> Self {
        Self { digest: fnv1a64(bytes), snapshot: Some(bytes) }
    }

    pub fn project(sources: &[SourceUnit], source_root: bool) -> SourceFingerprint<'static> {
        let mut digest = FNV_OFFSET;
        for unit in sources {
            if source_root || sources.len() != 1 {
                digest = extend_fnv(digest, &(unit.path.len() as u64).to_le_bytes());
                digest = extend_fnv(digest, unit.path.as_bytes());
                digest = extend_fnv(digest, &(unit.source.len() as u64).to_le_bytes());
            }
            digest = extend_fnv(digest, unit.source.as_bytes());
        }
        SourceFingerprint { digest, snapshot: None }
    }
}

const MANIFEST_MAGIC: &str = "UC-GENERATED-MANIFEST 1";
const MANIFEST_MAGIC_V2: &str = "UC-GENERATED-MANIFEST 2";

pub enum OutputInspection {
    New,
    Managed,
    Stale,
    MissingParent,
    Conflict(String),
}

struct StagedFile {
    destination: PathBuf,
    expected: Option<Vec<u8>>,
    replacement: Vec<u8>,
    temporary: PathBuf,
    backup: Option<PathBuf>,
}

/// Create or replace a set of files as one rollback-backed operation.
/// Each entry is (destination, expected previous bytes, replacement bytes).
/// `None` for expected bytes means the destination must not exist yet.
pub(crate) fn replace_file_set_transaction(
    entries: &[(PathBuf, Option<Vec<u8>>, Vec<u8>)],
) -> io::Result<Vec<PathBuf>> {
    if entries.is_empty() {
        return Err(io::Error::other("file transaction contains no destinations"));
    }
    let mut destinations = std::collections::BTreeSet::new();
    let mut staged = Vec::with_capacity(entries.len());
    for (destination, expected, replacement) in entries {
        if !destinations.insert(destination.clone()) {
            cleanup_staged_files(&staged);
            return Err(io::Error::other(format!("duplicate transaction destination: {}", destination.display())));
        }
        let Some(parent) = destination.parent() else {
            cleanup_staged_files(&staged);
            return Err(io::Error::other("transaction destination has no parent directory"));
        };
        if let Err(message) = reject_symlink_components(parent) {
            cleanup_staged_files(&staged);
            return Err(io::Error::other(message));
        }
        let current = match read_regular_file_if_present(destination, "transaction destination") {
            Ok(current) => current,
            Err(message) => {
                cleanup_staged_files(&staged);
                return Err(io::Error::other(message));
            }
        };
        if &current != expected {
            cleanup_staged_files(&staged);
            return Err(io::Error::other(format!(
                "transaction destination changed before staging: {}",
                destination.display()
            )));
        }
        let Some(name) = destination.file_name().and_then(|name| name.to_str()) else {
            cleanup_staged_files(&staged);
            return Err(io::Error::other("transaction destination name must be valid UTF-8"));
        };
        let temporary = match write_temp_file(parent, name, "apply", replacement) {
            Ok(temporary) => temporary,
            Err(error) => {
                cleanup_staged_files(&staged);
                return Err(error);
            }
        };
        if current.is_some() {
            let permissions = match fs::metadata(destination) {
                Ok(metadata) => metadata.permissions(),
                Err(error) => {
                    let _ = fs::remove_file(&temporary);
                    cleanup_staged_files(&staged);
                    return Err(error);
                }
            };
            if let Err(error) = fs::set_permissions(&temporary, permissions) {
                let _ = fs::remove_file(&temporary);
                cleanup_staged_files(&staged);
                return Err(error);
            }
        }
        staged.push(StagedFile {
            destination: destination.clone(),
            expected: expected.clone(),
            replacement: replacement.clone(),
            temporary,
            backup: None,
        });
    }

    for index in 0..staged.len() {
        let parent = staged[index].destination.parent()
            .ok_or_else(|| io::Error::other("transaction destination has no parent directory"))?;
        if let Err(message) = reject_symlink_components(parent) {
            let rollback = rollback_staged_files(&staged, 0);
            cleanup_staged_files(&staged);
            return Err(combine_transaction_error("checking file destination failed", io::Error::other(message), rollback));
        }
        let backup = match backup_existing(&staged[index].destination) {
            Ok(backup) => backup,
            Err(error) => {
                let rollback = rollback_staged_files(&staged, 0);
                cleanup_staged_files(&staged);
                return Err(combine_transaction_error("preparing file backups failed", error, rollback));
            }
        };
        staged[index].backup = backup;
        let backup_bytes = match staged[index].backup.as_ref() {
            Some(path) => match fs::read(path) {
                Ok(bytes) => Some(bytes),
                Err(error) => {
                    let rollback = rollback_staged_files(&staged, 0);
                    cleanup_staged_files(&staged);
                    return Err(combine_transaction_error("verifying file backup failed", error, rollback));
                }
            },
            None => None,
        };
        if backup_bytes != staged[index].expected {
            let rollback = rollback_staged_files(&staged, 0);
            cleanup_staged_files(&staged);
            let error = io::Error::other(format!(
                "transaction destination changed while preparing backups: {}",
                staged[index].destination.display()
            ));
            return Err(combine_transaction_error("file backup verification failed", error, rollback));
        }
    }

    let mut committed = 0usize;
    for file in &staged {
        let parent = file.destination.parent()
            .ok_or_else(|| io::Error::other("transaction destination has no parent directory"))?;
        if let Err(message) = reject_symlink_components(parent) {
            let rollback = rollback_staged_files(&staged, committed);
            cleanup_staged_files(&staged);
            return Err(combine_transaction_error("checking file destination failed", io::Error::other(message), rollback));
        }
        if let Err(error) = commit_no_replace(&file.temporary, &file.destination) {
            let rollback = rollback_staged_files(&staged, committed);
            cleanup_staged_files(&staged);
            return Err(combine_transaction_error("publishing file transaction failed", error, rollback));
        }
        committed += 1;
    }

    let mut leftover_backups = Vec::new();
    for file in &mut staged {
        if let Some(backup) = file.backup.take() {
            if fs::remove_file(&backup).is_err() {
                leftover_backups.push(backup);
            }
        }
    }
    cleanup_staged_files(&staged);
    Ok(leftover_backups)
}

fn rollback_staged_files(staged: &[StagedFile], committed: usize) -> io::Result<()> {
    for file in staged.iter().take(committed).rev() {
        match read_regular_file_if_present(&file.destination, "rollback destination")
            .map_err(io::Error::other)?
        {
            Some(contents) if contents == file.replacement => fs::remove_file(&file.destination)?,
            Some(_) => {
                return Err(io::Error::other(format!(
                    "published file changed during rollback: {}",
                    file.destination.display()
                )));
            }
            None => {}
        }
    }
    let backups = staged
        .iter()
        .map(|file| (file.destination.as_path(), file.backup.clone()))
        .collect::<Vec<_>>();
    restore_backups(&backups)
}

fn cleanup_staged_files(staged: &[StagedFile]) {
    for file in staged {
        let _ = fs::remove_file(&file.temporary);
    }
}

fn combine_transaction_error(
    action: &str,
    error: io::Error,
    rollback: io::Result<()>,
) -> io::Error {
    match rollback {
        Ok(()) => io::Error::new(error.kind(), format!("{action}: {error}")),
        Err(rollback_error) => io::Error::other(format!(
            "{action} ({error}); rollback failed ({rollback_error})"
        )),
    }
}

pub fn inspect_output(
    output_path: &Path,
    target: Target,
    source: &SourceFingerprint<'_>,
) -> Result<OutputInspection, String> {
    if !output_path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| target.accepts_extension(ext)) {
        return Err(format!(
            "{} target output must use one of these extensions: {}",
            target.name(),
            target.extensions().iter().map(|extension| format!(".{extension}")).collect::<Vec<_>>().join(", ")
        ));
    }
    let parent = output_path
        .parent()
        .ok_or("output path must have a parent directory")?;
    if !parent.is_dir() {
        return Ok(OutputInspection::MissingParent);
    }
    reject_symlink_components(parent)?;
    let canonical_parent = fs::canonicalize(parent)
        .map_err(|error| format!("cannot resolve output directory: {error}"))?;
    let name = output_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("output file name must be valid UTF-8")?;
    let output = canonical_parent.join(name);
    let manifest = canonical_parent.join(format!("{name}.ucmanifest"));
    let old_output = read_regular_file_if_present(&output, "output")?;
    let old_manifest = read_regular_file_if_present(&manifest, "generated manifest")?;
    if let Err(message) = validate_ownership(
        old_output.as_deref(),
        old_manifest.as_deref(),
        name,
        target,
        false,
    ) {
        return Ok(OutputInspection::Conflict(message));
    }
    if old_output.is_some() {
        let record = parse_manifest(old_manifest.as_deref().ok_or("managed output has no manifest")?)?;
        if record.source_digest != source.digest
            || record.compiler_version != env!("CARGO_PKG_VERSION")
        {
            Ok(OutputInspection::Stale)
        } else {
            Ok(OutputInspection::Managed)
        }
    } else {
        Ok(OutputInspection::New)
    }
}

pub fn remove_managed_output(
    output_path: &Path,
    target: Target,
    source: &SourceFingerprint<'_>,
) -> Result<bool, String> {
    match inspect_output(output_path, target, source)? {
        OutputInspection::Conflict(message) => return Err(message),
        OutputInspection::New | OutputInspection::MissingParent => return Ok(false),
        OutputInspection::Managed | OutputInspection::Stale => {}
    }

    let parent = output_path
        .parent()
        .ok_or("output path must have a parent directory")?;
    reject_symlink_components(parent)?;
    let canonical_parent = fs::canonicalize(parent)
        .map_err(|error| format!("cannot resolve output directory: {error}"))?;
    let name = output_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("output file name must be valid UTF-8")?;
    let output = canonical_parent.join(name);
    let manifest = canonical_parent.join(format!("{name}.ucmanifest"));
    let old_output = read_regular_file_if_present(&output, "output")?;
    let old_manifest = read_regular_file_if_present(&manifest, "generated manifest")?;
    validate_ownership(
        old_output.as_deref(),
        old_manifest.as_deref(),
        name,
        target,
        false,
    )?;
    if old_output.is_none() {
        return Ok(false);
    }
    if old_manifest.is_none() {
        return Err("managed output has no generated manifest".to_owned());
    }

    fs::remove_file(&output)
        .map_err(|error| format!("cannot remove obsolete generated output {}: {error}", output.display()))?;
    fs::remove_file(&manifest)
        .map_err(|error| format!("removed obsolete output but could not remove its manifest {}: {error}", manifest.display()))?;
    Ok(true)
}

pub struct GeneratedOutput {
    pub path: PathBuf,
    pub change: &'static str,
}

pub fn write_generated(
    source_path: &Path,
    output_path: &Path,
    source: &SourceFingerprint<'_>,
    generated: &[u8],
    force: bool,
    target: Target,
) -> Result<GeneratedOutput, String> {
    let input = fs::canonicalize(source_path)
        .map_err(|error| format!("cannot resolve input path: {error}"))?;
    let output_absolute = if output_path.is_absolute() {
        output_path.to_path_buf()
    } else {
        env::current_dir()
            .map_err(|error| format!("cannot resolve current directory: {error}"))?
            .join(output_path)
    };
    if !output_absolute.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| target.accepts_extension(ext)) {
        return Err(format!(
            "{} target output must use one of these extensions: {}",
            target.name(),
            target.extensions().iter().map(|extension| format!(".{extension}")).collect::<Vec<_>>().join(", ")
        ));
    }

    let parent = output_absolute
        .parent()
        .ok_or("output path must have a parent directory")?;
    reject_symlink_components(parent)?;
    let canonical_parent = fs::canonicalize(parent)
        .map_err(|error| format!("output directory does not exist: {error}"))?;
    let output_name = output_absolute
        .file_name()
        .ok_or("output path must name a file")?
        .to_str()
        .ok_or("output file name must be valid UTF-8")?;
    let destination = canonical_parent.join(output_name);
    if destination == input {
        return Err("output path must not overwrite the UC source".to_owned());
    }
    let manifest_name = format!("{output_name}.ucmanifest");
    let manifest_destination = canonical_parent.join(&manifest_name);
    let source_identity = if source.snapshot.is_some() {
        relative_path_string(&canonical_parent, &input)
            .or_else(|| input.file_name().map(|name| name.to_string_lossy().into_owned()))
    } else {
        None
    };

    let old_output = read_regular_file_if_present(&destination, "output")?;
    let old_manifest = read_regular_file_if_present(&manifest_destination, "generated manifest")?;
    validate_ownership(
        old_output.as_deref(),
        old_manifest.as_deref(),
        output_name,
        target,
        force,
    )?;

    let manifest = create_manifest(
        &input,
        output_name,
        source,
        generated,
        target,
        source_identity.as_deref(),
    );
    let output_is_current = old_output.as_deref() == Some(generated);
    let manifest_is_current = old_manifest.as_deref() == Some(manifest.as_bytes());
    if output_is_current && manifest_is_current {
        return Ok(GeneratedOutput { path: destination, change: "unchanged" });
    }
    if output_is_current {
        let manifest_temp = write_temp_file(&canonical_parent, &manifest_name, "manifest", manifest.as_bytes())
            .map_err(|error| format!("cannot prepare generated manifest: {error}"))?;
        commit_single(&manifest_temp, &manifest_destination)
            .map_err(|error| format!("generated manifest operation failed: {error}"))?;
        return Ok(GeneratedOutput { path: destination, change: "manifestOnly" });
    }
    let output_temp = write_temp_file(&canonical_parent, output_name, "output", generated)
        .map_err(|error| format!("cannot prepare generated output: {error}"))?;
    let manifest_temp = match write_temp_file(&canonical_parent, &manifest_name, "manifest", manifest.as_bytes()) {
        Ok(path) => path,
        Err(error) => {
            let _ = fs::remove_file(&output_temp);
            return Err(format!("cannot prepare generated manifest: {error}"));
        }
    };

    commit_pair(
        &output_temp,
        &destination,
        fnv1a64(generated),
        &manifest_temp,
        &manifest_destination,
        fnv1a64(manifest.as_bytes()),
    )
    .map_err(|error| format!("generated output operation failed: {error}"))?;

    Ok(GeneratedOutput {
        path: destination,
        change: if old_output.is_some() { "updated" } else { "created" },
    })
}

fn validate_ownership(
    output: Option<&[u8]>,
    manifest: Option<&[u8]>,
    output_name: &str,
    target: Target,
    force: bool,
) -> Result<(), String> {
    if force {
        return Ok(());
    }
    let record = match manifest {
        Some(contents) => Some(parse_manifest(contents).map_err(|message| {
            format!("generated manifest is invalid ({message}); pass --force to replace the selected output and manifest")
        })?),
        None => None,
    };

    if let Some(record) = &record {
        if record.target != target.name() || record.output_name != output_name {
            return Err("generated manifest belongs to a different target or output path; pass --force to replace it".to_owned());
        }
    }

    match (output, record) {
        (Some(_), None) => Err("output exists without a UC manifest; pass --force to replace this exact output and its manifest".to_owned()),
        (Some(contents), Some(record)) if fnv1a64(contents) != record.output_digest => {
            Err("generated output has manual changes; it was preserved. Review it, then pass --force to replace this exact output".to_owned())
        }
        _ => Ok(()),
    }
}

#[derive(Debug)]
struct ManifestRecord {
    schema: u8,
    compiler_version: String,
    target: String,
    output_name: String,
    source_digest: u64,
    output_digest: u64,
    source_identity: Option<String>,
    source_snapshot: Option<Vec<u8>>,
    output_snapshot: Option<Vec<u8>>,
}

fn create_manifest(
    source_path: &Path,
    output_name: &str,
    source: &SourceFingerprint<'_>,
    generated: &[u8],
    target: Target,
    source_identity: Option<&str>,
) -> String {
    let source_name = source_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if let (Some(source_identity), Some(snapshot)) = (source_identity, source.snapshot) {
        format!(
            "{MANIFEST_MAGIC_V2}\ncompiler={}\ntarget={}\ntarget_version=unspecified\nsource_name_hex={}\nsource_fnv1a64={:016x}\noutput_name_hex={}\noutput_fnv1a64={:016x}\nsource_path_rel_hex={}\nsource_snapshot_hex={}\noutput_snapshot_hex={}\n",
            env!("CARGO_PKG_VERSION"),
            target.name(),
            hex_encode(source_name.as_bytes()),
            source.digest,
            hex_encode(output_name.as_bytes()),
            fnv1a64(generated),
            hex_encode(source_identity.as_bytes()),
            hex_encode(snapshot),
            hex_encode(generated),
        )
    } else {
        format!(
            "{MANIFEST_MAGIC}\ncompiler={}\ntarget={}\ntarget_version=unspecified\nsource_name_hex={}\nsource_fnv1a64={:016x}\noutput_name_hex={}\noutput_fnv1a64={:016x}\n",
            env!("CARGO_PKG_VERSION"),
            target.name(),
            hex_encode(source_name.as_bytes()),
            source.digest,
            hex_encode(output_name.as_bytes()),
            fnv1a64(generated),
        )
    }
}

fn parse_manifest(contents: &[u8]) -> Result<ManifestRecord, String> {
    let text = std::str::from_utf8(contents).map_err(|_| "manifest is not UTF-8".to_owned())?;
    let mut lines = text.lines();
    let schema = match lines.next() {
        Some(MANIFEST_MAGIC) => 1,
        Some(MANIFEST_MAGIC_V2) => 2,
        _ => return Err("unsupported manifest header".to_owned()),
    };
    let mut fields = BTreeMap::new();
    for line in lines {
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| "malformed manifest field".to_owned())?;
        if fields.insert(key, value).is_some() {
            return Err(format!("duplicate manifest field '{key}'"));
        }
    }
    for key in [
        "compiler",
        "target",
        "target_version",
        "source_name_hex",
        "source_fnv1a64",
        "output_name_hex",
        "output_fnv1a64",
    ] {
        if !fields.contains_key(key) {
            return Err(format!("missing manifest field '{key}'"));
        }
    }
    if schema == 2 {
        for key in ["source_path_rel_hex", "source_snapshot_hex", "output_snapshot_hex"] {
            if !fields.contains_key(key) {
                return Err(format!("missing manifest field '{key}'"));
            }
        }
    }
    if fields.len() != if schema == 1 { 7 } else { 10 } {
        return Err("unknown manifest field".to_owned());
    }
    let target = fields["target"].to_owned();
    if !matches!(target.as_str(), "python" | "javascript" | "rust") {
        return Err("unknown target in manifest".to_owned());
    }
    let source_name = decode_hex_utf8(fields["source_name_hex"])?;
    let output_name = decode_hex_utf8(fields["output_name_hex"])?;
    if source_name.is_empty() || output_name.is_empty() {
        return Err("manifest file name is empty".to_owned());
    }
    let compiler_version = fields["compiler"].to_owned();
    if compiler_version.is_empty() || fields["target_version"].is_empty() {
        return Err("manifest version field is empty".to_owned());
    }
    let source_digest = parse_digest(fields["source_fnv1a64"])?;
    let output_digest = parse_digest(fields["output_fnv1a64"])?;
    let (source_identity, source_snapshot, output_snapshot) = if schema == 2 {
        let source_identity = decode_hex_utf8(fields["source_path_rel_hex"])?;
        if !is_normalized_relative_identity(&source_identity) {
            return Err("manifest source identity is not a normalized relative path".to_owned());
        }
        let source_snapshot = decode_hex_bytes(fields["source_snapshot_hex"])?;
        let output_snapshot = decode_hex_bytes(fields["output_snapshot_hex"])?;
        if fnv1a64(&source_snapshot) != source_digest || fnv1a64(&output_snapshot) != output_digest {
            return Err("manifest baseline snapshot does not match its digest".to_owned());
        }
        (Some(source_identity), Some(source_snapshot), Some(output_snapshot))
    } else {
        (None, None, None)
    };
    Ok(ManifestRecord { schema, compiler_version, target, output_name, source_digest, output_digest, source_identity, source_snapshot, output_snapshot })
}

fn parse_digest(value: &str) -> Result<u64, String> {
    if value.len() != 16 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("manifest digest must be 16 hexadecimal characters".to_owned());
    }
    u64::from_str_radix(value, 16).map_err(|_| "invalid manifest digest".to_owned())
}

fn hex_encode(value: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(value.len() * 2);
    for byte in value {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

fn decode_hex_utf8(value: &str) -> Result<String, String> {
    String::from_utf8(decode_hex_bytes(value)?).map_err(|_| "manifest path is not UTF-8".to_owned())
}

fn decode_hex_bytes(value: &str) -> Result<Vec<u8>, String> {
    if value.len() % 2 != 0 {
        return Err("manifest path encoding has an odd length".to_owned());
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().chunks_exact(2) {
        let text = std::str::from_utf8(pair).map_err(|_| "invalid path encoding".to_owned())?;
        let byte = u8::from_str_radix(text, 16).map_err(|_| "invalid path encoding".to_owned())?;
        bytes.push(byte);
    }
    Ok(bytes)
}

fn is_normalized_relative_identity(value: &str) -> bool {
    let mut saw_normal = false;
    if value.is_empty() || value.contains('\\') || Path::new(value).is_absolute() {
        return false;
    }
    for part in value.split('/') {
        if part.is_empty() || part == "." || part.contains(':') {
            return false;
        }
        if part == ".." {
            if saw_normal {
                return false;
            }
        } else {
            saw_normal = true;
        }
    }
    saw_normal
}

fn relative_path_string(from: &Path, to: &Path) -> Option<String> {
    let from_components: Vec<_> = from.components().collect();
    let to_components: Vec<_> = to.components().collect();
    let common = from_components
        .iter()
        .zip(&to_components)
        .take_while(|(left, right)| left == right)
        .count();
    if common == 0 {
        return None;
    }

    let mut parts = Vec::new();
    for component in from_components.iter().skip(common) {
        if matches!(component, Component::Normal(_)) {
            parts.push("..".to_owned());
        } else {
            return None;
        }
    }
    for component in to_components.iter().skip(common) {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

pub struct ReversePreview {
    pub target: Target,
    pub source_changed: bool,
    pub native_changed: bool,
    pub source: Vec<u8>,
    pub native: Vec<u8>,
    pub source_baseline: Vec<u8>,
    pub native_baseline: Vec<u8>,
}

pub fn reverse_preview(source_path: &Path, native_path: &Path) -> Result<ReversePreview, String> {
    if !source_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) {
        return Err("reverse preview source must use the .uc extension".to_owned());
    }
    let target = target_for_native_path(native_path)?;
    for path in [source_path, native_path] {
        if let Some(parent) = path.parent() {
            reject_symlink_components(parent)?;
        }
    }
    let source = read_regular_file_if_present(source_path, "UC source")?
        .ok_or_else(|| format!("UC source does not exist: {}", source_path.display()))?;
    let native = read_regular_file_if_present(native_path, "generated output")?
        .ok_or_else(|| format!("generated output does not exist: {}", native_path.display()))?;
    let native_name = native_path.file_name().and_then(|name| name.to_str())
        .ok_or("generated output name must be valid UTF-8")?;
    let manifest_name = format!("{native_name}.ucmanifest");
    let manifest_path = native_path.with_file_name(manifest_name);
    if let Some(parent) = manifest_path.parent() {
        reject_symlink_components(parent)?;
    }
    let manifest = read_regular_file_if_present(&manifest_path, "generated manifest")?
        .ok_or_else(|| format!("generated manifest does not exist: {}", manifest_path.display()))?;
    let record = parse_manifest(&manifest)?;
    if record.schema != 2 || record.source_snapshot.is_none() || record.output_snapshot.is_none() {
        return Err("this output has no reverse baseline; rebuild a direct single-file Python, JavaScript or Rust output to record one".to_owned());
    }
    if record.target != target.name() {
        return Err(format!("reverse preview baseline is not for {}", target.name()));
    }
    if record.compiler_version != env!("CARGO_PKG_VERSION") {
        return Err(format!(
            "reverse baseline was created by compiler {}; current compiler is {}; rebuild the generated output first",
            record.compiler_version,
            env!("CARGO_PKG_VERSION")
        ));
    }
    let canonical_source = fs::canonicalize(source_path)
        .map_err(|error| format!("cannot resolve UC source {}: {error}", source_path.display()))?;
    let native_parent = native_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_native_parent = fs::canonicalize(native_parent)
        .map_err(|error| format!("cannot resolve generated output directory {}: {error}", native_parent.display()))?;
    let current_source_identity = relative_path_string(&canonical_native_parent, &canonical_source)
        .or_else(|| canonical_source.file_name().map(|name| name.to_string_lossy().into_owned()));
    if record.source_identity != current_source_identity {
        return Err("generated manifest belongs to a different UC source path".to_owned());
    }
    if record.output_name != native_name {
        return Err("generated manifest belongs to a different output path".to_owned());
    }
    let source_snapshot = record.source_snapshot.as_deref().ok_or("generated manifest has no UC baseline")?;
    let output_snapshot = record.output_snapshot.as_deref().ok_or("generated manifest has no native output baseline")?;
    Ok(ReversePreview {
        target,
        source_changed: source != source_snapshot,
        native_changed: native != output_snapshot,
        source,
        native,
        source_baseline: source_snapshot.to_vec(),
        native_baseline: output_snapshot.to_vec(),
    })
}

#[derive(Debug)]
pub struct ReverseApplyResult {
    pub checkpoint_path: PathBuf,
    pub backup_warning: Option<PathBuf>,
}

#[derive(Debug)]
pub struct ReverseUndoResult {
    pub already_restored: bool,
    pub checkpoint_path: PathBuf,
    pub warning: Option<String>,
}

struct ReverseUndoRecord {
    source_name: String,
    native_identity: String,
    original_source: Vec<u8>,
    applied_source: Vec<u8>,
    native: Vec<u8>,
    manifest: Vec<u8>,
}

pub fn apply_reverse_proposal(
    source_path: &Path,
    native_path: &Path,
    expected_source: &[u8],
    expected_native: &[u8],
    proposed_source: &[u8],
) -> Result<ReverseApplyResult, String> {
    if expected_source == proposed_source {
        return Err("the accepted UC proposal does not change the source".to_owned());
    }
    if std::str::from_utf8(proposed_source).is_err() {
        return Err("the proposed UC source is not valid UTF-8".to_owned());
    }
    let preview = reverse_preview(source_path, native_path)?;
    if preview.source != expected_source || preview.native != expected_native {
        return Err("UC or generated output changed after the proposal was prepared; preview again".to_owned());
    }
    let source_name = source_path.file_name().and_then(|name| name.to_str())
        .ok_or("UC source name must be valid UTF-8")?;
    let checkpoint_path = checkpoint_path_for(source_path)?;
    if read_regular_file_if_present(&checkpoint_path, "reverse undo checkpoint")?.is_some() {
        return Err(format!("reverse undo checkpoint already exists: {}", checkpoint_path.display()));
    }
    let manifest_path = generated_manifest_path(native_path)?;
    let manifest = read_regular_file_if_present(&manifest_path, "generated manifest")?
        .ok_or_else(|| format!("generated manifest does not exist: {}", manifest_path.display()))?;
    let record = ReverseUndoRecord {
        source_name: source_name.to_owned(),
        native_identity: native_identity_for(source_path, native_path)?,
        original_source: preview.source.clone(),
        applied_source: proposed_source.to_vec(),
        native: preview.native.clone(),
        manifest: manifest.clone(),
    };
    write_exclusive_sidecar(&checkpoint_path, &serialize_reverse_undo(&record), "reverse undo checkpoint")?;

    let current_source = read_regular_file_if_present(source_path, "UC source")?
        .ok_or_else(|| format!("UC source disappeared: {}", source_path.display()))?;
    let current_native = read_regular_file_if_present(native_path, "generated output")?
        .ok_or_else(|| format!("generated output disappeared: {}", native_path.display()))?;
    let current_manifest = read_regular_file_if_present(&manifest_path, "generated manifest")?
        .ok_or_else(|| format!("generated manifest disappeared: {}", manifest_path.display()))?;
    if current_source != expected_source || current_native != expected_native || current_manifest != manifest {
        let _ = fs::remove_file(&checkpoint_path);
        return Err("UC, generated output, or its manifest changed while preparing the proposal; no source edit was applied".to_owned());
    }

    let backup_warning = match replace_file_if_contents(source_path, expected_source, proposed_source) {
        Ok(warning) => warning,
        Err(error) => {
            let current = read_regular_file_if_present(source_path, "UC source")?;
            if current.as_deref() == Some(expected_source) {
                let _ = fs::remove_file(&checkpoint_path);
            }
            return Err(error);
        }
    };
    Ok(ReverseApplyResult { checkpoint_path, backup_warning })
}

pub fn undo_reverse_proposal(source_path: &Path, native_path: &Path) -> Result<ReverseUndoResult, String> {
    if !source_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) {
        return Err("reverse undo source must use the .uc extension".to_owned());
    }
    target_for_native_path(native_path)?;
    let checkpoint_path = checkpoint_path_for(source_path)?;
    let checkpoint_bytes = read_regular_file_if_present(&checkpoint_path, "reverse undo checkpoint")?
        .ok_or_else(|| format!("reverse undo checkpoint does not exist: {}", checkpoint_path.display()))?;
    let record = parse_reverse_undo(&checkpoint_bytes)?;
    let source_name = source_path.file_name().and_then(|name| name.to_str())
        .ok_or("UC source name must be valid UTF-8")?;
    if source_name != record.source_name {
        return Err("reverse undo checkpoint belongs to a different UC source".to_owned());
    }
    if native_identity_for(source_path, native_path)? != record.native_identity {
        return Err("reverse undo checkpoint belongs to a different generated output".to_owned());
    }
    let manifest_path = generated_manifest_path(native_path)?;
    let current_source = read_regular_file_if_present(source_path, "UC source")?
        .ok_or_else(|| format!("UC source does not exist: {}", source_path.display()))?;
    let current_native = read_regular_file_if_present(native_path, "generated output")?
        .ok_or_else(|| format!("generated output does not exist: {}", native_path.display()))?;
    let current_manifest = read_regular_file_if_present(&manifest_path, "generated manifest")?
        .ok_or_else(|| format!("generated manifest does not exist: {}", manifest_path.display()))?;
    if current_native != record.native || current_manifest != record.manifest {
        return Err("generated output or manifest changed after reverse apply; undo was refused and the checkpoint was retained".to_owned());
    }
    if current_source == record.original_source {
        let warning = remove_checkpoint(&checkpoint_path);
        return Ok(ReverseUndoResult { already_restored: true, checkpoint_path, warning });
    }
    if current_source != record.applied_source {
        return Err("UC source changed after reverse apply; undo was refused and the checkpoint was retained".to_owned());
    }

    let backup_warning = replace_file_if_contents(source_path, &record.applied_source, &record.original_source)?;
    let checkpoint_warning = remove_checkpoint(&checkpoint_path);
    let warning = match (backup_warning, checkpoint_warning) {
        (Some(path), Some(message)) => Some(format!("temporary backup {} remains; {message}", path.display())),
        (Some(path), None) => Some(format!("temporary backup {} remains", path.display())),
        (None, warning) => warning,
    };
    Ok(ReverseUndoResult { already_restored: false, checkpoint_path, warning })
}

fn checkpoint_path_for(source_path: &Path) -> Result<PathBuf, String> {
    let parent = safe_parent(source_path, "UC source")?;
    let name = source_path.file_name().and_then(|name| name.to_str())
        .ok_or("UC source name must be valid UTF-8")?;
    Ok(parent.join(format!("{name}.ucundo")))
}

pub(crate) fn generated_manifest_path(native_path: &Path) -> Result<PathBuf, String> {
    let parent = safe_parent(native_path, "generated output")?;
    let name = native_path.file_name().and_then(|name| name.to_str())
        .ok_or("generated output name must be valid UTF-8")?;
    Ok(parent.join(format!("{name}.ucmanifest")))
}

fn native_identity_for(source_path: &Path, native_path: &Path) -> Result<String, String> {
    let source_parent = safe_parent(source_path, "UC source")?;
    let native_parent = safe_parent(native_path, "generated output")?;
    let native_name = native_path.file_name().ok_or("generated output has no file name")?;
    let canonical_native = fs::canonicalize(native_parent.join(native_name))
        .map_err(|error| format!("cannot resolve generated output {}: {error}", native_path.display()))?;
    relative_path_string(&source_parent, &canonical_native)
        .or_else(|| canonical_native.file_name().map(|name| name.to_string_lossy().into_owned()))
        .ok_or_else(|| "cannot identify generated output for the undo checkpoint".to_owned())
}

fn safe_parent(path: &Path, label: &str) -> Result<PathBuf, String> {
    let parent = path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    reject_symlink_components(parent)?;
    fs::canonicalize(parent).map_err(|error| format!("cannot resolve {label} directory {}: {error}", parent.display()))
}

fn serialize_reverse_undo(record: &ReverseUndoRecord) -> Vec<u8> {
    format!(
        "UC-REVERSE-UNDO 1\nsource_name_hex={}\nnative_identity_hex={}\noriginal_source_fnv1a64={:016x}\napplied_source_fnv1a64={:016x}\nnative_fnv1a64={:016x}\nmanifest_fnv1a64={:016x}\noriginal_source_hex={}\napplied_source_hex={}\nnative_hex={}\nmanifest_hex={}\n",
        hex_encode(record.source_name.as_bytes()),
        hex_encode(record.native_identity.as_bytes()),
        fnv1a64(&record.original_source),
        fnv1a64(&record.applied_source),
        fnv1a64(&record.native),
        fnv1a64(&record.manifest),
        hex_encode(&record.original_source),
        hex_encode(&record.applied_source),
        hex_encode(&record.native),
        hex_encode(&record.manifest),
    ).into_bytes()
}

fn parse_reverse_undo(contents: &[u8]) -> Result<ReverseUndoRecord, String> {
    let text = std::str::from_utf8(contents).map_err(|_| "reverse undo checkpoint is not UTF-8".to_owned())?;
    let mut lines = text.lines();
    if lines.next() != Some("UC-REVERSE-UNDO 1") {
        return Err("unsupported reverse undo checkpoint".to_owned());
    }
    let mut fields = BTreeMap::new();
    for line in lines {
        let (key, value) = line.split_once('=').ok_or("malformed reverse undo checkpoint")?;
        if fields.insert(key, value).is_some() {
            return Err(format!("duplicate reverse undo checkpoint field '{key}'"));
        }
    }
    let keys = [
        "source_name_hex", "native_identity_hex", "original_source_fnv1a64", "applied_source_fnv1a64",
        "native_fnv1a64", "manifest_fnv1a64", "original_source_hex", "applied_source_hex", "native_hex", "manifest_hex",
    ];
    if fields.len() != keys.len() || keys.iter().any(|key| !fields.contains_key(key)) {
        return Err("reverse undo checkpoint has missing or unknown fields".to_owned());
    }
    let source_name = decode_hex_utf8(fields["source_name_hex"])?;
    let native_identity = decode_hex_utf8(fields["native_identity_hex"])?;
    if source_name.is_empty() || !is_normalized_relative_identity(&native_identity) {
        return Err("reverse undo checkpoint paths are invalid".to_owned());
    }
    let original_source = decode_hex_bytes(fields["original_source_hex"])?;
    let applied_source = decode_hex_bytes(fields["applied_source_hex"])?;
    let native = decode_hex_bytes(fields["native_hex"])?;
    let manifest = decode_hex_bytes(fields["manifest_hex"])?;
    if fnv1a64(&original_source) != parse_digest(fields["original_source_fnv1a64"])?
        || fnv1a64(&applied_source) != parse_digest(fields["applied_source_fnv1a64"])?
        || fnv1a64(&native) != parse_digest(fields["native_fnv1a64"])?
        || fnv1a64(&manifest) != parse_digest(fields["manifest_fnv1a64"])?
    {
        return Err("reverse undo checkpoint snapshot does not match its digest".to_owned());
    }
    Ok(ReverseUndoRecord { source_name, native_identity, original_source, applied_source, native, manifest })
}

pub(crate) fn write_exclusive_sidecar(path: &Path, contents: &[u8], label: &str) -> Result<(), String> {
    let parent = path.parent().ok_or("sidecar has no parent directory")?;
    let name = path.file_name().and_then(|name| name.to_str()).ok_or("sidecar name must be valid UTF-8")?;
    let temporary = write_temp_file(parent, name, "checkpoint", contents)
        .map_err(|error| format!("cannot prepare {label}: {error}"))?;
    if let Err(error) = commit_no_replace(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("cannot create {label} {}: {error}", path.display()));
    }
    Ok(())
}

fn replace_file_if_contents(path: &Path, expected: &[u8], replacement: &[u8]) -> Result<Option<PathBuf>, String> {
    let parent = safe_parent(path, "source file")?;
    let name = path.file_name().and_then(|name| name.to_str()).ok_or("source file name must be valid UTF-8")?;
    let destination = parent.join(name);
    let current = read_regular_file_if_present(&destination, "source file")?
        .ok_or_else(|| format!("source file does not exist: {}", destination.display()))?;
    if current != expected {
        return Err("source file changed during reverse operation; refusing to replace it".to_owned());
    }
    let temporary = write_temp_file(&parent, name, "reverse", replacement)
        .map_err(|error| format!("cannot prepare source replacement: {error}"))?;
    let backup = match backup_existing(&destination) {
        Ok(Some(backup)) => backup,
        Ok(None) => {
            let _ = fs::remove_file(&temporary);
            return Err("source file disappeared during reverse operation".to_owned());
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            return Err(format!("cannot checkpoint source replacement: {error}"));
        }
    };
    let backup_contents = fs::read(&backup);
    match backup_contents {
        Ok(contents) if contents == expected => {}
        Ok(_) => {
            let rollback = restore_backups(&[(&destination, Some(backup.clone()))]);
            let _ = fs::remove_file(&temporary);
            return Err(match rollback {
                Ok(()) => "source file changed during reverse operation; original content was restored".to_owned(),
                Err(error) => format!("source changed during reverse operation and backup restore failed: {error}; backup: {}", backup.display()),
            });
        }
        Err(error) => {
            let rollback = restore_backups(&[(&destination, Some(backup.clone()))]);
            let _ = fs::remove_file(&temporary);
            return Err(match rollback {
                Ok(()) => format!("cannot verify source backup {}: {error}", backup.display()),
                Err(rollback_error) => format!("cannot verify source backup ({error}); restore failed ({rollback_error}); backup: {}", backup.display()),
            });
        }
    }
    if let Err(error) = commit_no_replace(&temporary, &destination) {
        let rollback = restore_backups(&[(&destination, Some(backup.clone()))]);
        let _ = fs::remove_file(&temporary);
        return Err(match rollback {
            Ok(()) => format!("cannot publish source replacement: {error}"),
            Err(rollback_error) => format!("cannot publish source replacement ({error}); restoring original failed ({rollback_error}); backup: {}", backup.display()),
        });
    }
    if fs::remove_file(&backup).is_err() {
        return Ok(Some(backup));
    }
    Ok(None)
}

fn remove_checkpoint(path: &Path) -> Option<String> {
    fs::remove_file(path)
        .err()
        .map(|error| format!("could not remove undo checkpoint {}: {error}", path.display()))
}

const FNV_OFFSET: u64 = 0xcbf29ce484222325;

pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    extend_fnv(FNV_OFFSET, bytes)
}

fn extend_fnv(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    hash
}

pub(crate) fn read_regular_file_if_present(path: &Path, label: &str) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(format!("refusing to follow {label} symbolic link: {}", path.display()))
        }
        Ok(metadata) if !metadata.is_file() => {
            Err(format!("{label} path is not a regular file: {}", path.display()))
        }
        Ok(_) => fs::read(path)
            .map(Some)
            .map_err(|error| format!("cannot read {label} {}: {error}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot inspect {label} {}: {error}", path.display())),
    }
}

fn write_temp_file(parent: &Path, name: &str, role: &str, contents: &[u8]) -> io::Result<PathBuf> {
    for suffix in 0..100u32 {
        let candidate = parent.join(format!(".{name}.uc-{}-{role}-{suffix}.tmp", process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(mut file) => {
                let result = (|| {
                    file.write_all(contents)?;
                    file.sync_all()?;
                    Ok(())
                })();
                drop(file);
                if let Err(error) = result {
                    let _ = fs::remove_file(&candidate);
                    return Err(error);
                }
                return Ok(candidate);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("could not allocate a unique temporary file"))
}

fn commit_pair(
    output_temp: &Path,
    output_destination: &Path,
    output_digest: u64,
    manifest_temp: &Path,
    manifest_destination: &Path,
    manifest_digest: u64,
) -> io::Result<()> {
    let pairs = [
        (output_temp, output_destination, output_digest),
        (manifest_temp, manifest_destination, manifest_digest),
    ];
    let mut backups: Vec<(&Path, Option<PathBuf>)> = Vec::new();
    for (_, destination, _) in &pairs {
        match backup_existing(destination) {
            Ok(backup) => backups.push((destination, backup)),
            Err(error) => {
                let rollback = restore_backups(&backups);
                cleanup_temps(&pairs);
                return match rollback {
                    Ok(()) => Err(error),
                    Err(rollback_error) => Err(io::Error::other(format!(
                        "preparing output backups failed ({error}); restoring previous files failed ({rollback_error})"
                    ))),
                };
            }
        }
    }

    let mut committed: Vec<(&Path, u64)> = Vec::new();
    for (temporary, destination, digest) in &pairs {
        if let Err(error) = commit_no_replace(temporary, destination) {
            if let Err(rollback_error) = rollback_pair(&committed, &backups) {
                cleanup_temps(&pairs);
                return Err(io::Error::other(format!(
                    "publishing failed ({error}); rollback failed ({rollback_error})"
                )));
            }
            cleanup_temps(&pairs);
            return Err(error);
        }
        committed.push((destination, *digest));
    }

    for (_, backup) in backups {
        if let Some(path) = backup {
            fs::remove_file(&path).map_err(|error| {
                io::Error::other(format!(
                    "new output and manifest were published, but backup {} could not be removed: {error}",
                    path.display()
                ))
            })?;
        }
    }
    Ok(())
}

fn commit_single(temporary: &Path, destination: &Path) -> io::Result<()> {
    let backup = backup_existing(destination)?;
    if let Err(error) = commit_no_replace(temporary, destination) {
        let backups = [(destination, backup)];
        let rollback = restore_backups(&backups);
        let _ = fs::remove_file(temporary);
        return match rollback {
            Ok(()) => Err(error),
            Err(rollback_error) => Err(io::Error::other(format!(
                "publishing failed ({error}); restoring the previous file failed ({rollback_error})"
            ))),
        };
    }
    if let Some(backup) = backup {
        fs::remove_file(&backup).map_err(|error| {
            io::Error::other(format!(
                "new generated manifest was published, but backup {} could not be removed: {error}",
                backup.display()
            ))
        })?;
    }
    Ok(())
}

fn backup_existing(destination: &Path) -> io::Result<Option<PathBuf>> {
    let metadata = match fs::symlink_metadata(destination) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(io::Error::other("refusing to replace a symlink or non-file output"));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("output has no parent directory"))?;
    let name = destination
        .file_name()
        .ok_or_else(|| io::Error::other("output has no file name"))?
        .to_string_lossy();
    for suffix in 0..100u32 {
        let candidate = parent.join(format!(".{name}.uc-backup-{}-{suffix}.tmp", process::id()));
        if fs::symlink_metadata(&candidate).is_ok() {
            continue;
        }
        match fs::rename(destination, &candidate) {
            Ok(()) => return Ok(Some(candidate)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("could not reserve an output backup path"))
}

fn commit_no_replace(temporary: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        fs::rename(temporary, destination)
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(temporary, destination)?;
        let _ = fs::remove_file(temporary);
        Ok(())
    }
}

fn rollback_pair(committed: &[(&Path, u64)], backups: &[(&Path, Option<PathBuf>)]) -> io::Result<()> {
    for (destination, expected_digest) in committed.iter().rev() {
        if let Some(contents) = read_regular_file_if_present(destination, "rollback output")
            .map_err(io::Error::other)?
        {
            if fnv1a64(&contents) == *expected_digest {
                fs::remove_file(destination)?;
            } else {
                return Err(io::Error::other(format!(
                    "published file changed during rollback: {}",
                    destination.display()
                )));
            }
        }
    }
    restore_backups(backups)
}

fn restore_backups(backups: &[(&Path, Option<PathBuf>)]) -> io::Result<()> {
    for (destination, backup) in backups.iter().rev() {
        let Some(backup) = backup else { continue };
        if fs::symlink_metadata(destination).is_ok() {
            return Err(io::Error::other(format!(
                "cannot restore backup because the destination now exists; backup left at {}",
                backup.display()
            )));
        }
        fs::rename(backup, destination)?;
    }
    Ok(())
}

fn cleanup_temps(pairs: &[(&Path, &Path, u64)]) {
    for (temporary, _, _) in pairs {
        let _ = fs::remove_file(temporary);
    }
}

fn reject_symlink_components(path: &Path) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                current.push(prefix.as_os_str());
                continue;
            }
            Component::RootDir => current.push(component.as_os_str()),
            Component::CurDir => continue,
            Component::ParentDir => current.push(component.as_os_str()),
            Component::Normal(part) => current.push(part),
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!("refusing symlink traversal through {}", current.display()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(format!("output directory component does not exist: {}", current.display()));
            }
            Err(error) => return Err(format!("cannot inspect output directory {}: {error}", current.display())),
        }
    }
    Ok(())
}

pub(crate) fn target_for_native_path(native_path: &std::path::Path) -> Result<Target, String> {
    let ext = native_path.extension().unwrap_or_default();
    [Target::Python, Target::JavaScript, Target::Rust].into_iter()
        .find(|target| ext.eq_ignore_ascii_case(std::ffi::OsStr::new(target.extension())))
        .ok_or_else(|| "reverse operations support Python .py, JavaScript .js and Rust .rs outputs".to_owned())
}

pub(crate) fn project_source_digest(path: &Path) -> Result<u64, String> {
    reject_symlink_components(path.parent().ok_or("missing output parent")?)?;
    let bytes = read_regular_file_if_present(&generated_manifest_path(path)?, "generated manifest")?
        .ok_or("build the project before importing changes")?;
    Ok(parse_manifest(&bytes)?.source_digest)
}

pub(crate) fn project_output_manifest(
    anchor: &Path, path: &Path, sources: &[SourceUnit], generated: &[u8], target: Target,
) -> Result<Vec<u8>, String> {
    let input = fs::canonicalize(anchor).map_err(|e| e.to_string())?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("invalid generated file name")?;
    let fingerprint = SourceFingerprint::project(sources, true);
    Ok(create_manifest(&input, name, &fingerprint, generated, target, None).into_bytes())
}

pub(crate) fn project_reverse_inputs(
    path: &Path, target: Target, source: &SourceFingerprint<'_>, baseline: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), String> {
    reject_symlink_components(path.parent().ok_or("missing output parent")?)?;
    let bytes = read_regular_file_if_present(&generated_manifest_path(path)?, "generated manifest")?
        .ok_or("build the project before importing changes")?;
    let record = parse_manifest(&bytes)?;
    if record.compiler_version != env!("CARGO_PKG_VERSION") || record.target != target.name()
        || path.file_name().and_then(|name| name.to_str()) != Some(record.output_name.as_str())
        || record.source_digest != source.digest || record.output_digest != fnv1a64(baseline)
    {
        return Err("project sources, compiler or output no longer match the project build baseline".into());
    }
    let native = read_regular_file_if_present(path, "generated output")?.ok_or("generated output missing")?;
    Ok((native, bytes))
}

#[cfg(test)]
mod tests {
    use super::write_generated;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        thread,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    use uc_core::Target;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    fn temporary_project() -> PathBuf {
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("CLI crate is nested under the workspace root")
            .to_path_buf();
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = workspace.join("target").join(format!(
            "uc_output_incremental_{}_{}_{}",
            std::process::id(),
            nonce,
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn project_digest_matches_legacy_manifest_bytes_for_utf8_and_multiple_paths() {
        let mut sources = vec![uc_core::SourceUnit {
            path:"src/🌱.uc".into(), source:"fn main() { print(\"ä\"); }\r\n".into(),
        }];
        let legacy = super::SourceFingerprint::project(&sources, false);
        assert_eq!(legacy.digest, super::fnv1a64(sources[0].source.as_bytes()));
        assert!(legacy.snapshot.is_none());
        let mut expected = Vec::new();
        for i in 0..2 {
            if i == 1 {
                sources.push(uc_core::SourceUnit {path:"src/z.uc".into(), source:"".into()});
            }
            for bytes in [sources[i].path.as_bytes(), sources[i].source.as_bytes()] {
                expected.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
                expected.extend_from_slice(bytes);
            }
            let project = super::SourceFingerprint::project(&sources, true);
            assert_eq!(project.digest, super::fnv1a64(&expected));
            assert!(project.snapshot.is_none());
        }
    }

    #[test]
    fn unchanged_generated_code_is_not_replaced() {
        let root = temporary_project();
        let source_path = root.join("main.uc");
        let output_path = root.join("main.py");
        let manifest_path = root.join("main.py.ucmanifest");
        let source = b"fn main() { print(1); }\n";
        let generated = b"print(1)\n";
        fs::write(&source_path, source).unwrap();

        let original = super::SourceFingerprint { digest: super::fnv1a64(source), snapshot: None };
        write_generated(&source_path, &output_path, &original, generated, false, Target::Python)
            .unwrap_or_else(|error| panic!("initial generation in {} failed: {error}", root.display()));
        let output_time = fs::metadata(&output_path).unwrap().modified().unwrap();
        let manifest_time = fs::metadata(&manifest_path).unwrap().modified().unwrap();
        let original_manifest = fs::read(&manifest_path).unwrap();
        thread::sleep(Duration::from_millis(1050));
        write_generated(&source_path, &output_path, &original, generated, false, Target::Python).unwrap();
        assert_eq!(fs::metadata(&output_path).unwrap().modified().unwrap(), output_time);
        assert_eq!(fs::metadata(&manifest_path).unwrap().modified().unwrap(), manifest_time);

        let updated_source = b"fn main() { print(1); } // a source-only edit\n";
        fs::write(&source_path, updated_source).unwrap();
        thread::sleep(Duration::from_millis(1050));
        let updated = super::SourceFingerprint { digest: super::fnv1a64(updated_source), snapshot: None };
        write_generated(&source_path, &output_path, &updated, generated, false, Target::Python).unwrap();
        assert_eq!(fs::metadata(&output_path).unwrap().modified().unwrap(), output_time);
        assert_ne!(fs::read(&manifest_path).unwrap(), original_manifest);
        fs::remove_dir_all(root).unwrap();
    }
}
