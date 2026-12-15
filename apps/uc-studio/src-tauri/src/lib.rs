mod local_chat;
mod toolchains;
mod debug;
mod direct;
mod native;
mod source_save;
mod preview_transfer;
mod output_watch;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque, hash_map::DefaultHasher},
    env,
    ffi::OsString,
    fs,
    hash::{Hash, Hasher},
    io::{BufRead, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
    sync::{Mutex, MutexGuard, atomic::{AtomicU64, Ordering}},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};
use uc_core::{
    SourceDiagnostic, SourceUnit, Target,
    diagnostic::Severity,
};

const MAX_SOURCE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_PROJECT_SEARCH_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PROJECT_SEARCH_QUERY_BYTES: usize = 1024;
const MAX_PROJECT_SEARCH_MATCHES: usize = 500;
const MAX_LSP_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_LSP_HEADER_BYTES: usize = 8 * 1024;
const MAX_OPEN_SESSION_FILES: usize = 128;
const MAX_STUDIO_LOG_ENTRIES_PER_WRITE: usize = 100;
const MAX_STUDIO_LOG_ENTRIES_IN_MEMORY: usize = 2_000;
const MAX_STUDIO_LOG_MESSAGE_BYTES: usize = 32 * 1024;
const STUDIO_LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;
const STUDIO_LOG_BACKUPS: usize = 3;
const MAX_SOURCE_HISTORY_VERSION_BYTES: usize = 1024 * 1024;
const MAX_SOURCE_HISTORY_STORE_BYTES: usize = 16 * 1024 * 1024;
const MAX_SOURCE_HISTORY_VERSIONS_PER_FILE: usize = 20;
const MAX_SOURCE_HISTORY_TOTAL_VERSIONS: usize = 200;
const MAX_RECOVERY_BUFFER_FILES: usize = 128;
const MAX_RECOVERY_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
const MAX_GIT_STATUS_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_GIT_DIFF_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_GIT_BLAME_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_GIT_BLAME_LINES: usize = 2_000;
const MAX_GIT_HISTORY_OUTPUT_BYTES: usize = 256 * 1024;
const MAX_GIT_BRANCH_OUTPUT_BYTES: usize = 256 * 1024;
const MAX_GIT_TAG_OUTPUT_BYTES: usize = 256 * 1024;
const MAX_GIT_STASH_OUTPUT_BYTES: usize = 256 * 1024;
const MAX_GIT_BRANCHES: usize = 1_000;
const MAX_GIT_TAGS: usize = 2_000;
const MAX_GIT_STASHES: usize = 500;
const MAX_GIT_STATUS_ROWS: usize = 2_000;
const MAX_GIT_COMMIT_MESSAGE_BYTES: usize = 16 * 1024;
static STUDIO_LOG_LOCK: Mutex<()> = Mutex::new(());
static SOURCE_HISTORY_LOCK: Mutex<()> = Mutex::new(());
static RECOVERY_SNAPSHOT_LOCK: Mutex<()> = Mutex::new(());
static GIT_HOOKS_DIR_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static SOURCE_HISTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct StudioState {
    migration_review: Mutex<Option<MigrationReview>>,
    watches: Mutex<output_watch::Registry>,
    validations: native::Validations,
    test_runs: native::Validations,
    direct: direct::Session,
    debugger: debug::Sessions,
    test_snapshot: Mutex<Option<native::TestSnapshot>>,
    parse_cache: Mutex<uc_core::ParseCache>,
    preview_transfer: Mutex<preview_transfer::Cache>,
    workspace: Mutex<Option<PathBuf>>,
    lsp: Mutex<Option<LspClient>>,
    source_context: Mutex<Option<ProjectSourceContext>>,
}

#[derive(Clone)]
struct ProjectSourceContext {
    root: PathBuf,
    // Only for recovery. Never grant read, write or generation permissions.
    previously_read: HashSet<String>,
    source_root: Option<String>,
    sources: Vec<String>,
    excluded: Vec<String>,
    target: String,
    targets: Vec<String>,
    split: String,
}

#[derive(Serialize)]
struct ProjectSnapshot {
    framework: Option<String>,
    output_watch: u64,
    reverse_checkpoint: bool,
    name: String,
    root: String,
    source_root: Option<String>,
    target: String,
    targets: Vec<String>,
    split: String,
    files: Vec<String>,
    sources: Vec<String>,
    excluded: Vec<String>,
    outputs: Vec<PlanOutput>,
    obsolete: Vec<Value>,
    diagnostics: Vec<Value>,
    logs: String,
    writes: bool,
    plan_valid: bool,
}

#[derive(Serialize)]
struct PlanOutput {
    path: String,
    source: Option<String>,
    target: Option<String>,
    status: String,
    conflict: Option<String>,
    contents: String,
    symbol: Option<String>,
    dependencies: Vec<String>,
}

#[derive(Serialize)]
struct ProjectSearchResults {
    matches: Vec<ProjectSearchMatch>,
    scanned_files: usize,
    truncated: bool,
    truncation_reason: Option<String>,
}

#[derive(Serialize)]
struct ProjectSearchMatch {
    path: String,
    line: usize,
    character: usize,
    end_character: usize,
    match_text: String,
    snippet: String,
}

#[derive(Serialize)]
struct BuildReport {
    success: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    project: ProjectSnapshot,
}

#[derive(Serialize)]
struct AgentCommandReport {
    result: Value,
    project: ProjectSnapshot,
}

#[derive(Serialize)]
struct RenameSourceResult {
    project: ProjectSnapshot,
    updated_sources: Vec<String>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct DeleteSourceResult {
    project: ProjectSnapshot,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct WorkspaceSession {
    root: Option<String>,
    open_files: Vec<WorkspaceFileRef>,
    dirty_sources: Vec<String>,
    active_file: Option<WorkspaceFileRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct StudioLogEntry {
    timestamp: u64,
    channel: String,
    severity: String,
    message: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct LocalSourceHistoryEntry {
    id: String,
    path: String,
    saved_at_unix_ms: u64,
    contents: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct LocalSourceHistoryStore {
    schema_version: u32,
    workspace_root: String,
    entries: Vec<LocalSourceHistoryEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryBuffer {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    missing_original: bool,
    path: String,
    contents: String,
    baseline_hash: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecoverySnapshotStore {
    schema_version: u32,
    workspace_root: String,
    saved_at_unix_ms: u64,
    files: Vec<RecoveryBuffer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryBufferInput {
    #[serde(default)]
    unavailable: bool,
    path: String,
    contents: String,
    baseline_hash: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecoverySnapshotResult {
    saved_at_unix_ms: Option<u64>,
    files: Vec<RecoveryFileResult>,
    unavailable: Vec<RecoveryBuffer>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryFileResult {
    path: String,
    contents: String,
    disk_matches: bool,
}

#[derive(Serialize)]
struct LocalSourceHistoryVersionSummary {
    id: String,
    saved_at_unix_ms: u64,
    size_bytes: usize,
}

#[derive(Serialize)]
struct LocalSourceHistorySnapshot {
    path: String,
    versions: Vec<LocalSourceHistoryVersionSummary>,
}

#[derive(Serialize)]
struct LocalSourceHistoryVersion {
    id: String,
    path: String,
    saved_at_unix_ms: u64,
    contents: String,
}

#[derive(Serialize)]
struct SaveSourceReport {
    project: ProjectSnapshot,
    history_warning: Option<String>,
}

#[derive(Serialize)]
struct GitStatusSnapshot {
    root: String,
    branch: Option<String>,
    head: Option<String>,
    change_count: usize,
    truncated: bool,
    changes: Vec<GitStatusChange>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
struct GitStatusChange {
    path: String,
    previous_path: Option<String>,
    index_status: String,
    worktree_status: String,
    state: String,
    category: String,
}

#[derive(Serialize)]
struct GitDiffSnapshot {
    path: String,
    state: String,
    staged: String,
    unstaged: String,
}

#[derive(Serialize)]
struct GitBlameSnapshot {
    path: String,
    lines: Vec<GitBlameLine>,
}

#[derive(Serialize)]
struct GitBlameLine {
    line_number: usize,
    commit: String,
    author: String,
    author_time_unix_seconds: i64,
    summary: String,
    content: String,
    committed: bool,
}

#[derive(Serialize)]
struct GitHistorySnapshot {
    commits: Vec<GitCommit>,
}

#[derive(Serialize)]
struct GitBranchesSnapshot {
    branches: Vec<String>,
    branch_heads: Vec<GitBranchHead>,
    status: GitStatusSnapshot,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitBranchHead {
    name: String,
    head: String,
}

#[derive(Serialize)]
struct GitBranchCreateReport {
    branches: Option<GitBranchesSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitBranchSwitchReport {
    branches: Option<GitBranchesSnapshot>,
    project: ProjectSnapshot,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitBranchMergeReport {
    branches: Option<GitBranchesSnapshot>,
    project: Option<ProjectSnapshot>,
    fast_forwarded: bool,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitBranchDeleteReport {
    branches: Option<GitBranchesSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitTagsSnapshot {
    tags: Vec<GitTag>,
    status: GitStatusSnapshot,
}

#[derive(Serialize)]
struct GitTag {
    name: String,
    object_type: String,
    target: String,
    annotation_subject: String,
}

#[derive(Serialize)]
struct GitTagCreateReport {
    tags: Option<GitTagsSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitStashesSnapshot {
    stashes: Vec<GitStash>,
    status: GitStatusSnapshot,
}

#[derive(Serialize)]
struct GitStash {
    selector: String,
    hash: String,
    subject: String,
}

#[derive(Serialize)]
struct GitStashCreateReport {
    stashes: Option<GitStashesSnapshot>,
    project: Option<ProjectSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitStashApplyReport {
    applied: bool,
    details: String,
    stashes: Option<GitStashesSnapshot>,
    project: Option<ProjectSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitStashDropReport {
    stashes: Option<GitStashesSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitCommitReport {
    hash: Option<String>,
    message: String,
    status: Option<GitStatusSnapshot>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct GitCommit {
    hash: String,
    date: String,
    subject: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
struct WorkspaceFileRef {
    kind: String,
    path: String,
}

#[tauri::command(async)]
fn get_last_workspace(app: AppHandle) -> Result<Option<String>, String> {
    let value = read_application_state(&state_file(&app)?)?;
    Ok(value.get("last_workspace").and_then(Value::as_str).map(str::to_owned))
}

#[tauri::command(async)]
fn append_studio_logs(app: AppHandle, entries: Vec<StudioLogEntry>) -> Result<(), String> {
    if entries.len() > MAX_STUDIO_LOG_ENTRIES_PER_WRITE {
        return Err(format!("a console write may contain at most {MAX_STUDIO_LOG_ENTRIES_PER_WRITE} entries"));
    }
    if entries.is_empty() {
        return Ok(());
    }
    let directory = app.path().app_config_dir()
        .map_err(|error| format!("cannot resolve UC Studio config directory for logs: {error}"))?
        .join("logs");
    let _guard = STUDIO_LOG_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    append_studio_log_entries_to(&directory, &entries, STUDIO_LOG_MAX_BYTES, STUDIO_LOG_BACKUPS)
        .map_err(|error| format!("cannot append UC Studio log file: {error}"))
}

#[tauri::command(async)]
fn read_studio_logs(app: AppHandle) -> Result<Vec<StudioLogEntry>, String> {
    let directory = app.path().app_config_dir()
        .map_err(|error| format!("cannot resolve UC Studio config directory for logs: {error}"))?
        .join("logs");
    let _guard = STUDIO_LOG_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    read_studio_log_entries_from(&directory, MAX_STUDIO_LOG_ENTRIES_IN_MEMORY)
        .map_err(|error| format!("cannot read UC Studio log files: {error}"))
}

#[tauri::command(async)]
fn git_status(state: State<'_, StudioState>) -> Result<GitStatusSnapshot, String> {
    git_status_for_workspace(&current_workspace(&state)?)
}

#[tauri::command(async)]
fn git_initialize_repository(state: State<'_, StudioState>) -> Result<GitStatusSnapshot, String> {
    let root = fs::canonicalize(current_workspace(&state)?)
        .map_err(|error| format!("cannot resolve UC project root for Git initialization: {error}"))?;
    let repository_output = git_command_output(&root, &["rev-parse", "--show-toplevel"])?;
    if repository_output.status.success() {
        let repository_path = String::from_utf8_lossy(&repository_output.stdout).trim().to_owned();
        let repository_root = fs::canonicalize(&repository_path)
            .map_err(|error| format!("cannot resolve Git repository root {repository_path}: {error}"))?;
        return if repository_root == root {
            Err("this project already has a Git repository; refresh Git status instead".to_owned())
        } else {
            Err(format!(
                "this project is inside the Git repository at {}; open that directory as the UC project",
                repository_root.display(),
            ))
        };
    }

    let bare_output = git_command_output(&root, &["rev-parse", "--is-bare-repository"])?;
    if bare_output.status.success() && String::from_utf8_lossy(&bare_output.stdout).trim() == "true" {
        return Err("a bare Git repository cannot be initialized as a UC project repository".to_owned());
    }
    let git_marker = root.join(".git");
    match fs::symlink_metadata(&git_marker) {
        Ok(_) => return Err("a .git entry already exists; refusing to replace or reinitialize it".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot inspect {}: {error}", git_marker.display())),
    }

    run_git_command(&root, &["init", "--quiet"])?;
    git_status_for_workspace(&root)
}

#[tauri::command(async)]
fn git_diff(state: State<'_, StudioState>, relative_path: String) -> Result<GitDiffSnapshot, String> {
    let root = current_workspace(&state)?;
    validate_git_relative_path(&relative_path)?;
    let status = git_status_for_workspace(&root)?;
    let change = status.changes.iter().find(|change| change.path == relative_path)
        .ok_or_else(|| format!("'{relative_path}' is not in the current Git status list"))?;
    let staged = read_git_diff_for_path(
        &root,
        &["diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--unified=3", "--"],
        &relative_path,
    )?;
    let unstaged = read_git_diff_for_path(
        &root,
        &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--unified=3", "--"],
        &relative_path,
    )?;
    Ok(GitDiffSnapshot {
        path: relative_path,
        state: change.state.clone(),
        staged,
        unstaged,
    })
}

#[tauri::command(async)]
fn git_blame(state: State<'_, StudioState>, relative_path: String) -> Result<GitBlameSnapshot, String> {
    let root = current_workspace(&state)?;
    validate_git_relative_path(&relative_path)?;
    let status = git_status_for_workspace(&root)?;
    let change = status.changes.iter().find(|change| change.path == relative_path)
        .ok_or_else(|| format!("'{relative_path}' is not in the current Git status list"))?;
    if !matches!(change.state.as_str(), "modified" | "changed") {
        return Err("blame is available for tracked files with committed history; added, deleted, renamed, conflicted, and untracked paths are not supported".to_owned());
    }
    let args = [
        OsString::from("blame"),
        OsString::from("--line-porcelain"),
        OsString::from("--no-progress"),
        OsString::from("--"),
        OsString::from(&relative_path),
    ];
    let output = git_command_output_os(&root, &args)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            format!("Git blame failed with exit code {:?}", output.status.code())
        } else {
            format!("Git blame failed: {detail}")
        });
    }
    if output.stdout.len() > MAX_GIT_BLAME_OUTPUT_BYTES {
        return Err("Git blame output exceeds the 2 MiB Studio limit".to_owned());
    }
    Ok(GitBlameSnapshot {
        path: relative_path,
        lines: parse_git_blame_porcelain(&output.stdout)?,
    })
}

#[tauri::command(async)]
fn git_stage_file(
    state: State<'_, StudioState>,
    relative_path: String,
    stage: bool,
) -> Result<GitStatusSnapshot, String> {
    let root = current_workspace(&state)?;
    validate_git_relative_path(&relative_path)?;
    let status = git_status_for_workspace(&root)?;
    let change = status.changes.iter().find(|change| change.path == relative_path)
        .ok_or_else(|| format!("'{relative_path}' is not in the current Git status list"))?;
    if !stage && change.state == "conflict" {
        return Err("resolve the merge conflict before unstaging this path".to_owned());
    }
    let operation = if stage { "add" } else { "restore" };
    let mut args = vec![OsString::from(operation)];
    if stage {
        args.push(OsString::from("--"));
    } else {
        args.extend([OsString::from("--staged"), OsString::from("--")]);
    }
    args.push(OsString::from(&relative_path));
    let output = git_command_output_os(&root, &args)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            format!("Git {operation} failed with exit code {:?}", output.status.code())
        } else {
            format!("Git {operation} failed: {detail}")
        });
    }
    git_status_for_workspace(&root)
}

#[tauri::command(async)]
fn git_commit(
    state: State<'_, StudioState>,
    expected_staged_paths: Vec<String>,
    expected_branch: Option<String>,
    expected_head: Option<String>,
    message: String,
) -> Result<GitCommitReport, String> {
    let root = current_workspace(&state)?;
    let message = message.replace("\r\n", "\n").replace('\r', "\n");
    let message = message.trim().to_owned();
    if message.is_empty() {
        return Err("enter a commit message before creating a local commit".to_owned());
    }
    if message.len() > MAX_GIT_COMMIT_MESSAGE_BYTES {
        return Err(format!("commit message exceeds the {MAX_GIT_COMMIT_MESSAGE_BYTES}-byte Studio limit"));
    }
    if message.chars().any(|character| character.is_control() && character != '\n' && character != '\t') {
        return Err("commit message contains an unsupported control character".to_owned());
    }

    let status = git_status_for_workspace(&root)?;
    if status.truncated {
        return Err("refresh Git status after reducing the change list below the Studio display limit before committing".to_owned());
    }
    if status.branch != expected_branch {
        return Err("the current branch changed after review. Refresh Git status before committing".to_owned());
    }
    if status.head != expected_head {
        return Err("the current commit changed after review. Refresh Git status before committing".to_owned());
    }
    if status.changes.iter().any(|change| change.state == "conflict") {
        return Err("resolve all merge conflicts before creating a commit".to_owned());
    }

    let mut expected = BTreeSet::new();
    for path in expected_staged_paths {
        validate_git_relative_path(&path)?;
        if !expected.insert(path.clone()) {
            return Err(format!("the reviewed staged path list contains a duplicate path: {path}"));
        }
    }
    if expected.is_empty() {
        return Err("stage at least one file before creating a local commit".to_owned());
    }
    let staged = status.changes.iter()
        .filter(|change| git_change_is_staged(change))
        .map(|change| change.path.clone())
        .collect::<BTreeSet<_>>();
    if staged != expected {
        return Err("the staged paths changed after review. Refresh Git status and review the current staged changes".to_owned());
    }

    // This action commits only the index snapshot the user reviewed. Suppress repository hooks and
    // external signing so an imported project cannot execute scripts or launch a signer here.
    let hooks_directory = create_git_hooks_directory()?;
    let mut hooks_setting = OsString::from("core.hooksPath=");
    hooks_setting.push(hooks_directory.as_os_str());
    let args = vec![
        OsString::from("-c"),
        hooks_setting,
        OsString::from("-c"),
        OsString::from("commit.gpgSign=false"),
        OsString::from("commit"),
        OsString::from("--message"),
        OsString::from(&message),
    ];
    let output = git_command_output_os(&root, &args);
    let cleanup_warning = fs::remove_dir(&hooks_directory).err()
        .map(|error| format!("cannot remove temporary empty Git hooks directory {}: {error}", hooks_directory.display()));
    let output = output?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            format!("Git commit failed with exit code {:?}", output.status.code())
        } else {
            format!("Git commit failed: {detail}")
        });
    }
    let mut warnings = Vec::new();
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let hash = match git_command_output(&root, &["rev-parse", "--verify", "HEAD"]) {
        Ok(output) if output.status.success() => match String::from_utf8(output.stdout) {
            Ok(value) => {
                let value = value.trim().to_owned();
                if !value.is_empty() && value.chars().all(|character| character.is_ascii_hexdigit()) {
                    Some(value)
                } else {
                    warnings.push("commit succeeded, but Git returned an invalid commit ID".to_owned());
                    None
                }
            }
            Err(error) => {
                warnings.push(format!("commit succeeded, but the commit ID was not UTF-8: {error}"));
                None
            }
        },
        Ok(_) => {
            warnings.push("commit succeeded, but Git could not read the new commit ID".to_owned());
            None
        }
        Err(error) => {
            warnings.push(format!("commit succeeded, but Git could not read the new commit ID: {error}"));
            None
        }
    };
    let status = match git_status_for_workspace(&root) {
        Ok(status) => Some(status),
        Err(error) => {
            warnings.push(format!("commit succeeded, but Git status could not be refreshed: {error}"));
            None
        }
    };
    Ok(GitCommitReport {
        hash,
        message,
        status,
        warnings,
    })
}

#[tauri::command(async)]
fn git_branches(state: State<'_, StudioState>) -> Result<GitBranchesSnapshot, String> {
    git_branches_for_workspace(&current_workspace(&state)?)
}

#[tauri::command(async)]
fn git_create_and_switch_branch(
    state: State<'_, StudioState>,
    branch: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
) -> Result<GitBranchCreateReport, String> {
    let root = current_workspace(&state)?;
    validate_git_branch_change(&root, expected_branch.as_deref(), expected_head.as_deref())?;
    validate_git_branch_name(&root, &branch)?;
    let args = vec![
        OsString::from("switch"),
        OsString::from("--create"),
        OsString::from("--no-track"),
        OsString::from(&branch),
    ];
    let (_, cleanup_warning) = run_git_command_with_hooks_disabled(&root, &args)?;
    let mut warnings = Vec::new();
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let branches = match git_branches_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("branch created and switched, but the branch list could not be refreshed: {error}"));
            None
        }
    };
    Ok(GitBranchCreateReport { branches, warnings })
}

#[tauri::command(async)]
fn git_switch_branch(
    app: AppHandle,
    state: State<'_, StudioState>,
    branch: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
) -> Result<GitBranchSwitchReport, String> {
    let root = current_workspace(&state)?;
    let status = validate_git_branch_change(&root, expected_branch.as_deref(), expected_head.as_deref())?;
    validate_git_branch_name(&root, &branch)?;
    let current_branches = git_branches_for_workspace(&root)?;
    if !current_branches.branches.iter().any(|candidate| candidate == &branch) {
        return Err(format!("'{branch}' is not an available local branch"));
    }
    if status.branch.as_deref() == Some(&branch) {
        return Err("that branch is already active".to_owned());
    }
    let old_head = status.head.clone().ok_or("cannot switch from an unborn repository without a current commit")?;
    ensure_branch_project_manifest_unchanged(&root, &old_head, &branch)?;

    let (_, cleanup_warning) = run_git_command_with_hooks_disabled(
        &root,
        &[OsString::from("switch"), OsString::from("--no-guess"), OsString::from(&branch)],
    )?;

    let project = match project_snapshot(&app, &root) {
        Ok(project) => project,
        Err(error) => {
            let rollback = restore_git_branch(&root, status.branch.as_deref(), Some(&old_head));
            return Err(match rollback {
                Ok(()) => format!("branch switch was rolled back because the selected branch could not be loaded as a UC project: {error}"),
                Err(rollback_error) => format!("branch switched, but UC project refresh failed: {error}; restoring the previous branch also failed: {rollback_error}"),
            });
        }
    };
    let mut warnings = Vec::new();
    if let Err(error) = set_project_source_context(&state, &root, &project) {
        warnings.push(format!("branch switched, but UC source context could not be refreshed: {error}"));
    }
    if let Err(error) = reset_language_server(&state) {
        warnings.push(format!("branch switched, but the language server could not be reset: {error}"));
    }
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let branches = match git_branches_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("branch switched, but local Git status could not be refreshed: {error}"));
            None
        }
    };
    Ok(GitBranchSwitchReport {
        branches,
        project,
        warnings,
    })
}

#[tauri::command(async)]
fn git_merge_branch_fast_forward(
    app: AppHandle,
    state: State<'_, StudioState>,
    branch: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
    expected_target_head: String,
) -> Result<GitBranchMergeReport, String> {
    let root = current_workspace(&state)?;
    let status = validate_git_branch_change(&root, expected_branch.as_deref(), expected_head.as_deref())?;
    if status.branch.is_none() {
        return Err("check out a local branch before merging another branch".to_owned());
    }
    let old_head = status.head.clone().ok_or("cannot merge from an unborn repository")?;
    validate_git_branch_name(&root, &branch)?;
    if status.branch.as_deref() == Some(&branch) {
        return Err("the active branch cannot be merged into itself".to_owned());
    }
    if !valid_git_object_id(&expected_target_head) {
        return Err("the reviewed target branch commit ID is invalid".to_owned());
    }
    let branches = git_branches_for_workspace(&root)?;
    let current_target_head = branches.branch_heads.iter().find(|reference| reference.name == branch).map(|reference| &reference.head)
        .ok_or_else(|| format!("'{branch}' is not an available local branch"))?;
    if current_target_head != &expected_target_head {
        return Err("the selected branch changed after review. Refresh the branch list before merging".to_owned());
    }
    ensure_git_project_manifest_unchanged(
        &root,
        &old_head,
        &expected_target_head,
        &format!("local branch '{branch}'"),
    )?;
    let ancestor = git_command_output_os(
        &root,
        &[
            OsString::from("merge-base"),
            OsString::from("--is-ancestor"),
            OsString::from(&old_head),
            OsString::from(&expected_target_head),
        ],
    )?;
    if !ancestor.status.success() {
        return if ancestor.status.code() == Some(1) {
            Err("the selected branch is not ahead of the current branch; only fast-forward merges are supported".to_owned())
        } else {
            let detail = String::from_utf8_lossy(&ancestor.stderr).trim().to_owned();
            Err(if detail.is_empty() {
                "Git could not determine whether this branch can fast-forward".to_owned()
            } else {
                format!("Git could not determine whether this branch can fast-forward: {detail}")
            })
        };
    }
    let args = [
        OsString::from("merge"),
        OsString::from("--ff-only"),
        OsString::from("--no-edit"),
        OsString::from(&expected_target_head),
    ];
    let (_, cleanup_warning) = run_git_command_with_hooks_disabled(&root, &args)?;
    let mut warnings = Vec::new();
    let project = match project_snapshot(&app, &root) {
        Ok(project) => {
            if let Err(error) = set_project_source_context(&state, &root, &project) {
                warnings.push(format!("branch merged, but UC source context could not be refreshed: {error}"));
            }
            if let Err(error) = reset_language_server(&state) {
                warnings.push(format!("branch merged, but the language server could not be reset: {error}"));
            }
            Some(project)
        }
        Err(error) => {
            warnings.push(format!("fast-forward merge completed, but the UC project could not be refreshed: {error}"));
            if let Err(error) = clear_project_source_context(&state) {
                warnings.push(format!("UC source context could not be cleared after the merge: {error}"));
            }
            if let Err(error) = reset_language_server(&state) {
                warnings.push(format!("language server could not be reset after the merge: {error}"));
            }
            None
        }
    };
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let branches = match git_branches_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("branch merged, but local Git status could not be refreshed: {error}"));
            None
        }
    };
    Ok(GitBranchMergeReport {
        branches,
        project,
        fast_forwarded: old_head != expected_target_head,
        warnings,
    })
}

#[tauri::command(async)]
fn git_delete_merged_branch(
    state: State<'_, StudioState>,
    branch: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
    expected_target_head: String,
) -> Result<GitBranchDeleteReport, String> {
    let root = current_workspace(&state)?;
    let status = validate_git_branch_change(&root, expected_branch.as_deref(), expected_head.as_deref())?;
    validate_git_branch_name(&root, &branch)?;
    if status.branch.as_deref() == Some(&branch) {
        return Err("the active branch cannot be deleted".to_owned());
    }
    if !valid_git_object_id(&expected_target_head) {
        return Err("the reviewed target branch commit ID is invalid".to_owned());
    }
    let branches = git_branches_for_workspace(&root)?;
    let current_target_head = branches.branch_heads.iter().find(|reference| reference.name == branch).map(|reference| &reference.head)
        .ok_or_else(|| format!("'{branch}' is not an available local branch"))?;
    if current_target_head != &expected_target_head {
        return Err("the selected branch changed after review. Refresh the branch list before deleting it".to_owned());
    }
    let args = [
        OsString::from("branch"),
        OsString::from("--delete"),
        OsString::from("--"),
        OsString::from(&branch),
    ];
    let (_, cleanup_warning) = run_git_command_with_hooks_disabled(&root, &args)?;
    let mut warnings = Vec::new();
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let branches = match git_branches_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("branch deleted, but the local branch list could not be refreshed: {error}"));
            None
        }
    };
    Ok(GitBranchDeleteReport { branches, warnings })
}

#[tauri::command(async)]
fn git_tags(state: State<'_, StudioState>) -> Result<GitTagsSnapshot, String> {
    git_tags_for_workspace(&current_workspace(&state)?)
}

#[tauri::command(async)]
fn git_create_annotated_tag(
    state: State<'_, StudioState>,
    name: String,
    annotation: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
) -> Result<GitTagCreateReport, String> {
    let root = current_workspace(&state)?;
    let status = git_status_for_workspace(&root)?;
    if status.branch != expected_branch || status.head != expected_head {
        return Err("the active branch or commit changed after review. Refresh tags before creating one".to_owned());
    }
    let head = status.head.ok_or("cannot tag an unborn repository without a current commit")?;
    validate_git_tag_name(&root, &name)?;
    let annotation = annotation.replace("\r\n", "\n").replace('\r', "\n").trim().to_owned();
    if annotation.is_empty() {
        return Err("enter a tag annotation before creating the tag".to_owned());
    }
    if annotation.len() > MAX_GIT_COMMIT_MESSAGE_BYTES {
        return Err(format!("tag annotation exceeds the {MAX_GIT_COMMIT_MESSAGE_BYTES}-byte Studio limit"));
    }
    if annotation.chars().any(|character| character.is_control() && character != '\n' && character != '\t') {
        return Err("tag annotation contains an unsupported control character".to_owned());
    }
    let args = [
        OsString::from("-c"),
        OsString::from("tag.gpgSign=false"),
        OsString::from("tag"),
        OsString::from("--annotate"),
        OsString::from("--message"),
        OsString::from(&annotation),
        OsString::from(&name),
        OsString::from(&head),
    ];
    let (output, cleanup_warning) = run_git_command_with_hooks_disabled(&root, &args)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            format!("Git tag creation failed with exit code {:?}", output.status.code())
        } else {
            format!("Git tag creation failed: {detail}")
        });
    }
    let (tags, mut warnings) = match git_tags_for_workspace(&root) {
        Ok(tags) => (Some(tags), Vec::new()),
        Err(error) => (None, vec![format!("tag created locally, but the tag list could not be refreshed: {error}")]),
    };
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    Ok(GitTagCreateReport { tags, warnings })
}

#[tauri::command(async)]
fn git_stashes(state: State<'_, StudioState>) -> Result<GitStashesSnapshot, String> {
    git_stashes_for_workspace(&current_workspace(&state)?)
}

#[tauri::command(async)]
fn git_create_stash(
    app: AppHandle,
    state: State<'_, StudioState>,
    message: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
    expected_changes: Vec<GitStatusChange>,
) -> Result<GitStashCreateReport, String> {
    let root = current_workspace(&state)?;
    let review = git_stashes_for_workspace(&root)?;
    validate_git_stash_create_review(
        &review.status,
        expected_branch.as_deref(),
        expected_head.as_deref(),
        &expected_changes,
    )?;
    if review.status.head.is_none() {
        return Err("cannot create a stash before the repository has a commit".to_owned());
    }
    let message = message.replace("\r\n", "\n").replace('\r', "\n").trim().to_owned();
    if message.is_empty() {
        return Err("enter a description for the stash".to_owned());
    }
    if message.len() > MAX_GIT_COMMIT_MESSAGE_BYTES {
        return Err(format!("stash description exceeds the {MAX_GIT_COMMIT_MESSAGE_BYTES}-byte Studio limit"));
    }
    if message.chars().any(|character| character.is_control() && character != '\n' && character != '\t') {
        return Err("stash description contains an unsupported control character".to_owned());
    }
    let args = [
        OsString::from("stash"),
        OsString::from("push"),
        OsString::from("--include-untracked"),
        OsString::from("--message"),
        OsString::from(&message),
    ];
    let (_, cleanup_warning) = run_git_command_with_hooks_disabled(&root, &args)?;
    let mut warnings = Vec::new();
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let stashes = match git_stashes_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("stash created locally, but the stash list could not be refreshed: {error}"));
            None
        }
    };
    let project = refresh_project_after_git_stash(&app, &state, &root, &mut warnings);
    Ok(GitStashCreateReport { stashes, project, warnings })
}

#[tauri::command(async)]
fn git_apply_stash(
    app: AppHandle,
    state: State<'_, StudioState>,
    selector: String,
    expected_hash: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
) -> Result<GitStashApplyReport, String> {
    let root = current_workspace(&state)?;
    let review = git_stashes_for_workspace(&root)?;
    validate_git_stash_apply_review(&review.status, expected_branch.as_deref(), expected_head.as_deref())?;
    let stash = reviewed_git_stash(&review.stashes, &selector, &expected_hash)?;
    if git_stash_changes_project_manifest(&root, &stash.hash)? {
        return Err("this stash changes uc.project; applying it is disabled to keep the open project definition stable".to_owned());
    }
    let args = [
        OsString::from("stash"),
        OsString::from("apply"),
        OsString::from("--index"),
        OsString::from(&stash.selector),
    ];
    let (output, cleanup_warning) = git_command_output_with_hooks_disabled(&root, &args)?;
    let applied = output.status.success();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let details = [stdout, stderr].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
    let mut warnings = Vec::new();
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let stashes = match git_stashes_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("stash apply finished, but Git status and stash entries could not be refreshed: {error}"));
            None
        }
    };
    let project = refresh_project_after_git_stash(&app, &state, &root, &mut warnings);
    Ok(GitStashApplyReport { applied, details, stashes, project, warnings })
}

#[tauri::command(async)]
fn git_drop_stash(
    state: State<'_, StudioState>,
    selector: String,
    expected_hash: String,
    expected_branch: Option<String>,
    expected_head: Option<String>,
) -> Result<GitStashDropReport, String> {
    let root = current_workspace(&state)?;
    let review = git_stashes_for_workspace(&root)?;
    validate_git_stash_branch_snapshot(&review.status, expected_branch.as_deref(), expected_head.as_deref())?;
    let stash = reviewed_git_stash(&review.stashes, &selector, &expected_hash)?;
    let args = [OsString::from("stash"), OsString::from("drop"), OsString::from(&stash.selector)];
    let (_, cleanup_warning) = run_git_command_with_hooks_disabled(&root, &args)?;
    let mut warnings = Vec::new();
    if let Some(warning) = cleanup_warning {
        warnings.push(warning);
    }
    let stashes = match git_stashes_for_workspace(&root) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warnings.push(format!("stash was dropped locally, but the stash list could not be refreshed: {error}"));
            None
        }
    };
    Ok(GitStashDropReport { stashes, warnings })
}

#[tauri::command(async)]
fn git_history(state: State<'_, StudioState>) -> Result<GitHistorySnapshot, String> {
    let root = current_workspace(&state)?;
    let _ = git_status_for_workspace(&root)?;
    let head = git_command_output(&root, &["rev-parse", "--verify", "HEAD"])?;
    if !head.status.success() {
        return Ok(GitHistorySnapshot { commits: Vec::new() });
    }
    let output = run_git_command(
        &root,
        &["log", "--no-color", "--date=short", "--format=%H%x09%ad%x09%s", "-n", "50"],
    )?;
    if output.stdout.len() > MAX_GIT_HISTORY_OUTPUT_BYTES {
        return Err("Git history output exceeds the 256 KiB Studio limit".to_owned());
    }
    let contents = String::from_utf8(output.stdout)
        .map_err(|error| format!("Git history is not UTF-8: {error}"))?;
    let commits = contents.lines().filter_map(|line| {
        let mut fields = line.splitn(3, '\t');
        Some(GitCommit {
            hash: fields.next()?.to_owned(),
            date: fields.next()?.to_owned(),
            subject: fields.next().unwrap_or_default().to_owned(),
        })
    }).collect();
    Ok(GitHistorySnapshot { commits })
}

#[tauri::command(async)]
fn get_workspace_session(app: AppHandle) -> Result<WorkspaceSession, String> {
    let value = read_application_state(&state_file(&app)?)?;
    Ok(WorkspaceSession {
        root: value.get("last_workspace").and_then(Value::as_str).map(str::to_owned),
        open_files: value.get("open_files").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|item| serde_json::from_value(item.clone()).ok()).collect(),
        dirty_sources: string_array(value.get("dirty_sources")),
        active_file: value.get("active_file").and_then(|item| serde_json::from_value(item.clone()).ok()),
    })
}

#[tauri::command(async)]
fn save_open_files(
    app: AppHandle,
    state: State<'_, StudioState>,
    workspace_root: String,
    open_files: Vec<WorkspaceFileRef>,
    dirty_sources: Vec<String>,
    active_file: Option<WorkspaceFileRef>,
) -> Result<(), String> {
    let root = current_workspace(&state)?;
    let requested_root = fs::canonicalize(&workspace_root).map_err(|error| format!("cannot resolve workspace session root: {error}"))?;
    if requested_root != root {
        return Err("workspace changed before its open files could be saved".to_owned());
    }
    let open_files = validate_session_files(&root, open_files)?;
    let dirty_sources = validate_session_source_paths(&root, dirty_sources)?;
    if dirty_sources.iter().any(|path| !open_files.iter().any(|file| file.kind == "source" && file.path == *path)) {
        return Err("dirty session sources must also be open".to_owned());
    }
    if active_file.as_ref().is_some_and(|file| !open_files.contains(file)) {
        return Err("active session file must be open".to_owned());
    }
    let path = state_file(&app)?;
    save_workspace_session_state(
        &path,
        &root.to_string_lossy(),
        &open_files,
        &dirty_sources,
        active_file.as_ref(),
    )
}

#[tauri::command(async)]
fn save_recovery_snapshot(
    app: AppHandle,
    state: State<'_, StudioState>,
    workspace_root: String,
    files: Vec<RecoveryBufferInput>,
    retain_paths: Option<Vec<String>>,
) -> Result<(), String> {
    let root = current_workspace(&state)?;
    let requested_root = fs::canonicalize(&workspace_root)
        .map_err(|error| format!("cannot resolve recovery snapshot workspace: {error}"))?;
    if requested_root != root {
        return Err("workspace changed before its recovery snapshot could be saved".to_owned());
    }
    let context = state.source_context.lock()
        .map_err(|_| "UC project source context is unavailable")?
        .clone()
        .ok_or("UC project source context is unavailable")?;
    if context.root != root {
        return Err("UC project source set does not match the recovery workspace".to_owned());
    }

    let _guard = RECOVERY_SNAPSHOT_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if files.len() > MAX_RECOVERY_BUFFER_FILES {
        return Err(format!("recovery snapshot exceeds the {MAX_RECOVERY_BUFFER_FILES}-file limit"));
    }
    let mut total_bytes = 0usize;
    let mut seen = HashSet::with_capacity(files.len());
    let mut buffers = Vec::with_capacity(files.len());
    for file in files {
        validate_recovery_source_path(&file.path)?;
        if !seen.insert(file.path.clone()) {
            return Err(format!("recovery snapshot contains duplicate source path '{}'", file.path));
        }
        if !file.unavailable || !context.previously_read.contains(&file.path) {
            require_included_source(&context, &root, &file.path)?;
        }
        if !is_recovery_hash(&file.baseline_hash) {
            return Err(format!("recovery snapshot has an invalid baseline hash for '{}'", file.path));
        }
        if file.contents.len() as u64 > MAX_SOURCE_BYTES {
            return Err(format!("recovery buffer '{}' exceeds the 10 MiB source limit", file.path));
        }
        total_bytes = total_bytes.saturating_add(file.contents.len());
        if total_bytes > MAX_RECOVERY_SNAPSHOT_BYTES {
            return Err("recovery snapshot exceeds the 32 MiB storage limit".to_owned());
        }
        let missing_original = recovery_content_hash(file.contents.as_bytes()) == file.baseline_hash;
        if missing_original && !(file.unavailable && context.previously_read.contains(&file.path)
            && output_watch::missing_source(&root, &file.path)) {
            continue;
        }
        buffers.push(RecoveryBuffer {
            missing_original,
            path: file.path,
            contents: file.contents,
            baseline_hash: file.baseline_hash,
        });
    }

    let retain = retain_paths.unwrap_or_default();
    if !retain.is_empty() {
        // Retain only validated drafts from this workspace's existing snapshot.
        // Never open a missing or excluded source to reconstruct its contents.
        if let Some(previous) = read_recovery_snapshot(&app, &root)? {
            retain_recovery_buffers(&mut buffers, previous.files, &retain)?;
        }
    }
    if buffers.is_empty() {
        return clear_recovery_snapshot(&app, &root);
    }
    let timestamp_nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let store = RecoverySnapshotStore {
        schema_version: 1,
        workspace_root: root.to_string_lossy().into_owned(),
        saved_at_unix_ms: timestamp_nanos.saturating_div(1_000_000).min(u64::MAX as u128) as u64,
        files: buffers,
    };
    let serialized = serde_json::to_vec(&store)
        .map_err(|error| format!("cannot serialize UC Studio recovery snapshot: {error}"))?;
    if serialized.len() > MAX_RECOVERY_SNAPSHOT_BYTES {
        return Err("recovery snapshot exceeds the 32 MiB storage limit".to_owned());
    }
    persist_recovery_snapshot(&app, &root, &serialized)
}

fn retain_recovery_buffers(
    buffers: &mut Vec<RecoveryBuffer>, previous: Vec<RecoveryBuffer>, retain: &[String],
) -> Result<(), String> {
    let paths: HashSet<_> = retain.iter().collect();
    for draft in previous {
        if !paths.contains(&draft.path) { continue; }
        if let Some(current) = buffers.iter().find(|item| item.path == draft.path) {
            if current.contents != draft.contents {
                return Err(format!("a retained draft already exists for {}", draft.path));
            }
            continue;
        }
        if buffers.len() >= MAX_RECOVERY_BUFFER_FILES {
            return Err("retained drafts would exceed the recovery file limit".into());
        }
        buffers.push(draft);
    }
    Ok(())
}

#[tauri::command(async)]
fn get_recovery_snapshot(
    app: AppHandle,
    state: State<'_, StudioState>,
) -> Result<RecoverySnapshotResult, String> {
    let root = current_workspace(&state)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source context is unavailable")?
        .clone()
        .ok_or("UC project source context is unavailable")?;
    if context.root != root {
        return Err("UC project source set does not match the recovery workspace".to_owned());
    }

    let _guard = RECOVERY_SNAPSHOT_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(store) = read_recovery_snapshot(&app, &root)? else {
        return Ok(RecoverySnapshotResult {
            saved_at_unix_ms: None,
            files: Vec::new(),
            unavailable: Vec::new(),
        });
    };
    let mut files = Vec::with_capacity(store.files.len());
    let mut unavailable = Vec::new();
    for buffer in store.files {
        if require_included_source(&context, &root, &buffer.path).is_err() {
            unavailable.push(buffer);
            continue;
        }
        let absolute = match resolve_source(&root, &buffer.path) {
            Ok(path) => path,
            Err(_) => {
                unavailable.push(buffer);
                continue;
            }
        };
        let disk_contents = match read_recovery_source_contents(&absolute) {
            Some(contents) => contents,
            None => {
                unavailable.push(buffer);
                continue;
            }
        };
        if std::str::from_utf8(&disk_contents).is_err() {
            unavailable.push(buffer);
            continue;
        }
        // A save may have committed some or all files before the snapshot
        // could be refreshed. Compare exact bytes, independent of the baseline.
        if disk_contents == buffer.contents.as_bytes() { continue; }
        files.push(RecoveryFileResult {
            path: buffer.path,
            contents: buffer.contents,
            disk_matches: recovery_content_hash(&disk_contents) == buffer.baseline_hash,
        });
    }
    Ok(RecoverySnapshotResult {
        saved_at_unix_ms: Some(store.saved_at_unix_ms),
        files,
        unavailable,
    })
}

fn read_recovery_source_contents(path: &Path) -> Option<Vec<u8>> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut contents = Vec::new();
    file.take(MAX_SOURCE_BYTES + 1).read_to_end(&mut contents).ok()?;
    (contents.len() as u64 <= MAX_SOURCE_BYTES).then_some(contents)
}

#[tauri::command(async)]
fn open_project(app: AppHandle, state: State<'_, StudioState>, path: String) -> Result<ProjectSnapshot, String> {
    let requested = PathBuf::from(path);
    let metadata = fs::symlink_metadata(&requested)
        .map_err(|error| format!("cannot inspect workspace {}: {error}", requested.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("workspace must be a regular directory, not a symlink".to_owned());
    }
    let root = fs::canonicalize(&requested)
        .map_err(|error| format!("cannot resolve workspace {}: {error}", requested.display()))?;
    let manifest = root.join("uc.project");
    let manifest_metadata = fs::symlink_metadata(&manifest)
        .map_err(|error| format!("{} does not contain uc.project: {error}", root.display()))?;
    if manifest_metadata.file_type().is_symlink() || !manifest_metadata.is_file() {
        return Err("uc.project must be a regular file, not a symlink".to_owned());
    }

    let snapshot = project_snapshot(&app, &root)?;
    reset_language_server(&state)?;
    activate_workspace(&state, &root)?;
    set_project_source_context(&state, &root, &snapshot)?;
    save_last_workspace(&app, &root)?;
    Ok(snapshot)
}

struct MigrationReview {
    id: u64,
    root: PathBuf,
    models: Option<String>,
    source: Option<String>,
}

fn inside_migration_root(path: &Path, root: &Path) -> bool {
    path.ancestors().any(|ancestor| ancestor == root || cfg!(windows) &&
        ancestor.to_string_lossy().to_lowercase() == root.to_string_lossy().to_lowercase())
}

#[tauri::command(async)]
fn inspect_native_project(
    app: AppHandle, state: State<'_, StudioState>, directory: PathBuf, python: PathBuf,
) -> Result<Value, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let python = toolchains::selected_tool(&state, "python", &python)?;
    if !directory.is_absolute() || !directory.is_dir() {
        return Err("Choose an existing project folder using its full path.".into());
    }
    let root = directory.canonicalize().map_err(|e| e.to_string())?;
    if inside_migration_root(&python.canonicalize().map_err(|e| e.to_string())?, &root) ||
        inside_migration_root(&python, &directory) {
        return Err("Select a trusted interpreter outside the inspected project.".into());
    }
    let compiler = compiler_path(&app)?;
    let output = compiler_command(&compiler)
        .current_dir(compiler.parent().ok_or("Missing compiler folder")?)
        .arg("migrate").arg(&root).arg("--python").arg(python)
        .output().map_err(|e| format!("Cannot start project analysis: {e}"))?;
    if !output.status.success() {
        return Err(command_failure("Project analysis failed", &output));
    }
    if output.stdout.len() > 16 * 1024 * 1024 {
        return Err("Report too large for Studio. Choose a smaller folder.".into());
    }
    let mut report: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Cannot read the migration report.")?;
    if report["version"] != 1 || !report["files"].is_array() {
        return Err("Unsupported migration report. Check your compiler version.".into());
    }
    let models = report["models"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let source = report["source"].as_str().filter(|s| !s.is_empty() &&
        report["functionCount"].as_u64().unwrap_or_default() > 0).map(str::to_owned);
    let review = (models.is_some() || source.is_some()).then_some(MigrationReview {id, root, models, source});
    if review.is_some() {
        report["reviewId"] = json!(id);
    }
    *state.migration_review.lock().map_err(|_| "Cannot store migration preview")? = review;
    Ok(report)
}

fn checked_import(review: Option<&MigrationReview>, id: u64, parent: &Path, functions: bool) -> Result<String, String> {
    let review = review.filter(|r| r.id == id).ok_or("Preview expired. Analyze the project again.")?;
    if inside_migration_root(parent, &review.root) {
        return Err("Choose a destination outside the inspected project.".into());
    }
    (if functions { &review.source } else { &review.models }).clone()
        .ok_or_else(|| "No validated draft for this selection.".into())
}

fn write_import(root: &Path, contents: &str, functions: bool) -> Result<(), String> {
    let src = root.join("src");
    if src.canonicalize().map_err(|e| e.to_string())? != src {
        return Err("Unexpected source folder. Import stopped.".into());
    }
    let name = if functions { "imported.uc" } else { "models.uc" };
    let mut file = fs::OpenOptions::new().create_new(true).write(true)
        .open(src.join(name)).map_err(|e| format!("Cannot create {name}: {e}"))?;
    file.write_all(contents.as_bytes()).and_then(|_| file.sync_all())
        .map_err(|e| format!("Cannot finish {name}: {e}"))
}

#[tauri::command(async)]
fn create_project(
    app: AppHandle,
    state: State<'_, StudioState>,
    parent: String,
    name: String,
    target: String,
    additional_targets: Option<Vec<String>>,
    split_mode: String,
    source_root: Option<String>,
    framework: Option<String>,
    migration_id: Option<u64>,
    include_functions: Option<bool>,
) -> Result<ProjectSnapshot, String> {
    let mut arguments = project_init_arguments(
        &name,
        &target,
        additional_targets.as_deref(),
        &split_mode,
        source_root.as_deref(),
    )?;
    append_web_template(&mut arguments, framework.as_deref(), &target, &split_mode, additional_targets.as_deref())?;
    let parent = fs::canonicalize(parent).map_err(|error| format!("cannot resolve project folder: {error}"))?;
    if !parent.is_dir() {
        return Err("project parent must be a directory".to_owned());
    }
    let functions = include_functions.unwrap_or_default();
    let draft = if let Some(id) = migration_id {
        if framework.is_some() || source_root.as_deref() != Some("src") || split_mode != "single" {
            return Err("Import needs a plain project with a src folder.".into());
        }
        let review = state.migration_review.lock().map_err(|_| "Cannot read the migration preview")?;
        Some(checked_import(review.as_ref(), id, &parent, functions)?)
    } else { None };
    let project_root = parent.join(&name);
    if fs::symlink_metadata(&project_root).is_ok() {
        return Err(format!("project folder already exists: {}", project_root.display()));
    }

    let compiler = compiler_path(&app)?;
    let mut command = compiler_command(&compiler);
    command.current_dir(&parent).args(&arguments);
    let output = command.output()
        .map_err(|error| format!("cannot start the UC compiler: {error}"))?;
    if !output.status.success() {
        return Err(command_failure("project creation failed", &output));
    }
    let root = fs::canonicalize(&project_root)
        .map_err(|error| format!("cannot resolve new project {}: {error}", project_root.display()))?;
    if let Some(contents) = draft {
        if root != project_root { return Err("Project location changed. Import stopped.".into()); }
        write_import(&root, &contents, functions)?;
    }
    let snapshot = project_snapshot(&app, &root)?;
    reset_language_server(&state)?;
    activate_workspace(&state, &root)?;
    set_project_source_context(&state, &root, &snapshot)?;
    save_last_workspace(&app, &root)?;
    Ok(snapshot)
}

fn append_web_template(
    args: &mut Vec<String>,
    selection: Option<&str>,
    target: &str,
    split: &str,
    additional: Option<&[String]>,
) -> Result<(), String> {
    let Some(selection) = selection else { return Ok(()) };
    let (adapter, catalog) = match selection {
        "flask-catalog" => ("flask", true),
        "fastapi-catalog" => ("fastapi", true),
        other => (other, false),
    };
    uc_project::Framework::parse(adapter)?;
    if target != "python" || split != "single" || additional.is_some_and(|targets| !targets.is_empty()) {
        return Err("The web templates require Python only and a single output module.".into());
    }
    args.extend(["--framework".to_owned(), adapter.to_owned()]);
    if catalog {
        args.extend(["--template".to_owned(), "catalog".to_owned()]);
    }
    Ok(())
}

fn project_init_arguments(
    name: &str,
    target: &str,
    additional_targets: Option<&[String]>,
    split_mode: &str,
    source_root: Option<&str>,
) -> Result<Vec<String>, String> {
    if name.trim().is_empty()
        || name != name.trim()
        || name.contains(['/', '\\', ':', '='])
        || Path::new(&name).components().count() != 1
        || !matches!(Path::new(&name).components().next(), Some(Component::Normal(_)))
    {
        return Err("project name must be one folder name".to_owned());
    }
    if !matches!(target, "python" | "javascript" | "rust") {
        return Err("project target must be python, javascript, or rust".to_owned());
    }
    if !matches!(split_mode, "single" | "function") {
        return Err("project split mode must be single or function".to_owned());
    }
    let mut targets = vec![target.to_owned()];
    for additional in additional_targets.unwrap_or_default() {
        if !matches!(additional.as_str(), "python" | "javascript" | "rust") {
            return Err(format!("project target '{additional}' is unsupported"));
        }
        if targets.contains(additional) {
            return Err(format!("project target '{additional}' is selected more than once"));
        }
        targets.push(additional.clone());
    }
    let mut arguments = vec![
        "project".to_owned(),
        "init".to_owned(),
        name.to_owned(),
        "--target".to_owned(),
        target.to_owned(),
        "--split".to_owned(),
        split_mode.to_owned(),
    ];
    if targets.len() > 1 {
        let target_list = targets.join(",");
        arguments.extend(["--targets".to_owned(), target_list]);
    }
    if let Some(source_root) = source_root {
        if source_root.trim().is_empty() {
            return Err("UC source folder must be a non-empty project-relative path".to_owned());
        }
        arguments.extend(["--source-root".to_owned(), source_root.to_owned()]);
    }
    Ok(arguments)
}

#[tauri::command(async)]
fn source_revisions(state: State<'_, StudioState>, workspace: String, paths: Vec<String>) -> Result<Vec<Option<String>>, String> {
    let root = current_workspace(&state)?;
    if root.to_string_lossy() != workspace || paths.len() > 16 {
        return Err("invalid source watch request".into());
    }
    {
        let context = state.source_context.lock().map_err(|_| "source context unavailable")?;
        let active = context.as_ref().filter(|c| c.root == root).ok_or("source context changed")?;
        if paths.iter().any(|p| !active.sources.contains(p) && !active.excluded.contains(p)) {
            return Err("only active project sources can be watched".into());
        }
    }
    Ok(paths.iter().map(|p| output_watch::source_revision(&root, p)).collect())
}

fn write_source_copy(path: &Path, contents: &str) -> Result<(), String> {
    if contents.len() as u64 > MAX_SOURCE_BYTES || !path.is_absolute()
        || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc"))
    {
        return Err("Choose a new .uc file for a copy up to 10 MiB.".into());
    }
    let parent = path.parent().ok_or("Missing destination folder")?;
    let staged = stage_file(parent, true, |file| file.write_all(contents.as_bytes()))?;
    rename_file_no_replace(&staged, path).map_err(|error| {
        let _ = fs::remove_file(staged);
        format!("Cannot create a new copy. Choose an unused filename. {error}")
    })
}

#[tauri::command(async)]
fn save_source_copy(app: AppHandle, contents: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let Some(choice) = app.dialog().file().set_title("Save a new UC copy")
        .set_file_name("recovered.uc").add_filter("UC", &["uc"]).blocking_save_file()
    else { return Ok(false); };
    let path = choice.into_path().map_err(|error| error.to_string())?;
    write_source_copy(&path, &contents)?;
    Ok(true)
}

#[tauri::command(async)]
fn read_source(state: State<'_, StudioState>, relative_path: String) -> Result<String, String> {
    let root = current_workspace(&state)?;
    let path = resolve_source(&root, &relative_path)?;
    let metadata = fs::metadata(&path).map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err("source file exceeds the 10 MiB editor limit".to_owned());
    }
    let text = fs::read_to_string(&path).map_err(|error| format!("cannot read source {} as UTF-8: {error}", path.display()))?;
    let mut context = state.source_context.lock().map_err(|_| "source context unavailable")?;
    if let Some(active) = context.as_mut().filter(|c| c.root == root && c.sources.contains(&relative_path)) {
        active.previously_read.insert(relative_path);
    }
    Ok(text)
}

#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ProjectSearchOptions {
    match_case: bool,
    whole_word: bool,
    regex: bool,
}

struct ProjectMatcher<'a> {
    query: &'a str,
    options: ProjectSearchOptions,
    pattern: Option<regex::Regex>,
}

impl<'a> ProjectMatcher<'a> {
    fn new(query: &'a str, options: ProjectSearchOptions) -> Result<Self, String> {
        if query.trim().is_empty() || query.len() > MAX_PROJECT_SEARCH_QUERY_BYTES {
            return Err("Enter a search pattern of 1–1024 bytes containing non-space text.".to_owned());
        }
        let pattern = if options.regex {
            Some(regex::RegexBuilder::new(query)
                .case_insensitive(!options.match_case)
                .size_limit(2 * 1024 * 1024)
                .dfa_size_limit(2 * 1024 * 1024)
                .nest_limit(64)
                .build()
                .map_err(|error| format!("Invalid regular expression: {error}"))?)
        } else {
            None
        };
        Ok(Self { query, options, pattern })
    }

    fn spans<'s>(&'s self, line: &'s str) -> impl Iterator<Item = (usize, usize)> + 's {
        let literal = self.pattern.is_none().then_some(self.query).into_iter().flat_map(move |query| {
            ascii_case_insensitive_match_spans(line, query)
                .filter(move |&(start, end)| !self.options.match_case || &line[start..end] == query)
        });
        let regex = self.pattern.iter().flat_map(move |pattern| {
            pattern.find_iter(line).map(|m| (m.start(), m.end()))
        });
        literal.chain(regex)
    }

    fn accepts(&self, line: &str, start: usize, end: usize) -> bool {
        let word = |c: char| c == '_' || c.is_alphanumeric();
        start < end && (!self.options.whole_word ||
                (!line[..start].chars().next_back().is_some_and(word) &&
                 !line[end..].chars().next().is_some_and(word)))
    }
}

#[tauri::command(async)]
fn search_project_sources(
    state: State<'_, StudioState>,
    query: String,
    options: Option<ProjectSearchOptions>,
    overrides: Option<HashMap<String, String>>,
) -> Result<ProjectSearchResults, String> {
    let matcher = ProjectMatcher::new(&query, options.unwrap_or_default())?;
    let started = std::time::Instant::now();
    let root = current_workspace(&state)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone()
        .ok_or("UC project source set is not available; reopen the workspace")?;
    if context.root != root {
        return Err("UC project source set does not match the active workspace".to_owned());
    }

    let overrides = overrides.unwrap_or_default();
    for (path, contents) in &overrides {
        require_included_source(&context, &root, path)?;
        if contents.len() as u64 > MAX_SOURCE_BYTES {
            return Err(format!("unsaved source {path} exceeds the 10 MiB editor limit"));
        }
    }

    let mut matches = Vec::new();
    let mut scanned_files = 0;
    let mut scanned_bytes = 0_u64;
    let mut truncation_reason = None;
    'sources: for source_path in &context.sources {
        let contents = if let Some(contents) = overrides.get(source_path) {
            contents.clone()
        } else {
            let path = resolve_source(&root, source_path)?;
            let metadata = fs::metadata(&path)
                .map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
            if metadata.len() > MAX_SOURCE_BYTES {
                return Err(format!("source file {} exceeds the 10 MiB editor limit", path.display()));
            }
            fs::read_to_string(&path)
                .map_err(|error| format!("cannot read source {} as UTF-8: {error}", path.display()))?
        };
        let source_size = contents.len() as u64;
        if scanned_bytes.saturating_add(source_size) > MAX_PROJECT_SEARCH_BYTES {
            truncation_reason = Some("Search stopped after scanning 128 MiB of included source text.".to_owned());
            break;
        }
        scanned_bytes += source_size;
        scanned_files += 1;

        for (line_index, raw_line) in contents.split('\n').enumerate() {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if matcher.options.regex && line.len() > 64 * 1024 {
                truncation_reason = Some("Regex search stopped at a line over 64 KiB. Try literal search.".to_owned());
                break 'sources;
            }
            if matcher.options.regex && started.elapsed().as_secs() >= 3 {
                truncation_reason = Some("Regex search reached its time limit. Narrow the pattern.".to_owned());
                break 'sources;
            }
            let (mut previous, mut character) = (0, 0);
            for (start, end) in matcher.spans(line) {
                if matcher.options.regex && started.elapsed().as_secs() >= 3 {
                    truncation_reason = Some("Regex search reached its time limit. Narrow the pattern.".to_owned());
                    break 'sources;
                }
                if !matcher.accepts(line, start, end) {
                    continue;
                }
                if end - start > 4096 {
                    truncation_reason = Some("Regex match exceeds 4 KiB. Narrow the pattern.".to_owned());
                    break 'sources;
                }
                character += line[previous..start].encode_utf16().count();
                previous = start;
                if matches.len() == MAX_PROJECT_SEARCH_MATCHES {
                    truncation_reason = Some("Search stopped after 500 matches.".to_owned());
                    break 'sources;
                }
                matches.push(ProjectSearchMatch {
                    path: source_path.clone(),
                    line: line_index,
                    character,
                    end_character: character + line[start..end].encode_utf16().count(),
                    match_text: line[start..end].to_owned(),
                    snippet: bounded_search_snippet(line, start, end),
                });
            }
        }
    }
    Ok(ProjectSearchResults {
        matches,
        scanned_files,
        truncated: truncation_reason.is_some(),
        truncation_reason,
    })
}

fn ascii_case_insensitive_match_spans<'a>(
    text: &'a str,
    query: &'a str,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let query = query.as_bytes();
    text.as_bytes()
        .windows(query.len())
        .enumerate()
        .filter(move |(_, candidate)| candidate.eq_ignore_ascii_case(query))
        .map(move |(start, _)| (start, start + query.len()))
}

fn bounded_search_snippet(line: &str, start: usize, end: usize) -> String {
    const CONTEXT_BYTES: usize = 120;
    let mut snippet_start = start.saturating_sub(CONTEXT_BYTES);
    while !line.is_char_boundary(snippet_start) {
        snippet_start += 1;
    }
    let mut snippet_end = end.saturating_add(CONTEXT_BYTES).min(line.len());
    while !line.is_char_boundary(snippet_end) {
        snippet_end -= 1;
    }
    format!(
        "{}{}{}",
        if snippet_start > 0 { "…" } else { "" },
        &line[snippet_start..snippet_end],
        if snippet_end < line.len() { "…" } else { "" },
    )
}

#[tauri::command(async)]
fn format_source(contents: String) -> Result<Vec<Value>, String> {
    if contents.len() as u64 > MAX_SOURCE_BYTES {
        return Err("source file exceeds the 10 MiB editor limit".into());
    }
    let edits = uc_core::format::edits(&contents, "    ")?;
    let mut previous = 0;
    let mut units = 0;
    Ok(edits.into_iter().map(|edit| {
        let from = units + contents[previous..edit.from].encode_utf16().count();
        units = from + contents[edit.from..edit.to].encode_utf16().count();
        previous = edit.to;
        json!({"from":from,"to":units,"insert":edit.insert})
    }).collect())
}

fn source_metadata(root: &Path) -> Result<uc_project::ResolvedProject, String> {
    uc_project::resolve_project(root.join("uc.project"))
        .map_err(|error| format!("cannot resolve UC project sources: {error}"))
}

fn check_model_sources(sources: &[SourceUnit], hashes: &HashMap<String, String>) -> Result<(), String> {
    if sources.len() != hashes.len() || sources.iter().any(|unit| {
        hashes.get(&unit.path) != Some(&recovery_content_hash(unit.source.as_bytes()))
    }) {
        return Err("The model diagram is out of date. Refresh it before editing.".into());
    }
    Ok(())
}

#[tauri::command(async)]
fn model_constructors(
    state: State<'_, StudioState>, overrides: HashMap<String, String>,
    hashes: HashMap<String, String>,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    let project = source_metadata(&root)?;
    let sources = load_editor_sources(&root, project.source_paths(), overrides)?;
    check_model_sources(&sources, &hashes)?;
    let sites = uc_core::model_constructor_sites(
        &sources, project.config.split == uc_project::SplitMode::Function, &project.config.targets
    ).map_err(|_| "Resolve diagnostics for all targets before editing models.")?;
    Ok(Value::Array(sites.into_iter().map(|(model,path,line,column)| {
        json!({"model":model, "path":path, "line":line, "column":column})
    }).collect()))
}

#[tauri::command(async)]
fn validate_source(
    state: State<'_, StudioState>,
    relative_path: String,
    contents: String,
    overrides: HashMap<String, String>,
    preview: Option<bool>,
    hint_path: Option<String>,
    cursor: Option<PreviewCursor>,
    preview_base: Option<String>,
    model_hashes: Option<HashMap<String, String>>,
    model_changes: Option<HashMap<String, String>>,
    reviewed_source: Option<String>,
) -> Result<LiveCompilation, String> {
    if contents.len() as u64 > MAX_SOURCE_BYTES {
        return Err("source file exceeds the 10 MiB editor limit".to_owned());
    }
    let root = current_workspace(&state)?;
    let _edited_path = resolve_source(&root, &relative_path)?;
    let project = source_metadata(&root)?;
    let source_paths = project.source_paths();
    if let Some(expected) = reviewed_source.as_ref() {
        if !source_paths.contains(&relative_path) || read_source(state.clone(), relative_path.clone())? != *expected {
            return Err("The file changed on disk or left the project. Review it again.".into());
        }
    }
    let review_path = reviewed_source.map(|expected| (relative_path.clone(), expected));
    let sources = if let Some(hashes) = model_hashes {
        let mut sources = load_editor_sources(&root, source_paths, overrides)?;
        check_model_sources(&sources, &hashes)?;
        let mut changes = model_changes.unwrap_or_default();
        changes.insert(relative_path, contents);
        for unit in &mut sources {
            if let Some(text) = changes.remove(&unit.path) {
                if text.len() as u64 > MAX_SOURCE_BYTES {
                    return Err("Model edit exceeds the source size limit.".into());
                }
                unit.source = text;
            }
        }
        if !changes.is_empty() { return Err("Model edit refers to an unknown source.".into()); }
        sources
    } else {
        let mut unsaved_sources = overrides;
        if source_paths.contains(&relative_path) {
            unsaved_sources.insert(relative_path, contents);
        }
        load_editor_sources(&root, source_paths, unsaved_sources)?
    };
    let paths = (preview.unwrap_or(false) || cursor.is_some()).then(|| Value::Object(project.config.targets.iter()
        .map(|&target| (target.name().to_owned(), Value::String(uc_project::manifest_path_string(&project.output_for(target)))))
        .collect()));
    let split = match project.config.split {
        uc_project::SplitMode::Single => "single",
        uc_project::SplitMode::Function => "function",
    };
    // Take ownership briefly so overlapping validations never wait on compilation.
    let mut cache = {
        let mut slot = state.parse_cache.lock().map_err(|_| "parse cache is unavailable")?;
        std::mem::take(&mut *slot)
    };
    let mut result = compile_live_sources(&mut cache, &root, &sources, project.config.targets, project.config.framework, split, paths.as_ref(), hint_path.as_deref(), cursor.as_ref());
    {
        let workspace = state.workspace.lock().map_err(|_| "workspace state is unavailable")?;
        if workspace.as_ref() == Some(&root) {
            std::mem::swap(&mut *state.parse_cache.lock().map_err(|_| "parse cache is unavailable")?, &mut cache);
            if preview == Some(true) && !result.outputs.is_empty() {
                state.preview_transfer.lock().map_err(|_| "preview cache is unavailable")?
                    .encode(&mut result, preview_base.as_deref());
            }
        }
    }
    if let Some((path, expected)) = review_path {
        if current_workspace(&state)? != root || read_source(state, path)? != expected {
            return Err("The file changed on disk or left the project. Review it again.".into());
        }
    }
    if !preview.unwrap_or(false) { result.outputs.clear(); }
    Ok(result)
}

fn load_editor_sources(
    root: &Path,
    source_paths: Vec<String>,
    mut unsaved_sources: HashMap<String, String>,
) -> Result<Vec<SourceUnit>, String> {
    let mut sources = Vec::with_capacity(source_paths.len());
    for source_path in source_paths {
        let path = resolve_source(root, &source_path)?;
        let source = if let Some(contents) = unsaved_sources.remove(&source_path) {
            if contents.len() as u64 > MAX_SOURCE_BYTES {
                return Err(format!("unsaved source {source_path} exceeds the 10 MiB editor limit"));
            }
            contents
        } else {
            let metadata = fs::metadata(&path)
                .map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
            if metadata.len() > MAX_SOURCE_BYTES {
                return Err(format!("source file {} exceeds the 10 MiB editor limit", path.display()));
            }
            fs::read_to_string(&path)
                .map_err(|error| format!("cannot read source {} as UTF-8: {error}", path.display()))?
        };
        sources.push(SourceUnit { path: source_path, source });
    }

    Ok(sources)
}

#[tauri::command(async)]
fn discover_tests(
    state: State<'_, StudioState>, workspace: String, target: String,
    overrides: HashMap<String, String>, selected: Option<String>,
) -> Result<Value, String> {
    let (suite, sources) = checked_tests(&state, &workspace, &target, overrides)?;
    let hashes: HashMap<_,_> = sources.iter().map(|unit| {
        (&unit.path, recovery_content_hash(unit.source.as_bytes()))
    }).collect();
    let tests: Vec<_> = suite.cases().iter().map(|case| json!({
        "path":case.path, "name":case.name, "line":case.span.start.line,
        "column":case.span.start.column, "hash":hashes.get(&case.path)
    })).collect();
    let preview = selected.map(|name| suite.emit(&name).ok_or("Test changed. Refresh the list.")).transpose()?;
    let snapshot = native::TestSnapshot::new(workspace, target, sources);
    let id = snapshot.id;
    *state.test_snapshot.lock().map_err(|_| "Test snapshot unavailable")? = Some(snapshot);
    Ok(json!({"tests":tests, "preview":preview, "snapshot":id}))
}

fn checked_tests(
    state: &StudioState, workspace: &str, target: &str, overrides: HashMap<String, String>,
) -> Result<(uc_core::TestSuite, Vec<SourceUnit>), String> {
    let root = current_workspace(state)?;
    if root.to_string_lossy() != workspace { return Err("Workspace changed".into()); }
    let project = source_metadata(&root)?;
    let target = Target::parse(target).ok_or("Unsupported test target")?;
    if !project.config.targets.contains(&target) { return Err("Refresh the project targets".into()); }
    let sources = load_editor_sources(&root, project.source_paths(), overrides)?;
    let split = project.config.split == uc_project::SplitMode::Function;
    let (suite, diagnostics) = uc_core::TestSuite::discover(&sources, split, target);
    let suite = suite.ok_or_else(|| diagnostics.iter()
        .find(|issue| issue.diagnostic.severity == uc_core::diagnostic::Severity::Error)
        .map(|issue| format!("{}:{} · {} {}", issue.path, issue.diagnostic.span.start.line,
            issue.diagnostic.code, issue.diagnostic.message))
        .unwrap_or_else(|| "Resolve UC diagnostics to discover tests.".into()))?;
    Ok((suite, sources))
}

#[tauri::command(async)]
fn source_graph(
    state: State<'_, StudioState>, target: String, overrides: HashMap<String, String>,
    workflow: Option<String>, sqlite: Option<bool>,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    let project = source_metadata(&root)?;
    let target = Target::parse(&target).ok_or("Unsupported graph target")?;
    if !project.config.targets.contains(&target) { return Err("Refresh the project targets".into()); }
    let sources = load_editor_sources(&root, project.source_paths(), overrides)?;
    let graph = uc_core::project_graph_with_flow(&sources, project.config.split == uc_project::SplitMode::Function, target, workflow.as_deref())
        .map_err(|_| "Resolve UC diagnostics to view source relationships.")?;
    let hashes: HashMap<_,_> = sources.iter().map(|unit| {
        (&unit.path, recovery_content_hash(unit.source.as_bytes()))
    }).collect();
    let schema = if sqlite.unwrap_or(false) {
        let plan = uc_project::sqlite::plan(graph.models.iter().map(|model| (
            model.name.as_str(), model.fields.iter().map(|field| (field.name.as_str(), &field.ty))
        )));
        Some(match plan {
            Err(message) => json!({"error": if graph.models.is_empty() {
                "No UC models in this target.".to_owned()
            } else { message }}),
            Ok(tables) => {
                let rows: Vec<_> = tables.iter().map(|table| {
                    let columns: Vec<_> = table.columns.iter().map(|col| json!({
                        "name":col.name, "storage":col.storage, "check":col.check,
                        "primary":col.primary, "reference":col.reference, "cascade":col.cascade,
                    })).collect();
                    json!({"name":table.name,"model":table.model,"array":table.array,"columns":columns})
                }).collect();
                json!({"tables":rows})
            }
        })
    } else { None };
    let routes: Vec<_> = graph.routes.iter().map(|route| {
        let parameters: Vec<_> = route.parameters.iter().map(|(name, ty)| {
            json!({"name":name, "type":ty.name(), "reference":ty.model_dependency()})
        }).collect();
        json!({"handler":route.handler, "method":route.method, "path":route.path,
               "parameters":parameters, "result":route.result.name(),
               "reference":route.result.model_dependency(), "usesDatabase":route.uses_database,
               "writesDatabase":route.writes_database})
    }).collect();
    let models: Vec<_> = graph.models.iter().map(|model| {
        let fields: Vec<_> = model.fields.iter().map(|field| json!({
            "name": field.name, "type": field.ty.name(), "reference": field.ty.model_dependency(),
            "many": matches!(field.ty, uc_core::ast::Type::Array(_)),
            "line": field.line, "column": field.column,
        })).collect();
        json!({"path":model.path, "name":model.name, "line":model.line, "column":model.column,
               "closeLine":model.close_line, "closeColumn":model.close_column,
               "hash":hashes.get(&model.path), "fields":fields})
    }).collect();
    let functions: Vec<_> = graph.functions.iter().map(|(path,name,line,column)| {
        json!({"path":path,"name":name,"line":line,"column":column,"hash":hashes.get(path)})
    }).collect();
    let flow = graph.workflow.map(|(index, steps)| {
        let nodes: Vec<_> = steps.into_iter().map(|step| json!({
            "label":step.label, "line":step.line, "column":step.column, "edges":step.edges
        })).collect();
        json!({"index":index, "nodes":nodes})
    });
    Ok(json!({"hashes":hashes,"schema":schema,"routes":routes,"models":models,"imports":graph.imports,"functions":functions,"calls":graph.calls,"flow":flow}))
}

#[tauri::command(async)]
fn generated_statement(
    state: State<'_, StudioState>,
    target: String,
    path: String,
    line: usize,
    hash: String,
    overrides: HashMap<String, String>,
) -> Result<Option<Value>, String> {
    let root = current_workspace(&state)?;
    let project = source_metadata(&root)?;
    let target = Target::parse(&target).ok_or("Unsupported preview target")?;
    if !project.config.targets.contains(&target) { return Err("Refresh the project targets".into()); }
    let base = uc_project::manifest_path_string(&project.output_for(target));
    let split = project.config.split == uc_project::SplitMode::Function;
    let sources = load_editor_sources(&root, project.source_paths(), overrides)?;
    let output = uc_core::source_map::compile(&sources, target, split)
        .map_err(|_| "Cannot locate a statement while UC has errors. Check Problems.")?;
    preview_statement(&output, &sources, &base, split, &path, line, &hash)
}

fn preview_statement(
    output: &uc_core::source_map::MappedOutput<'_>, sources: &[SourceUnit],
    base: &str, split: bool, path: &str, line: usize, hash: &str,
) -> Result<Option<Value>, String> {
    let stale = "Generated output changed. Refresh the preview and try again.";
    let (name, contents) = output.files().iter().find(|(name, _)| {
        if split { path.strip_prefix(base).and_then(|suffix| suffix.strip_prefix('/')) == Some(name.as_str()) }
        else { path == base }
    }).ok_or(stale)?;
    if recovery_content_hash(contents.as_bytes()) != hash { return Err(stale.into()); }
    Ok(statement_location(output, sources, name, line))
}

fn statement_location(
    output: &uc_core::source_map::MappedOutput<'_>, sources: &[SourceUnit], path: &str, line: usize,
) -> Option<Value> {
    let origin = output.origin(path, line)?;
    let unit = sources.iter().find(|unit| unit.path == origin.path)?;
    Some(json!({
        "path":origin.path, "line":origin.line, "character":origin.character,
        "hash":recovery_content_hash(unit.source.as_bytes()),
    }))
}

#[tauri::command(async)]
fn generated_definition(
    state: State<'_, StudioState>,
    target: String,
    identifier: String,
    overrides: HashMap<String, String>,
) -> Result<Option<Value>, String> {
    let root = current_workspace(&state)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone().ok_or("Open a UC project first")?;
    if context.root != root { return Err("Workspace changed".to_owned()); }
    let context = context_for_target(&context, Some(&target))?;
    let target = Target::parse(&context.target).ok_or("Unsupported preview target")?;
    let sources = load_editor_sources(&root, context.sources, overrides)?;
    Ok(generated_location(&sources, context.split == "function", target, &identifier))
}

fn local_declaration_offset(body: &[uc_core::semantic::TypedStatement], symbol: u64, expected: &str) -> Option<usize> {
    use uc_core::semantic::TypedStatementKind as Kind;
    body.iter().find_map(|statement| match &statement.kind {
        Kind::Let { id, name, name_span, .. } | Kind::For { id, name, name_span, .. }
            if id.0 == symbol && name == expected => Some(name_span.start.offset),
        Kind::For { body, .. } | Kind::While { body, .. } =>
            local_declaration_offset(body, symbol, expected),
        Kind::If { then_branch, else_branch, .. } =>
            local_declaration_offset(then_branch, symbol, expected)
                .or_else(|| local_declaration_offset(else_branch.as_deref()?, symbol, expected)),
        _ => None,
    })
}

fn generated_location(sources: &[SourceUnit], split: bool, target: Target, identifier: &str) -> Option<Value> {
    let (kind, suffix) = identifier.strip_prefix("_uc_")?.split_once('_')?;
    let (hex, name) = suffix.split_once('_')?;
    let symbol = u64::from_str_radix(hex, 16).ok()?;
    if hex != format!("{symbol:016x}") { return None; }
    let program = uc_core::analyze_sources(sources, split, target).0?;
    let (path, mut offset) = program.functions.iter().find_map(|function| {
        let offset = match kind {
            "fn" if function.id.0 == symbol && function.name == name => function.span.start.offset,
            "local" => function.parameters.iter()
                .find(|param| param.id.0 == symbol && param.name == name)
                .map(|param| param.span.start.offset)
                .or_else(|| local_declaration_offset(&function.body, symbol, name))?,
            _ => return None,
        };
        Some((function.source_path.as_ref()?, offset))
    })?;
    // The analyzer concatenates sources with a single separator byte.
    for unit in sources {
        if unit.path != *path {
            offset = offset.checked_sub(unit.source.len() + 1)?;
            continue;
        }
        let prefix = unit.source.get(..offset)?;
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let character = prefix.rsplit('\n').next()?.encode_utf16().count();
        return Some(json!({"path": path, "line": line, "character": character, "name": name}));
    }
    None
}

#[derive(Deserialize)]
struct PreviewCursor {
    target: String,
    line: usize,
    character: usize,
}

#[derive(Serialize)]
struct LiveCompilation {
    preview_revision: Option<String>,
    preview_base: Option<String>,
    destination: Option<Value>,
    semantic_tokens: HashMap<String, Vec<u32>>,
    diagnostics: Vec<Value>,
    outputs: Vec<Value>,
    hints: HashMap<String, Vec<Value>>,
}

fn compile_live_sources(cache: &mut uc_core::ParseCache, root: &Path, sources: &[SourceUnit], targets: Vec<Target>, framework: Option<uc_project::Framework>, split: &str, paths: Option<&Value>, hint_path: Option<&str>, cursor: Option<&PreviewCursor>) -> LiveCompilation {
    let mut destination = None;
    let mut diagnostics = Vec::new();
    let mut outputs = Vec::new();
    let mut hints = HashMap::new();
    let mut semantic_tokens = HashMap::new();
    for target in targets {
        let output = paths.and_then(|map| map[target.name()].as_str());
        let mut trace = cursor.filter(|c| c.target == target.name()).and_then(|c|
            uc_core::source_map::Trace::at_cursor(sources, hint_path?, c.line, c.character)
        ).unwrap_or_default();
        let mut locate = |trace: &uc_core::source_map::Trace, name: &str, path: &str, contents: &str| {
            if let Some(line) = trace.destination_line(name, contents) {
                destination = Some(json!({"path":path, "line":line, "hash":recovery_content_hash(contents.as_bytes())}));
            }
        };
        let mut inspect = |program: &uc_core::semantic::TypedProgram| {
            if let Some(path) = hint_path {
                semantic_tokens.insert(target.name().to_owned(), uc_core::semantic_tokens::encode(program, sources, path));
                let items = uc_core::inlay::type_hints(program, sources, path).into_iter()
                    .map(|hint| json!({"line":hint.line, "character":hint.character, "type":hint.ty}))
                    .collect();
                hints.insert(target.name().to_owned(), items);
            }
        };
        let target_diagnostics = if split == "function" {
            let result = cache.compile_split(&mut trace, sources, target, &mut inspect);
            if let (Some(base), Some(files)) = (output, result.generated_files) {
                for file in files {
                    let path = format!("{base}/{}", file.path);
                    locate(&trace, &file.path, &path, &file.contents);
                    outputs.push(json!({
                        "path": path,
                        "target": target.name(), "contents": file.contents,
                        "symbol": file.symbol, "source": file.source, "dependencies": file.dependencies,
                    }));
                }
            }
            result.diagnostics
        } else {
            let result = cache.compile_validated(&mut trace, sources, target, &mut inspect,
                |program| framework.and_then(|adapter| adapter.validate(program)));
            if let (Some(path), Some(contents)) = (output, result.generated_source) {
                locate(&trace, "", path, &contents);
                outputs.push(json!({"path": path, "target": target.name(), "contents": contents}));
            }
            result.diagnostics
        };
        for mut diagnostic in source_diagnostics_json(root, &target_diagnostics) {
            diagnostic["target"] = json!(target.name());
            diagnostics.push(diagnostic);
        }
    }
    if diagnostics.iter().any(is_error_diagnostic) {
        outputs.clear();
        destination = None;
    }
    LiveCompilation { diagnostics, outputs, hints, semantic_tokens, destination,
        preview_revision: None, preview_base: None }
}

fn source_diagnostics_json(root: &Path, diagnostics: &[SourceDiagnostic]) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|item| {
            let diagnostic = &item.diagnostic;
            json!({
                "path": root.join(&item.path).to_string_lossy(),
                "source": item.path,
                "code": diagnostic.code,
                "severity": match diagnostic.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                },
                "message": diagnostic.message,
                "line": diagnostic.span.start.line,
                "column": diagnostic.span.start.column,
                "endLine": diagnostic.span.end.line,
                "endColumn": diagnostic.span.end.column,
            })
        })
        .collect()
}

struct LspDocument {
    version: i64,
    text: String,
}

struct LspClient {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: i64,
    documents: HashMap<String, LspDocument>,
    workspace_root: Option<PathBuf>,
    workspace_paths: HashSet<String>,
    workspace_target: Option<String>,
    workspace_split: Option<String>,
}

impl LspClient {
    fn start(app: &AppHandle, root: &Path) -> Result<Self, String> {
        let compiler = compiler_path(app)?;
        Self::start_with_workspace(&compiler, Some(lsp_workspace_uri(root)))
    }

    #[cfg(test)]
    fn start_with_compiler(compiler: &Path) -> Result<Self, String> {
        Self::start_with_workspace(compiler, None)
    }

    fn start_with_workspace(compiler: &Path, root_uri: Option<String>) -> Result<Self, String> {
        let mut child = compiler_command(compiler)
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot start UC language server {}: {error}", compiler.display()))?;
        let input = child.stdin.take().ok_or("cannot open UC language server input")?;
        let output = child.stdout.take().ok_or("cannot open UC language server output")?;
        let mut client = Self {
            child,
            input,
            output: BufReader::new(output),
            next_id: 1,
            documents: HashMap::new(),
            workspace_root: None,
            workspace_paths: HashSet::new(),
            workspace_target: None,
            workspace_split: None,
        };
        client.request("initialize", json!({
            "processId": null,
            "rootUri": root_uri,
            "capabilities": {},
            "clientInfo": { "name": "UC Studio", "version": env!("CARGO_PKG_VERSION") },
        }))?;
        client.notify("initialized", json!({}))?;
        Ok(client)
    }

    fn completion(
        &mut self,
        uri: &str,
        text: &str,
        line: usize,
        character: usize,
    ) -> Result<Vec<Value>, String> {
        let response = self.request_at(
            uri,
            text,
            "textDocument/completion",
            line,
            character,
            None,
        )?;
        Ok(response.as_array().cloned().unwrap_or_default())
    }

    fn request_at(
        &mut self,
        uri: &str,
        text: &str,
        method: &str,
        line: usize,
        character: usize,
        new_name: Option<&str>,
    ) -> Result<Value, String> {
        self.update_document(uri, text)?;
        let mut params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        if method == "textDocument/references" {
            params["context"] = json!({ "includeDeclaration": true });
        }
        if method == "textDocument/codeAction" {
            let position = params["position"].take();
            params["range"] = json!({"start":position,"end":position});
            params["context"] = json!({"diagnostics":[], "only":["quickfix"]});
        }
        if let Some(new_name) = new_name {
            params["newName"] = json!(new_name);
        }
        self.request(method, params)
    }

    fn sync_workspace(
        &mut self,
        root: &Path,
        sources: &[(String, String)],
        target: &str,
        split: &str,
    ) -> Result<(), String> {
        self.configure_workspace(target, split)?;
        let expected: HashSet<_> = sources.iter()
            .map(|(path, _)| lsp_document_uri(root, path))
            .collect();
        let stale: Vec<_> = self.documents.keys()
            .filter(|uri| !expected.contains(*uri))
            .cloned()
            .collect();
        for uri in stale {
            self.notify("textDocument/didClose", json!({"textDocument": {"uri": uri}}))?;
            self.documents.remove(&uri);
        }
        for (path, text) in sources {
            let uri = lsp_document_uri(root, path);
            self.update_document(&uri, text)?;
        }
        self.workspace_root = Some(root.to_owned());
        self.workspace_paths = sources.iter().map(|(path, _)| path.clone()).collect();
        Ok(())
    }

    fn has_workspace(&self, root: &Path, paths: &[String], target: &str, split: &str) -> bool {
        self.workspace_root.as_deref() == Some(root)
            && self.workspace_paths == paths.iter().cloned().collect()
            && self.workspace_target.as_deref() == Some(target)
            && self.workspace_split.as_deref() == Some(split)
    }

    fn sync_workspace_overrides(
        &mut self,
        root: &Path,
        paths: &[String],
        target: &str,
        split: &str,
        overrides: &HashMap<String, String>,
    ) -> Result<(), String> {
        if self.workspace_root.as_deref() != Some(root)
            || self.workspace_paths != paths.iter().cloned().collect()
        {
            return Err("UC language server workspace source set is stale".to_owned());
        }
        self.configure_workspace(target, split)?;
        for (path, text) in overrides {
            if self.workspace_paths.contains(path) {
                self.update_document(&lsp_document_uri(root, path), text)?;
            }
        }
        Ok(())
    }

    fn configure_workspace(&mut self, target: &str, split: &str) -> Result<(), String> {
        if self.workspace_target.as_deref() == Some(target)
            && self.workspace_split.as_deref() == Some(split)
        {
            return Ok(());
        }
        self.notify("workspace/didChangeConfiguration", json!({
            "settings": {"uc": {"target": target, "split": split}},
        }))?;
        self.workspace_target = Some(target.to_owned());
        self.workspace_split = Some(split.to_owned());
        Ok(())
    }

    fn update_document(&mut self, uri: &str, text: &str) -> Result<(), String> {
        if let Some(document) = self.documents.get(uri) {
            if document.text == text {
                return Ok(());
            }
            let version = document.version.saturating_add(1);
            self.notify("textDocument/didChange", json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }],
            }))?;
            self.documents.insert(uri.to_owned(), LspDocument { version, text: text.to_owned() });
        } else {
            self.notify("textDocument/didOpen", json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "uc",
                    "version": 1,
                    "text": text,
                },
            }))?;
            self.documents.insert(uri.to_owned(), LspDocument { version: 1, text: text.to_owned() });
        }
        Ok(())
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        write_lsp_message(&mut self.input, &json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        write_lsp_message(&mut self.input, &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))?;
        loop {
            let response = read_lsp_message(&mut self.output)?;
            if response.get("id").and_then(Value::as_i64) != Some(id) {
                continue;
            }
            if let Some(error) = response.get("error") {
                return Err(format!("UC language server request failed: {error}"));
            }
            return response
                .get("result")
                .cloned()
                .ok_or_else(|| "UC language server response has no result".to_owned());
        }
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_lsp_message(reader: &mut impl BufRead) -> Result<Value, String> {
    let mut content_length = None;
    let mut header_bytes = 0;
    loop {
        let mut line = String::new();
        let bytes_read = reader
            .read_line(&mut line)
            .map_err(|error| format!("cannot read UC language server header: {error}"))?;
        if bytes_read == 0 {
            return Err("UC language server closed its output".to_owned());
        }
        header_bytes += bytes_read;
        if header_bytes > MAX_LSP_HEADER_BYTES {
            return Err("UC language server header exceeds 8 KiB".to_owned());
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                if content_length.is_some() {
                    return Err("UC language server sent duplicate Content-Length headers".to_owned());
                }
                content_length = Some(value.trim().parse::<usize>()
                    .map_err(|_| "UC language server sent an invalid Content-Length".to_owned())?);
            }
        }
    }
    let length = content_length.ok_or("UC language server response is missing Content-Length")?;
    if length > MAX_LSP_MESSAGE_BYTES {
        return Err("UC language server message exceeds 16 MiB".to_owned());
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|error| format!("cannot read UC language server body: {error}"))?;
    serde_json::from_slice(&body)
        .map_err(|error| format!("UC language server sent invalid JSON: {error}"))
}

fn write_lsp_message(writer: &mut impl Write, message: &Value) -> Result<(), String> {
    let body = serde_json::to_vec(message)
        .map_err(|error| format!("cannot serialize UC language server request: {error}"))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())
        .and_then(|()| writer.write_all(&body))
        .and_then(|()| writer.flush())
        .map_err(|error| format!("cannot write UC language server request: {error}"))
}

fn lsp_document_uri(root: &Path, relative_path: &str) -> String {
    let workspace_id = lsp_workspace_id(root);
    let relative_path = relative_path.replace('\\', "/");
    let mut encoded_path = String::new();
    for byte in relative_path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
            encoded_path.push(char::from(byte));
        } else {
            encoded_path.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("uc-studio://{workspace_id:016x}/{encoded_path}")
}

fn lsp_workspace_uri(root: &Path) -> String {
    format!("uc-studio://{:016x}/", lsp_workspace_id(root))
}

fn lsp_workspace_id(root: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    hasher.finish()
}

#[tauri::command(async)]
fn complete_source(
    app: AppHandle,
    state: State<'_, StudioState>,
    relative_path: String,
    contents: String,
    line: usize,
    character: usize,
    target: Option<String>,
    overrides: Option<HashMap<String, String>>,
) -> Result<Vec<Value>, String> {
    if contents.len() as u64 > MAX_SOURCE_BYTES {
        return Err("source file exceeds the 10 MiB editor limit".to_owned());
    }
    let root = current_workspace(&state)?;
    resolve_source(&root, &relative_path)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone()
        .ok_or("UC project source set is not available; reopen the workspace")?;
    let context = context_for_target(&context, target.as_deref())?;
    require_included_source(&context, &root, &relative_path)?;
    let mut unsaved_sources = overrides.unwrap_or_default();
    unsaved_sources.insert(relative_path.clone(), contents.clone());
    for (source_path, text) in &unsaved_sources {
        if context.sources.contains(source_path) {
            if text.len() as u64 > MAX_SOURCE_BYTES {
                return Err(format!("unsaved source {source_path} exceeds the 10 MiB editor limit"));
            }
            resolve_source(&root, source_path)?;
        }
    }
    let uri = lsp_document_uri(&root, &relative_path);
    let mut session = ensure_language_server(&app, &state)?;
    let result = {
        let client = session.as_mut().ok_or_else(|| "UC language server did not start".to_owned())?;
        sync_lsp_project(client, &root, &context, &unsaved_sources)?;
        client.completion(&uri, &contents, line, character)
    };
    if result.is_err() {
        *session = None;
    }
    result
}

#[tauri::command(async)]
fn inspect_source(
    app: AppHandle,
    state: State<'_, StudioState>,
    relative_path: String,
    contents: String,
    line: usize,
    character: usize,
    action: String,
    target: Option<String>,
    overrides: Option<HashMap<String, String>>,
    new_name: Option<String>,
) -> Result<Value, String> {
    if contents.len() as u64 > MAX_SOURCE_BYTES {
        return Err("source file exceeds the 10 MiB editor limit".to_owned());
    }
    let method = match action.as_str() {
        "definition" => "textDocument/definition",
        "hover" => "textDocument/hover",
        "signatureHelp" => "textDocument/signatureHelp",
        "codeAction" => "textDocument/codeAction",
        "references" => "textDocument/references",
        "prepareRename" => "textDocument/prepareRename",
        "rename" => "textDocument/rename",
        _ => return Err(format!("unsupported UC editor action '{action}'")),
    };
    if action == "rename" && new_name.as_deref().map_or(true, str::is_empty) {
        return Err("a new UC symbol name is required".to_owned());
    }
    let root = current_workspace(&state)?;
    resolve_source(&root, &relative_path)?;
    let uri = lsp_document_uri(&root, &relative_path);
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone()
        .ok_or("UC project source set is not available; reopen the workspace")?;
    let context = context_for_target(&context, target.as_deref())?;
    require_included_source(&context, &root, &relative_path)?;
    let mut unsaved_sources = overrides.unwrap_or_default();
    unsaved_sources.insert(relative_path.clone(), contents.clone());
    for (source_path, source_text) in &unsaved_sources {
        if context.sources.contains(source_path) {
            if source_text.len() as u64 > MAX_SOURCE_BYTES {
                return Err(format!("unsaved source {source_path} exceeds the 10 MiB editor limit"));
            }
            resolve_source(&root, source_path)?;
        }
    }
    let mut session = ensure_language_server(&app, &state)?;
    let result = {
        let client = session.as_mut().ok_or_else(|| "UC language server did not start".to_owned())?;
        sync_lsp_project(client, &root, &context, &unsaved_sources)?;
        client.request_at(
            &uri,
            &contents,
            method,
            line,
            character,
            new_name.as_deref(),
        )
    };
    if result.is_err() {
        *session = None;
    }
    let result = result?;
    if action == "codeAction" {
        let fixes = result.as_array().into_iter().flatten().filter_map(|item| {
            let changes = item["edit"]["changes"].as_object()?;
            if changes.len() != 1 || item["kind"] != "quickfix" { return None; }
            let edits = changes.get(&uri)?.as_array()?;
            if edits.len() != 1 { return None; }
            Some(json!({"title":item["title"], "edit":edits[0]}))
        }).collect::<Vec<_>>();
        return Ok(json!(fixes));
    }
    if action == "references" {
        let source_by_uri: HashMap<_, _> = context.sources
            .iter()
            .map(|path| lsp_document_uri(&root, path))
            .zip(context.sources.iter().map(String::as_str))
            .collect();
        let references = result.as_array().cloned().unwrap_or_default().into_iter().map(|mut reference| {
            if let Some(source_path) = reference.get("uri").and_then(Value::as_str).and_then(|uri| source_by_uri.get(uri)) {
                reference["sourcePath"] = json!(source_path);
                if let Some(line) = reference.get("range").and_then(|range| range.get("start")).and_then(Value::as_u64) {
                    if let Some(document) = session.as_ref().and_then(|client| client.documents.get(reference.get("uri").and_then(Value::as_str).unwrap_or_default())) {
                        if let Some(snippet) = document.text.split('\n').nth(line as usize) {
                            reference["snippet"] = json!(snippet.trim_end_matches('\r').trim());
                        }
                    }
                }
            }
            reference
        }).collect::<Vec<_>>();
        return Ok(json!(references));
    }
    if action == "definition" {
        let mut result = result;
        if let Some(source_path) = result.get("uri").and_then(Value::as_str).and_then(|uri| {
            context.sources.iter().find(|path| lsp_document_uri(&root, path) == uri)
        }) {
            result["sourcePath"] = json!(source_path);
        }
        return Ok(result);
    }
    if action == "rename" {
        let changes = result.get("changes").and_then(Value::as_object);
        if let Some(changes) = changes {
            if changes.is_empty() {
                return Ok(json!({ "files": [] }));
            }
            let files = changes.iter().filter_map(|(changed_uri, edits)| {
                let source_path = context.sources.iter()
                    .find(|path| lsp_document_uri(&root, path) == *changed_uri)?;
                Some(json!({ "path": source_path, "edits": edits }))
            }).collect::<Vec<_>>();
            if files.len() != changes.len() {
                return Err("UC rename returned an edit outside the active project".to_owned());
            }
            return Ok(json!({ "files": files }));
        }
        return Ok(json!({ "files": [] }));
    }
    Ok(result)
}

fn sync_lsp_project(
    client: &mut LspClient,
    root: &Path,
    context: &ProjectSourceContext,
    overrides: &HashMap<String, String>,
) -> Result<(), String> {
    if client.has_workspace(root, &context.sources, &context.target, &context.split) {
        return client.sync_workspace_overrides(root, &context.sources, &context.target, &context.split, overrides);
    }
    let mut workspace_sources = Vec::with_capacity(context.sources.len());
    for source_path in &context.sources {
        let source = if let Some(text) = overrides.get(source_path) {
            text.clone()
        } else {
            let path = resolve_source(root, source_path)?;
            let metadata = fs::metadata(&path)
                .map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
            if metadata.len() > MAX_SOURCE_BYTES {
                return Err(format!("source file {} exceeds the 10 MiB editor limit", path.display()));
            }
            fs::read_to_string(&path)
                .map_err(|error| format!("cannot read source {} as UTF-8: {error}", path.display()))?
        };
        workspace_sources.push((source_path.clone(), source));
    }
    client.sync_workspace(root, &workspace_sources, &context.target, &context.split)
}

fn require_included_source(
    context: &ProjectSourceContext,
    root: &Path,
    source_path: &str,
) -> Result<(), String> {
    if context.root != root {
        return Err("UC project source set does not match the active workspace".to_owned());
    }
    if !context.sources.iter().any(|included| included == source_path) {
        return Err("source file is excluded from the active UC project".to_owned());
    }
    Ok(())
}

fn ensure_language_server<'a>(
    app: &AppHandle,
    state: &'a StudioState,
) -> Result<MutexGuard<'a, Option<LspClient>>, String> {
    let mut session = state
        .lsp
        .lock()
        .map_err(|_| "UC language server state is unavailable")?;
    let should_restart = match session.as_mut() {
        Some(client) => client
            .child
            .try_wait()
            .map_err(|error| format!("cannot inspect UC language server: {error}"))?
            .is_some(),
        None => true,
    };
    if should_restart {
        let root = current_workspace(state)?;
        *session = Some(LspClient::start(app, &root)?);
    }
    Ok(session)
}

#[derive(Serialize)]
#[serde(untagged)]
enum SourceSave {
    Saved(SaveSourceReport),
    Conflict { path: String, disk: String },
}

#[tauri::command(async)]
fn save_sources(
    app: AppHandle,
    state: State<'_, StudioState>,
    edits: Vec<source_save::Edit>,
) -> Result<SourceSave, String> {
    let root = current_workspace(&state)?;
    let result = source_save::save(&root, &edits, |path, previous| {
        record_local_source_history(&app, &root, path, previous)
            .unwrap_or_else(|error| Some(format!("local history could not be updated: {error}")))
    })?;
    match result {
        source_save::Outcome::Conflict { path, disk } => Ok(SourceSave::Conflict { path, disk }),
        source_save::Outcome::Saved(warnings) => Ok(SourceSave::Saved(SaveSourceReport {
            project: project_snapshot(&app, &root)?,
            history_warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
        })),
    }
}

#[tauri::command(async)]
fn local_source_history(
    app: AppHandle,
    state: State<'_, StudioState>,
    relative_path: String,
) -> Result<LocalSourceHistorySnapshot, String> {
    let root = current_workspace(&state)?;
    validate_local_source_history_path(&root, &relative_path)?;
    let _guard = SOURCE_HISTORY_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let store = read_local_source_history_store(&app, &root)?;
    let versions = store.entries.iter().rev()
        .filter(|entry| entry.path == relative_path)
        .take(MAX_SOURCE_HISTORY_VERSIONS_PER_FILE)
        .map(|entry| LocalSourceHistoryVersionSummary {
            id: entry.id.clone(),
            saved_at_unix_ms: entry.saved_at_unix_ms,
            size_bytes: entry.contents.len(),
        })
        .collect();
    Ok(LocalSourceHistorySnapshot { path: relative_path, versions })
}

#[tauri::command(async)]
fn read_local_source_history_version(
    app: AppHandle,
    state: State<'_, StudioState>,
    relative_path: String,
    version_id: String,
) -> Result<LocalSourceHistoryVersion, String> {
    let root = current_workspace(&state)?;
    validate_local_source_history_path(&root, &relative_path)?;
    if version_id.is_empty() || version_id.len() > 128 || version_id.chars().any(char::is_control) {
        return Err("local source history version ID is invalid".to_owned());
    }
    let _guard = SOURCE_HISTORY_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let store = read_local_source_history_store(&app, &root)?;
    let entry = store.entries.iter().rev()
        .find(|entry| entry.path == relative_path && entry.id == version_id)
        .ok_or("the selected local source history version is no longer available")?;
    Ok(LocalSourceHistoryVersion {
        id: entry.id.clone(),
        path: entry.path.clone(),
        saved_at_unix_ms: entry.saved_at_unix_ms,
        contents: entry.contents.clone(),
    })
}

#[tauri::command(async)]
fn create_source_file(
    app: AppHandle,
    state: State<'_, StudioState>,
    relative_path: String,
) -> Result<ProjectSnapshot, String> {
    let root = current_workspace(&state)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone()
        .ok_or("UC project source set is not available; reopen the workspace")?;
    if context.root != root {
        return Err("UC project source set does not match the active workspace".to_owned());
    }
    let source_root = context.source_root.as_deref()
        .ok_or("new UC files require a recursive project sourceRoot")?;
    let created_path = create_source_file_on_disk(&root, source_root, &relative_path, &context.excluded)?;
    let snapshot = match project_snapshot(&app, &root) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let _ = fs::remove_file(&created_path);
            return Err(error);
        }
    };
    if let Err(error) = set_project_source_context(&state, &root, &snapshot) {
        let _ = fs::remove_file(&created_path);
        return Err(error);
    }
    Ok(snapshot)
}

#[tauri::command(async)]
fn rename_source_file(
    app: AppHandle,
    state: State<'_, StudioState>,
    from_path: String,
    to_path: String,
) -> Result<RenameSourceResult, String> {
    let root = current_workspace(&state)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone()
        .ok_or("UC project source set is not available; reopen the workspace")?;
    if context.root != root {
        return Err("UC project source set does not match the active workspace".to_owned());
    }
    reset_language_server(&state)?;
    let mut transaction = if let Some(source_root) = context.source_root.as_deref() {
        rename_source_file_on_disk(
            &root,
            source_root,
            &from_path,
            &to_path,
            &context.sources,
            &context.excluded,
        )?
    } else {
        rename_single_source_file_on_disk(
            &root,
            &from_path,
            &to_path,
            &context.sources,
            &context.excluded,
        )?
    };
    let snapshot = match project_snapshot(&app, &root) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            return match transaction.rollback() {
                Ok(()) => Err(error),
                Err(rollback) => Err(format!("{error}; restoring the source rename also failed: {rollback}")),
            };
        }
    };
    if let Err(error) = set_project_source_context(&state, &root, &snapshot) {
        return match transaction.rollback() {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!("{error}; restoring the source rename also failed: {rollback}")),
        };
    }
    let updated_sources = transaction.updated_sources();
    let warnings = transaction.finalize();
    Ok(RenameSourceResult { project: snapshot, updated_sources, warnings })
}

#[tauri::command(async)]
fn delete_source_file(
    app: AppHandle,
    state: State<'_, StudioState>,
    relative_path: String,
) -> Result<DeleteSourceResult, String> {
    let root = current_workspace(&state)?;
    let context = state.source_context.lock()
        .map_err(|_| "UC project source state is unavailable")?
        .clone()
        .ok_or("UC project source set is not available; reopen the workspace")?;
    if context.root != root {
        return Err("UC project source set does not match the active workspace".to_owned());
    }
    let source_root = context.source_root.as_deref()
        .ok_or("UC source deletion requires a recursive project sourceRoot")?;
    reset_language_server(&state)?;
    let mut transaction = delete_source_file_on_disk(
        &root,
        source_root,
        &relative_path,
        &context.sources,
        &context.excluded,
    )?;
    let snapshot = match project_snapshot(&app, &root) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            return match transaction.rollback() {
                Ok(()) => Err(error),
                Err(rollback) => Err(format!("{error}; restoring the source deletion also failed: {rollback}")),
            };
        }
    };
    if let Err(error) = set_project_source_context(&state, &root, &snapshot) {
        return match transaction.rollback() {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!("{error}; restoring the source deletion also failed: {rollback}")),
        };
    }
    let warnings = transaction.finalize();
    Ok(DeleteSourceResult { project: snapshot, warnings })
}

fn pending_reverse_checkpoint(root: &Path) -> bool {
    fs::symlink_metadata(root.join(".uc-reverse.ucundo"))
        .is_ok_and(|m| m.is_file() && m.len() > b"UC-PROJECT-REVERSE-UNDO 1 consumed\n".len() as u64)
}

#[tauri::command(async)]
fn poll_output_changes(
    app: AppHandle, state: State<'_, StudioState>, watch: u64, acknowledged: u64,
) -> Result<Option<Value>, String> {
    let root = current_workspace(&state)?;
    let revision = state.watches.lock().map_err(|_| "Output watch unavailable")?
        .poll(&root, watch, acknowledged)?;
    let Some(revision) = revision else { return Ok(None) };
    // Reuse the compiler's ownership and conflict checks. Never request generated text.
    let output = run_compiler(&app, &root, &["project", "plan", "uc.project", "--json"])?;
    let values = parse_json_stream(&String::from_utf8_lossy(&output.stdout));
    let plan = values.iter().rev().find(|item| item["outputs"].is_array());
    let Some(plan) = plan else { return Ok(Some(json!({"revision":revision,"refresh":true}))) };
    let statuses = plan["outputs"].as_array().into_iter().flatten().map(|item| json!({
        "path":item["path"], "status":item["status"], "conflict":item["conflict"]
    })).collect::<Vec<_>>();
    Ok(Some(json!({
        "revision":revision, "outputs":statuses, "obsolete":plan["obsolete"],
        "reverse_checkpoint":pending_reverse_checkpoint(&root),
    })))
}

#[tauri::command(async)]
fn preview_project(app: AppHandle, state: State<'_, StudioState>) -> Result<ProjectSnapshot, String> {
    let root = current_workspace(&state)?;
    let snapshot = project_snapshot(&app, &root)?;
    set_project_source_context(&state, &root, &snapshot)?;
    Ok(snapshot)
}

#[tauri::command(async)]
fn build_project(app: AppHandle, state: State<'_, StudioState>, reverse_baseline: Option<bool>) -> Result<BuildReport, String> {
    let root = current_workspace(&state)?;
    let plan = project_snapshot(&app, &root)?;
    set_project_source_context(&state, &root, &plan)?;
    if !plan.plan_valid {
        return Err("UC source has compiler errors. Resolve diagnostics before generating files.".to_owned());
    }
    let output_conflict = plan.outputs.iter().any(|output| output.status == "conflict");
    let obsolete_conflict = plan.obsolete.iter().any(|output| {
        output.get("status").and_then(Value::as_str) == Some("conflict")
            || output.get("conflict").and_then(Value::as_str).is_some()
    });
    if output_conflict || obsolete_conflict {
        return Err("generated output conflicts with user changes. Resolve conflicts before generating files.".to_owned());
    }
    let mut args = vec!["project", "build", "uc.project", "--report"];
    if reverse_baseline == Some(true) { args.push("--reverse-baseline"); }
    let output = run_compiler(&app, &root, &args)?;
    let success = output.status.success();
    let exit_code = output.status.code();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let project = project_snapshot(&app, &root)?;
    Ok(BuildReport { success, exit_code, stdout, stderr, project })
}

fn reverse_command(
    compiler: &Path, root: &Path, action: &str, native: &str, paths: &[String], review: Option<&Value>,
) -> Result<Value, String> {
    let mut cmd = compiler_command(compiler);
    cmd.current_dir(root).args(["reverse", action, "uc.project"]);
    if matches!(action, "preview" | "apply" | "undo") { cmd.arg(native); }
    cmd.arg("--json");
    match action {
        "preview" if paths.is_empty() && review.is_none() => {}
        "preview-undo" | "preview-finish" if native.is_empty() && paths.is_empty() && review.is_none() => {}
        "finish" if paths.len() != 1 || paths[0] != native => return Err("select the reviewed output".into()),
        "apply" | "undo" | "finish" if !paths.is_empty() && review.is_some() => {
            cmd.arg("--reviewed-stdin").stdin(Stdio::piped());
        }
        _ => return Err("invalid reverse review request".into()),
    }
    execute_review(cmd, paths, review, "Reverse import")
}

fn execute_review(mut cmd: Command, paths: &[String], review: Option<&Value>, label: &str) -> Result<Value, String> {
    for path in paths { cmd.args(["--accept", path]); }
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
        .map_err(|e| format!("cannot start compiler for {label}: {e}"))?;
    let written = if let Some(value) = review {
        serde_json::to_writer(child.stdin.take().expect("piped review"), value)
    } else { Ok(()) };
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() { return Err(command_failure(&format!("{label} failed"), &output)); }
    written.map_err(|e| format!("could not send review: {e}"))?;
    serde_json::from_slice(&output.stdout).map_err(|e| format!("invalid {label} response: {e}"))
}

const CLIENT_LIMIT: usize = 1024 * 1024;

fn validate_export_filename(path: &str, action: &str) -> Result<(), String> {
    if action == "sqlite-python" {
        return if path.len() <= 120 && path.strip_suffix(".py").is_some_and(|stem|
            stem.starts_with("uc_db") && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
            Ok(())
        } else { Err("Use a project-root filename like uc_db.py or uc_db_v2.py.".into()) };
    }
    let stem = if action == "typescript-models" {
        path.strip_suffix(".d.ts").unwrap_or_default()
    } else if action == "sqlite-schema" {
        path.strip_suffix(".sql").unwrap_or_default()
    } else if action == "openapi" {
        if path == "openapi.json" { "openapi" } else { path.strip_suffix(".openapi.json").unwrap_or_default() }
    } else {
        if action != "api-client" { return Err("Unknown export format.".into()); }
        path.strip_suffix(".ts").unwrap_or_default()
    };
    let first = stem.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let device = matches!(first.as_str(), "CON" | "NUL" | "AUX" | "PRN") ||
        (first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) &&
            first.as_bytes()[3].is_ascii_digit());
    if device || path.len() > 120 || stem.ends_with('.') || (action == "api-client" && stem.to_ascii_lowercase().ends_with(".d")) ||
        !stem.as_bytes().first().is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_') ||
        !stem.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
        return Err(if action == "typescript-models" { "Use a project-root filename like models.d.ts." }
            else if action == "sqlite-schema" { "Use a project-root filename like schema.sql." }
            else if action == "openapi" { "Use openapi.json or a name like next.openapi.json." }
            else { "Use a project-root filename like client.ts or client.next.ts." }.into());
    }
    Ok(())
}

fn client_on_disk(path: &Path) -> Result<Option<String>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot inspect export file: {e}")),
        Ok(metadata) => metadata,
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > CLIENT_LIMIT as u64 {
        return Err("Choose a regular file up to 1 MiB or a new filename.".into());
    }
    let mut text = String::new();
    fs::File::open(path).map_err(|e| e.to_string())?.take(CLIENT_LIMIT as u64 + 1)
        .read_to_string(&mut text).map_err(|e| format!("Cannot read export file: {e}"))?;
    if text.len() > CLIENT_LIMIT || text.contains('\0') {
        return Err("Expected UTF-8 text up to 1 MiB.".into());
    }
    Ok(Some(text))
}

#[tauri::command(async)]
fn lint_plugin(
    app: AppHandle, state: State<'_, StudioState>, workspace: String,
    manifest: String, run: bool,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    if root.to_string_lossy() != workspace { return Err("Workspace changed. Review again.".into()); }
    if manifest.len() > 65536 { return Err("Extension exceeds 64 KiB.".into()); }
    let mut child = compiler_command(&compiler_path(&app)?).current_dir(&root)
        .args(["plugin", if run { "lint" } else { "test" }, "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| e.to_string())?;
    let written = child.stdin.take().expect("piped manifest").write_all(manifest.as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() { return Err(command_failure("Extension check failed", &output)); }
    written.map_err(|e| e.to_string())?;
    serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn export_project_file(
    app: AppHandle, state: State<'_, StudioState>, workspace: String,
    path: String, reviewed: Option<String>, action: String,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    if root.to_string_lossy() != workspace { return Err("Workspace changed. Review again.".into()); }
    validate_export_filename(&path, &action)?;
    let action = action.as_str();
    let mut cmd = compiler_command(&compiler_path(&app)?);
    cmd.current_dir(&root).args(["project", action, "uc.project"]);
    if let Some(text) = reviewed {
        if text.is_empty() || text.len() > CLIENT_LIMIT {
            return Err("Invalid export review. Preview again.".into());
        }
        let mut child = cmd.args(["-o", &path, "--reviewed-stdin"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| e.to_string())?;
        let written = child.stdin.take().expect("piped client").write_all(text.as_bytes());
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() { return Err(command_failure("Export failed", &output)); }
        written.map_err(|e| e.to_string())?;
        return Ok(json!({"status":"created"}));
    }
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() { return Err(command_failure("Export preview failed", &output)); }
    if output.stdout.len() > CLIENT_LIMIT {
        return Err(format!("Export exceeds the 1 MiB preview limit. Use uc project {action}."));
    }
    let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    let before = client_on_disk(&root.join(&path))?;
    let status = match before.as_deref() {
        None => "new",
        Some(existing) if existing == text => "current",
        Some(_) => "different",
    };
    Ok(json!({"status":status, "text":text, "before":before.filter(|_| status == "different")}))
}

#[tauri::command(async)]
fn framework_project(
    app: AppHandle, state: State<'_, StudioState>, workspace: String,
    destination: String, paths: Vec<String>, review: Option<Value>,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    if root.to_string_lossy() != workspace { return Err("Workspace changed. Review again.".into()); }
    uc_project::Framework::parse(&destination)?;
    let mut cmd = compiler_command(&compiler_path(&app)?);
    let action = if review.is_some() { "framework-switch" } else { "framework-plan" };
    cmd.current_dir(&root).args(["project", action, &destination, "uc.project", "--json"]);
    match (review.is_some(), paths.is_empty()) {
        (false, true) => { cmd.arg("--review"); }
        (true, false) => { cmd.arg("--reviewed-stdin").stdin(Stdio::piped()); }
        _ => return Err("Invalid framework review request".into()),
    }
    let result = execute_review(cmd, &paths, review.as_ref(), "Framework switch")?;
    if review.is_none() { return Ok(result); }
    match project_snapshot(&app, &root) {
        Ok(project) => Ok(json!({"result":result,"project":project})),
        Err(error) => Ok(json!({"result":result,"refreshError":error})),
    }
}

#[tauri::command(async)]
fn reverse_project(
    app: AppHandle, state: State<'_, StudioState>, workspace: String, action: String,
    native: String, paths: Vec<String>, review: Option<Value>,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    if root.to_string_lossy() != workspace { return Err("Workspace changed. Review again.".into()); }
    let result = reverse_command(&compiler_path(&app)?, &root, &action, &native, &paths, review.as_ref())?;
    if matches!(action.as_str(), "preview" | "preview-undo" | "preview-finish") { return Ok(result); }
    let refresh = project_snapshot(&app, &root).and_then(|snapshot| {
        set_project_source_context(&state, &root, &snapshot)?;
        Ok(snapshot)
    });
    match refresh {
        Ok(project) => Ok(json!({"result":result,"project":project})),
        Err(error) => Ok(json!({"result":result,"refreshError":error})),
    }
}

#[tauri::command(async)]
fn agent_preview_proposal(
    app: AppHandle,
    state: State<'_, StudioState>,
    proposal_path: String,
) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    let proposal_path = validate_agent_proposal_path(&proposal_path)?;
    let result = run_agent_json(
        &app,
        &root,
        vec![
            OsString::from("agent"),
            OsString::from("preview"),
            proposal_path.into_os_string(),
            OsString::from("--project"),
            OsString::from("uc.project"),
            OsString::from("--json"),
        ],
    )?;
    Ok(result)
}

#[tauri::command(async)]
fn agent_apply_proposal(
    app: AppHandle,
    state: State<'_, StudioState>,
    proposal_path: String,
    expected_preview: Value,
    accepted_paths: Vec<String>,
) -> Result<AgentCommandReport, String> {
    if accepted_paths.is_empty() {
        return Err("select every changed source path before applying an agent proposal".to_owned());
    }
    let root = current_workspace(&state)?;
    let proposal_path = validate_agent_proposal_path(&proposal_path)?;
    let current_preview = run_agent_json(
        &app,
        &root,
        vec![
            OsString::from("agent"),
            OsString::from("preview"),
            proposal_path.clone().into_os_string(),
            OsString::from("--project"),
            OsString::from("uc.project"),
            OsString::from("--json"),
        ],
    )?;
    if current_preview != expected_preview || current_preview["valid"] != Value::Bool(true) {
        return Err("the proposal or source changed after review. Load and review a fresh preview before applying".to_owned());
    }
    let preview_paths = current_preview["changes"].as_array().into_iter().flatten()
        .filter_map(|change| change["path"].as_str().map(str::to_owned))
        .collect::<HashSet<_>>();
    let accepted = accepted_paths.iter().cloned().collect::<HashSet<_>>();
    if accepted.len() != accepted_paths.len() || accepted.len() != preview_paths.len()
        || preview_paths.iter().any(|path| !accepted.contains(path))
    {
        return Err("accepted paths must exactly match every changed source in the reviewed preview".to_owned());
    }
    let mut args = vec![
        OsString::from("agent"),
        OsString::from("apply"),
        proposal_path.into_os_string(),
    ];
    for path in accepted_paths {
        args.push(OsString::from("--accept"));
        args.push(OsString::from(path));
    }
    args.push(OsString::from("--project"));
    args.push(OsString::from("uc.project"));
    let result = run_agent_json(&app, &root, args)?;
    let project = project_snapshot(&app, &root).map_err(|error| {
        format!("agent proposal was applied, but UC Studio could not refresh the project: {error}")
    })?;
    set_project_source_context(&state, &root, &project).map_err(|error| {
        format!("agent proposal was applied, but UC Studio could not refresh source context: {error}")
    })?;
    Ok(AgentCommandReport { result, project })
}

#[tauri::command(async)]
fn agent_undo_last_apply(
    app: AppHandle,
    state: State<'_, StudioState>,
    expected_audit: Value,
    accepted_paths: Vec<String>,
) -> Result<AgentCommandReport, String> {
    if accepted_paths.is_empty() {
        return Err("the latest agent apply has no accepted source paths to restore".to_owned());
    }
    let root = current_workspace(&state)?;
    let current_audit = run_agent_json(
        &app,
        &root,
        vec![
            OsString::from("agent"),
            OsString::from("audit"),
            OsString::from("--project"),
            OsString::from("uc.project"),
            OsString::from("--json"),
        ],
    )?;
    if current_audit != expected_audit || current_audit["undoAvailable"] != Value::Bool(true) {
        return Err("agent audit or undo history changed. Refresh the audit before undoing".to_owned());
    }
    let latest_paths = current_audit["nextUndoFiles"].as_array().into_iter().flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let accepted = accepted_paths.iter().cloned().collect::<HashSet<_>>();
    if accepted.len() != accepted_paths.len() || accepted != latest_paths {
        return Err("undo paths must exactly match the next available agent checkpoint".to_owned());
    }
    let mut args = vec![OsString::from("agent"), OsString::from("undo")];
    for path in accepted_paths {
        args.push(OsString::from("--accept"));
        args.push(OsString::from(path));
    }
    args.push(OsString::from("--project"));
    args.push(OsString::from("uc.project"));
    let result = run_agent_json(&app, &root, args)?;
    let project = project_snapshot(&app, &root).map_err(|error| {
        format!("agent changes were undone, but UC Studio could not refresh the project: {error}")
    })?;
    set_project_source_context(&state, &root, &project).map_err(|error| {
        format!("agent changes were undone, but UC Studio could not refresh source context: {error}")
    })?;
    Ok(AgentCommandReport { result, project })
}

#[tauri::command(async)]
fn agent_audit_history(app: AppHandle, state: State<'_, StudioState>) -> Result<Value, String> {
    let root = current_workspace(&state)?;
    run_agent_json(
        &app,
        &root,
        vec![
            OsString::from("agent"),
            OsString::from("audit"),
            OsString::from("--project"),
            OsString::from("uc.project"),
            OsString::from("--json"),
        ],
    )
}

fn validate_agent_proposal_path(raw_path: &str) -> Result<PathBuf, String> {
    let requested = PathBuf::from(raw_path);
    let metadata = fs::symlink_metadata(&requested)
        .map_err(|error| format!("cannot inspect agent proposal {}: {error}", requested.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("agent proposal must be a regular file, not a symlink".to_owned());
    }
    if metadata.len() > 8 * 1024 * 1024 {
        return Err("agent proposal exceeds the 8 MiB limit".to_owned());
    }
    fs::canonicalize(&requested)
        .map_err(|error| format!("cannot resolve agent proposal {}: {error}", requested.display()))
}

fn run_agent_json(app: &AppHandle, root: &Path, args: Vec<OsString>) -> Result<Value, String> {
    let output = run_compiler_os(app, root, &args)?;
    if !output.status.success() {
        return Err(command_failure("UC agent command failed", &output));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("UC agent command returned invalid JSON: {error}"))
}

fn activate_workspace(state: &StudioState, root: &Path) -> Result<(), String> {
    state.direct.clear(None)?;
    *state.test_snapshot.lock().map_err(|_| "Test snapshot unavailable")? = None;
    let mut workspace = state.workspace.lock().map_err(|_| "workspace state is unavailable")?;
    if workspace.as_deref() != Some(root) { state.debugger.cancel(None); }
    *state.parse_cache.lock().map_err(|_| "parse cache is unavailable")? = Default::default();
    *state.preview_transfer.lock().map_err(|_| "preview cache is unavailable")? = Default::default();
    *workspace = Some(root.to_owned());
    Ok(())
}

fn current_workspace(state: &StudioState) -> Result<PathBuf, String> {
    state
        .workspace
        .lock()
        .map_err(|_| "workspace state is unavailable")?
        .clone()
        .ok_or_else(|| "open a UC project first".to_owned())
}

fn git_status_for_workspace(root: &Path) -> Result<GitStatusSnapshot, String> {
    let root = fs::canonicalize(root).map_err(|error| format!("cannot resolve UC project root for Git status: {error}"))?;
    let repository_output = run_git_command(&root, &["rev-parse", "--show-toplevel"])?;
    let repository_path = String::from_utf8_lossy(&repository_output.stdout).trim().to_owned();
    let repository_root = fs::canonicalize(&repository_path)
        .map_err(|error| format!("cannot resolve Git repository root {repository_path}: {error}"))?;
    if repository_root != root {
        return Err(format!(
            "Git repository root is {}; open that directory as the UC project to inspect its status",
            repository_root.display(),
        ));
    }

    let status_output = run_git_command(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ],
    )?;
    if status_output.stdout.len() > MAX_GIT_STATUS_OUTPUT_BYTES {
        return Err(format!("Git status output exceeds the {} MiB Studio limit", MAX_GIT_STATUS_OUTPUT_BYTES / (1024 * 1024)));
    }

    let branch_output = git_command_output(&root, &["branch", "--show-current"]).ok();
    let branch = branch_output
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|branch| !branch.is_empty());
    let head_output = git_command_output(&root, &["rev-parse", "--verify", "HEAD"])?;
    let head = if head_output.status.success() {
        let value = String::from_utf8(head_output.stdout)
            .map_err(|error| format!("Git HEAD is not UTF-8: {error}"))?
            .trim()
            .to_owned();
        if value.is_empty() || !value.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err("Git returned an invalid HEAD commit ID".to_owned());
        }
        Some(value)
    } else {
        None
    };
    let output_location = project_output_location(&root);
    let (changes, change_count, truncated) = parse_git_status_porcelain(
        &status_output.stdout,
        output_location.as_deref(),
        MAX_GIT_STATUS_ROWS,
    )?;

    Ok(GitStatusSnapshot {
        root: root.to_string_lossy().into_owned(),
        branch,
        head,
        change_count,
        truncated,
        changes,
    })
}

fn git_change_is_staged(change: &GitStatusChange) -> bool {
    change.index_status != " " && change.index_status != "?"
}

fn parse_git_blame_porcelain(bytes: &[u8]) -> Result<Vec<GitBlameLine>, String> {
    let contents = String::from_utf8(bytes.to_vec())
        .map_err(|error| format!("Git blame output is not UTF-8: {error}"))?;
    let mut records = contents.lines();
    let mut lines = Vec::new();
    while let Some(header) = records.next() {
        if header.is_empty() {
            continue;
        }
        let mut fields = header.split_ascii_whitespace();
        let commit = fields.next().ok_or("Git blame returned an invalid header")?;
        let _original_line = fields.next().ok_or("Git blame returned an invalid original line number")?
            .parse::<usize>().map_err(|_| "Git blame returned an invalid original line number")?;
        let line_number = fields.next().ok_or("Git blame returned an invalid final line number")?
            .parse::<usize>().map_err(|_| "Git blame returned an invalid final line number")?;
        if !(commit.len() == 40 || commit.len() == 64)
            || !commit.chars().all(|character| character.is_ascii_hexdigit())
        {
            return Err("Git blame returned an invalid commit ID".to_owned());
        }
        if line_number != lines.len() + 1 {
            return Err("Git blame output did not contain a complete ordered file listing".to_owned());
        }
        let mut author = None;
        let mut author_time = None;
        let mut summary = String::new();
        let mut content = None;
        for field in records.by_ref() {
            if let Some(value) = field.strip_prefix('\t') {
                content = Some(value.to_owned());
                break;
            }
            if let Some(value) = field.strip_prefix("author ") {
                author = Some(value.to_owned());
            } else if let Some(value) = field.strip_prefix("author-time ") {
                author_time = Some(value.parse::<i64>()
                    .map_err(|_| "Git blame returned an invalid author timestamp")?);
            } else if let Some(value) = field.strip_prefix("summary ") {
                summary = value.to_owned();
            }
        }
        let content = content.ok_or("Git blame returned a record without source text")?;
        let author_time = author_time.ok_or("Git blame returned a record without an author timestamp")?;
        lines.push(GitBlameLine {
            line_number,
            committed: !commit.chars().all(|character| character == '0'),
            commit: commit.to_owned(),
            author: author.unwrap_or_else(|| "Unknown author".to_owned()),
            author_time_unix_seconds: author_time,
            summary,
            content,
        });
        if lines.len() > MAX_GIT_BLAME_LINES {
            return Err(format!("Git blame exceeds the {MAX_GIT_BLAME_LINES}-line Studio limit"));
        }
    }
    Ok(lines)
}

fn git_branches_for_workspace(root: &Path) -> Result<GitBranchesSnapshot, String> {
    let status = git_status_for_workspace(root)?;
    let output = run_git_command(
        root,
        &["for-each-ref", "--format=%(refname:strip=2)%00%(objectname)", "refs/heads"],
    )?;
    if output.stdout.len() > MAX_GIT_BRANCH_OUTPUT_BYTES {
        return Err("local branch list exceeds the 256 KiB Studio limit".to_owned());
    }
    let contents = String::from_utf8(output.stdout)
        .map_err(|error| format!("local Git branch data is not UTF-8: {error}"))?;
    let mut branches = Vec::new();
    let mut branch_heads = BTreeMap::new();
    for record in contents.lines().filter(|record| !record.is_empty()) {
        let fields = record.split('\0').collect::<Vec<_>>();
        if fields.len() != 2 || fields[0].is_empty() || !valid_git_object_id(fields[1]) {
            return Err("Git returned an unsupported local branch record".to_owned());
        }
        branches.push(fields[0].to_owned());
        branch_heads.insert(fields[0].to_owned(), fields[1].to_owned());
    }
    if branches.len() > MAX_GIT_BRANCHES {
        return Err(format!("local branch list exceeds the {MAX_GIT_BRANCHES}-branch Studio limit"));
    }
    branches.sort();
    branches.dedup();
    let branch_heads = branch_heads.into_iter()
        .map(|(name, head)| GitBranchHead { name, head })
        .collect();
    Ok(GitBranchesSnapshot { branches, branch_heads, status, warnings: Vec::new() })
}

fn git_tags_for_workspace(root: &Path) -> Result<GitTagsSnapshot, String> {
    let status = git_status_for_workspace(root)?;
    let output = run_git_command(
        root,
        &["for-each-ref", "--format=%(refname:strip=2)%00%(objecttype)%00%(*objectname)%00%(objectname)%00%(contents:subject)", "refs/tags"],
    )?;
    if output.stdout.len() > MAX_GIT_TAG_OUTPUT_BYTES {
        return Err("local tag list exceeds the 256 KiB Studio limit".to_owned());
    }
    let contents = String::from_utf8(output.stdout)
        .map_err(|error| format!("local Git tag data is not UTF-8: {error}"))?;
    let mut tags = Vec::new();
    for record in contents.lines().filter(|record| !record.is_empty()) {
        let fields = record.split('\0').collect::<Vec<_>>();
        if fields.len() != 5 {
            return Err("Git returned an unsupported local tag record".to_owned());
        }
        let name = fields[0];
        let object_type = fields[1];
        let target = if fields[2].is_empty() { fields[3] } else { fields[2] };
        if name.is_empty() || target.is_empty() {
            return Err("Git returned an incomplete local tag record".to_owned());
        }
        tags.push(GitTag {
            name: name.to_owned(),
            object_type: object_type.to_owned(),
            target: target.to_owned(),
            annotation_subject: if object_type == "tag" { fields[4].to_owned() } else { String::new() },
        });
        if tags.len() > MAX_GIT_TAGS {
            return Err(format!("local tag list exceeds the {MAX_GIT_TAGS}-tag Studio limit"));
        }
    }
    Ok(GitTagsSnapshot { tags, status })
}

fn git_stashes_for_workspace(root: &Path) -> Result<GitStashesSnapshot, String> {
    let status = git_status_for_workspace(root)?;
    let output = run_git_command(
        root,
        &["stash", "list", "--format=%gd%x00%H%x00%gs"],
    )?;
    if output.stdout.len() > MAX_GIT_STASH_OUTPUT_BYTES {
        return Err("local stash list exceeds the 256 KiB Studio limit".to_owned());
    }
    let contents = String::from_utf8(output.stdout)
        .map_err(|error| format!("local Git stash data is not UTF-8: {error}"))?;
    let mut stashes = Vec::new();
    for record in contents.lines().filter(|record| !record.is_empty()) {
        let fields = record.split('\0').collect::<Vec<_>>();
        if fields.len() != 3 || !valid_git_stash_selector(fields[0]) || !valid_git_object_id(fields[1]) {
            return Err("Git returned an unsupported local stash record".to_owned());
        }
        stashes.push(GitStash {
            selector: fields[0].to_owned(),
            hash: fields[1].to_owned(),
            subject: fields[2].to_owned(),
        });
        if stashes.len() > MAX_GIT_STASHES {
            return Err(format!("local stash list exceeds the {MAX_GIT_STASHES}-entry Studio limit"));
        }
    }
    Ok(GitStashesSnapshot { stashes, status })
}

fn valid_git_stash_selector(selector: &str) -> bool {
    let Some(index) = selector.strip_prefix("stash@{").and_then(|value| value.strip_suffix('}')) else {
        return false;
    };
    !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_git_object_id(hash: &str) -> bool {
    matches!(hash.len(), 40 | 64) && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_git_stash_branch_snapshot(
    status: &GitStatusSnapshot,
    expected_branch: Option<&str>,
    expected_head: Option<&str>,
) -> Result<(), String> {
    if status.branch.as_deref() != expected_branch || status.head.as_deref() != expected_head {
        return Err("the active branch or commit changed after review. Refresh the stash list before continuing".to_owned());
    }
    Ok(())
}

fn validate_git_stash_create_review(
    status: &GitStatusSnapshot,
    expected_branch: Option<&str>,
    expected_head: Option<&str>,
    expected_changes: &[GitStatusChange],
) -> Result<(), String> {
    validate_git_stash_branch_snapshot(status, expected_branch, expected_head)?;
    if status.truncated {
        return Err("reduce the Git change list below the Studio display limit and refresh before creating a stash".to_owned());
    }
    if expected_changes.len() > MAX_GIT_STATUS_ROWS {
        return Err(format!("the reviewed change list exceeds the {MAX_GIT_STATUS_ROWS}-path Studio limit"));
    }
    if status.changes.iter().any(|change| change.state == "conflict") {
        return Err("resolve merge conflicts before creating a stash".to_owned());
    }
    let mut current = status.changes.clone();
    current.sort_by(|left, right| left.path.cmp(&right.path));
    let mut reviewed = expected_changes.to_vec();
    reviewed.sort_by(|left, right| left.path.cmp(&right.path));
    if current != reviewed {
        return Err("the Git change paths changed after review. Refresh the stash list before creating a stash".to_owned());
    }
    if current.is_empty() {
        return Err("there are no local changes to stash".to_owned());
    }
    if current.iter().any(|change| change.path == "uc.project" && change.state == "untracked") {
        return Err("commit or stage the untracked uc.project manifest before creating a stash".to_owned());
    }
    Ok(())
}

fn validate_git_stash_apply_review(
    status: &GitStatusSnapshot,
    expected_branch: Option<&str>,
    expected_head: Option<&str>,
) -> Result<(), String> {
    validate_git_stash_branch_snapshot(status, expected_branch, expected_head)?;
    if status.truncated {
        return Err("reduce the Git change list below the Studio display limit and refresh before applying a stash".to_owned());
    }
    if !status.changes.is_empty() {
        return Err("commit, stash, or discard all tracked and untracked changes before applying a stash".to_owned());
    }
    Ok(())
}

fn reviewed_git_stash<'a>(
    stashes: &'a [GitStash],
    selector: &str,
    expected_hash: &str,
) -> Result<&'a GitStash, String> {
    if !valid_git_object_id(expected_hash) {
        return Err("the reviewed stash ID is invalid. Refresh the stash list before continuing".to_owned());
    }
    stashes.iter()
        .find(|stash| stash.selector == selector && stash.hash == expected_hash)
        .ok_or_else(|| "the selected stash changed or no longer exists. Refresh the stash list before continuing".to_owned())
}

fn git_stash_changes_project_manifest(root: &Path, hash: &str) -> Result<bool, String> {
    if !valid_git_object_id(hash) {
        return Err("Git returned an invalid stash ID".to_owned());
    }
    let tracked = git_command_output_os(
        root,
        &[
            OsString::from("diff-tree"),
            OsString::from("--no-commit-id"),
            OsString::from("--name-only"),
            OsString::from("--no-ext-diff"),
            OsString::from("--no-textconv"),
            OsString::from("-r"),
            OsString::from("-z"),
            OsString::from(format!("{hash}^1")),
            OsString::from(hash),
        ],
    )?;
    if !tracked.status.success() {
        return Err("cannot inspect the selected stash paths".to_owned());
    }
    if tracked.stdout.len() > MAX_GIT_STATUS_OUTPUT_BYTES {
        return Err("selected stash path list exceeds the 2 MiB Studio limit".to_owned());
    }
    if tracked.stdout.split(|byte| *byte == 0).any(|path| path == b"uc.project") {
        return Ok(true);
    }
    let parents = git_command_output_os(
        root,
        &[
            OsString::from("rev-list"),
            OsString::from("--parents"),
            OsString::from("-n"),
            OsString::from("1"),
            OsString::from(hash),
        ],
    )?;
    if !parents.status.success() {
        return Err("cannot inspect the selected stash parents".to_owned());
    }
    let parents = String::from_utf8_lossy(&parents.stdout).split_ascii_whitespace().map(str::to_owned).collect::<Vec<_>>();
    if parents.len() < 4 {
        return Ok(false);
    }
    if !valid_git_object_id(&parents[3]) {
        return Err("Git returned an invalid stash untracked-tree parent".to_owned());
    }
    let untracked = git_command_output_os(
        root,
        &[
            OsString::from("ls-tree"),
            OsString::from("-r"),
            OsString::from("-z"),
            OsString::from("--name-only"),
            OsString::from(&parents[3]),
        ],
    )?;
    if !untracked.status.success() {
        return Err("cannot inspect the selected stash untracked paths".to_owned());
    }
    if untracked.stdout.len() > MAX_GIT_STATUS_OUTPUT_BYTES {
        return Err("selected stash untracked path list exceeds the 2 MiB Studio limit".to_owned());
    }
    Ok(untracked.stdout.split(|byte| *byte == 0).any(|path| path == b"uc.project"))
}

fn refresh_project_after_git_stash(
    app: &AppHandle,
    state: &StudioState,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Option<ProjectSnapshot> {
    match project_snapshot(app, root) {
        Ok(project) => {
            if let Err(error) = set_project_source_context(state, root, &project) {
                warnings.push(format!("Git stash action finished, but UC source context could not be refreshed: {error}"));
            }
            if let Err(error) = reset_language_server(state) {
                warnings.push(format!("Git stash action finished, but the language server could not be reset: {error}"));
            }
            Some(project)
        }
        Err(error) => {
            warnings.push(format!("Git stash action finished, but the UC project could not be refreshed: {error}"));
            if let Err(error) = clear_project_source_context(state) {
                warnings.push(format!("UC source context could not be cleared after the Git stash action: {error}"));
            }
            if let Err(error) = reset_language_server(state) {
                warnings.push(format!("language server could not be reset after the Git stash action: {error}"));
            }
            None
        }
    }
}

fn validate_git_tag_name(root: &Path, name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 255 || name.starts_with('-') || name.chars().any(char::is_control) {
        return Err("tag name must be a plain local Git tag name of at most 255 bytes".to_owned());
    }
    let reference = format!("refs/tags/{name}");
    let output = git_command_output(root, &["check-ref-format", &reference])?;
    if !output.status.success() {
        return Err("Git rejected the tag name. Use a valid ref name without spaces or control characters".to_owned());
    }
    Ok(())
}

fn validate_git_branch_change(
    root: &Path,
    expected_branch: Option<&str>,
    expected_head: Option<&str>,
) -> Result<GitStatusSnapshot, String> {
    let status = git_status_for_workspace(root)?;
    if status.truncated {
        return Err("reduce the Git change list below the Studio display limit and refresh before changing branches".to_owned());
    }
    if !status.changes.is_empty() {
        return Err("commit or discard all tracked and untracked changes before changing branches".to_owned());
    }
    if status.branch.as_deref() != expected_branch || status.head.as_deref() != expected_head {
        return Err("the active branch or commit changed after review. Refresh the branch list before continuing".to_owned());
    }
    Ok(status)
}

fn validate_git_branch_name(root: &Path, branch: &str) -> Result<(), String> {
    if branch.is_empty() || branch.len() > 255 || branch.starts_with('-')
        || branch.contains("@{-")
        || branch.chars().any(char::is_control)
    {
        return Err("branch name must be a plain local Git branch name of at most 255 bytes".to_owned());
    }
    let output = git_command_output_os(
        root,
        &[
            OsString::from("check-ref-format"),
            OsString::from("--branch"),
            OsString::from(branch),
        ],
    )?;
    if !output.status.success() {
        return Err("Git rejected the branch name. Use a valid local ref name without spaces or control characters".to_owned());
    }
    Ok(())
}

fn ensure_branch_project_manifest_unchanged(root: &Path, old_head: &str, branch: &str) -> Result<(), String> {
    ensure_git_project_manifest_unchanged(root, old_head, branch, &format!("local branch '{branch}'"))
}

fn ensure_git_project_manifest_unchanged(
    root: &Path,
    old_head: &str,
    target_revision: &str,
    description: &str,
) -> Result<(), String> {
    let output = git_command_output(
        root,
        &["diff", "--quiet", "--no-ext-diff", "--no-textconv", old_head, target_revision, "--", "uc.project"],
    )?;
    if output.status.success() {
        return Ok(());
    }
    if output.status.code() == Some(1) {
        return Err(format!("{description} has a different uc.project manifest; open it as a separate workspace"));
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if detail.is_empty() {
        format!("cannot compare uc.project with {description}")
    } else {
        format!("cannot compare uc.project with {description}: {detail}")
    })
}

fn restore_git_branch(root: &Path, branch: Option<&str>, head: Option<&str>) -> Result<(), String> {
    let args = if let Some(branch) = branch {
        vec![OsString::from("switch"), OsString::from("--no-guess"), OsString::from(branch)]
    } else if let Some(head) = head {
        vec![OsString::from("switch"), OsString::from("--detach"), OsString::from(head)]
    } else {
        return Err("the previous branch and HEAD were unavailable".to_owned());
    };
    run_git_command_with_hooks_disabled(root, &args).map(|_| ())
}

fn run_git_command_with_hooks_disabled(root: &Path, args: &[OsString]) -> Result<(Output, Option<String>), String> {
    let (output, cleanup_warning) = git_command_output_with_hooks_disabled(root, args)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let failure = if detail.is_empty() {
            format!("Git operation failed with exit code {:?}", output.status.code())
        } else {
            format!("Git operation failed: {detail}")
        };
        return Err(match cleanup_warning {
            Some(warning) => format!("{failure}; {warning}"),
            None => failure,
        });
    }
    Ok((output, cleanup_warning))
}

fn git_command_output_with_hooks_disabled(root: &Path, args: &[OsString]) -> Result<(Output, Option<String>), String> {
    let hooks_directory = create_git_hooks_directory()?;
    let mut hooks_setting = OsString::from("core.hooksPath=");
    hooks_setting.push(hooks_directory.as_os_str());
    let mut safe_args = vec![
        OsString::from("-c"),
        hooks_setting,
        OsString::from("-c"),
        OsString::from("commit.gpgSign=false"),
    ];
    safe_args.extend_from_slice(args);
    let output = git_command_output_os(root, &safe_args);
    let cleanup = fs::remove_dir(&hooks_directory);
    let output = output?;
    let warning = cleanup.err()
        .map(|error| format!("cannot remove temporary empty Git hooks directory {}: {error}", hooks_directory.display()));
    Ok((output, warning))
}

fn create_git_hooks_directory() -> Result<PathBuf, String> {
    let temporary_root = env::temp_dir();
    for _ in 0..64 {
        let sequence = GIT_HOOKS_DIR_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = temporary_root.join(format!("uc-studio-empty-git-hooks-{}-{sequence}", std::process::id()));
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        match builder.create(&directory) {
            Ok(()) => return Ok(directory),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot create a temporary empty Git hooks directory: {error}")),
        }
    }
    Err("cannot allocate a unique temporary Git hooks directory".to_owned())
}

fn run_git_command(root: &Path, args: &[&str]) -> Result<Output, String> {
    let output = git_command_output(root, args)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let operation = args.first().copied().unwrap_or("command");
        return Err(if detail.is_empty() {
            format!("Git {operation} failed with exit code {:?}", output.status.code())
        } else {
            format!("Git {operation} failed: {detail}")
        });
    }
    Ok(output)
}

fn git_command_output(root: &Path, args: &[&str]) -> Result<Output, String> {
    git_command_output_os(root, &args.iter().map(OsString::from).collect::<Vec<_>>())
}

fn git_command_output_os(root: &Path, args: &[OsString]) -> Result<Output, String> {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "--no-optional-locks",
        ])
        .args(args);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_CONFIG",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_CEILING_DIRECTORIES",
        "GIT_DISCOVERY_ACROSS_FILESYSTEM",
        "GIT_NAMESPACE",
    ] {
        command.env_remove(variable);
    }
    command.output().map_err(|error| format!("cannot start local Git; ensure git is installed and on PATH: {error}"))
}

fn validate_git_relative_path(path: &str) -> Result<(), String> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|component| component.is_empty() || matches!(component, "." | ".."))
        || relative.is_absolute()
        || relative.to_string_lossy() != path
        || relative.components().any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("Git diff path must be a normalized project-relative path using '/'".to_owned());
    }
    Ok(())
}

fn read_git_diff_for_path(root: &Path, args: &[&str], path: &str) -> Result<String, String> {
    let mut command_args = args.iter().map(OsString::from).collect::<Vec<_>>();
    command_args.push(OsString::from(path));
    let output = git_command_output_os(root, &command_args)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            format!("Git diff failed with exit code {:?}", output.status.code())
        } else {
            format!("Git diff failed: {detail}")
        });
    }
    if output.stdout.len() > MAX_GIT_DIFF_OUTPUT_BYTES {
        return Err(format!("Git diff for '{path}' exceeds the {} MiB Studio limit", MAX_GIT_DIFF_OUTPUT_BYTES / (1024 * 1024)));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("Git diff for '{path}' is not UTF-8: {error}"))
}

fn project_output_location(root: &Path) -> Option<String> {
    let manifest = root.join("uc.project");
    let metadata = fs::symlink_metadata(&manifest).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return None;
    }
    let contents = fs::read_to_string(manifest).ok()?;
    contents.lines()
        .find_map(|line| line.strip_prefix("output="))
        .map(|path| path.trim().replace('\\', "/"))
        .filter(|path| !path.is_empty())
}

fn parse_git_status_porcelain(
    bytes: &[u8],
    output_location: Option<&str>,
    maximum_rows: usize,
) -> Result<(Vec<GitStatusChange>, usize, bool), String> {
    let mut records = bytes.split(|byte| *byte == 0).filter(|record| !record.is_empty());
    let mut changes = Vec::new();
    let mut change_count = 0;
    while let Some(record) = records.next() {
        if record.len() < 4 || record[2] != b' ' {
            return Err("Git returned an unsupported porcelain status record".to_owned());
        }
        let status = String::from_utf8_lossy(&record[..2]).into_owned();
        let path = String::from_utf8_lossy(&record[3..]).replace('\\', "/");
        let has_previous_path = status.contains('R') || status.contains('C');
        let previous_path = if has_previous_path {
            Some(String::from_utf8_lossy(records.next().ok_or_else(|| {
                "Git returned a rename record without its previous path".to_owned()
            })?).replace('\\', "/"))
        } else {
            None
        };
        change_count += 1;
        if changes.len() < maximum_rows {
            changes.push(GitStatusChange {
                category: classify_git_change_category(&path, output_location).to_owned(),
                state: classify_git_change_state(&status).to_owned(),
                index_status: status.get(..1).unwrap_or(" ").to_owned(),
                worktree_status: status.get(1..2).unwrap_or(" ").to_owned(),
                path,
                previous_path,
            });
        }
    }
    let truncated = change_count > maximum_rows;
    Ok((changes, change_count, truncated))
}

fn classify_git_change_state(status: &str) -> &'static str {
    if status == "??" {
        "untracked"
    } else if status.contains('U') || matches!(status, "AA" | "DD") {
        "conflict"
    } else if status.contains('R') || status.contains('C') {
        "renamed"
    } else if status.contains('A') {
        "added"
    } else if status.contains('D') {
        "deleted"
    } else if status.contains('M') {
        "modified"
    } else {
        "changed"
    }
}

fn classify_git_change_category(path: &str, output_location: Option<&str>) -> &'static str {
    let path = path.replace('\\', "/");
    if path.to_ascii_lowercase().ends_with(".uc") {
        return "uc";
    }
    if let Some(output_location) = output_location {
        let output = output_location.trim_matches('/');
        let is_file_output = Path::new(output).extension().is_some_and(|extension| {
            matches!(extension.to_string_lossy().to_ascii_lowercase().as_str(), "py" | "js" | "rs" | "cjs")
        });
        if if is_file_output {
            path == output || path == format!("{output}.ucmanifest")
        } else {
            path == output || path.starts_with(&format!("{output}/"))
        } {
            return "generated";
        }
    }
    if path.to_ascii_lowercase().ends_with(".ucmanifest") {
        return "generated";
    }
    if path.to_ascii_lowercase().ends_with(".ucundo") {
        return "config";
    }
    let file_name = Path::new(&path).file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    if matches!(
        file_name.as_str(),
        "uc.project" | ".gitignore" | ".gitattributes" | ".gitmodules" | ".editorconfig"
            | "cargo.toml" | "cargo.lock" | "pyproject.toml" | "requirements.txt"
            | "package.json" | "package-lock.json"
    ) {
        "config"
    } else {
        "native"
    }
}

fn reset_language_server(state: &StudioState) -> Result<(), String> {
    *state
        .lsp
        .lock()
        .map_err(|_| "UC language server state is unavailable")? = None;
    Ok(())
}

fn clear_project_source_context(state: &StudioState) -> Result<(), String> {
    *state.source_context.lock().map_err(|_| "UC project source state is unavailable")? = None;
    Ok(())
}

fn context_for_target(context: &ProjectSourceContext, target: Option<&str>) -> Result<ProjectSourceContext, String> {
    let mut selected = context.clone();
    if let Some(target) = target {
        if !selected.targets.iter().any(|configured| configured.as_str() == target) {
            return Err(format!("target '{target}' is not configured in this UC project"));
        }
        selected.target = target.to_owned();
    }
    Ok(selected)
}

fn set_project_source_context(
    state: &StudioState,
    root: &Path,
    snapshot: &ProjectSnapshot,
) -> Result<(), String> {
    let mut context = state.source_context.lock().map_err(|_| "UC project source state is unavailable")?;
    let previously_read = context.take().filter(|current| current.root == root)
        .map(|current| current.previously_read).unwrap_or_default();
    *context = Some(ProjectSourceContext {
        previously_read,
        root: root.to_owned(),
        source_root: snapshot.source_root.clone(),
        sources: snapshot.sources.clone(),
        excluded: snapshot.excluded.clone(),
        target: snapshot.target.clone(),
        targets: snapshot.targets.clone(),
        split: snapshot.split.clone(),
    });
    Ok(())
}

fn project_snapshot(app: &AppHandle, root: &Path) -> Result<ProjectSnapshot, String> {
    let output = run_compiler(app, root, &["project", "plan", "uc.project", "--json", "--include-generated"])?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let parsed_values = parse_json_stream(&stdout);
    let mut files = Vec::new();
    let mut excluded = Vec::new();
    let mut outputs = Vec::new();
    let mut obsolete = Vec::new();
    let mut diagnostics = Vec::new();
    let mut target = read_manifest_target(root)?;
    let mut framework = None;
    let mut targets = vec![target.clone()];
    let mut logs = stderr;
    let mut plan_valid = false;
    let mut split = "single".to_owned();
    let mut source_root = None;
    let mut source_set_resolved = false;

    for value in &parsed_values {
        if let Some(array) = value.as_array() {
            diagnostics.extend(array.iter().cloned());
        }
    }
    if let Some(object) = parsed_values.iter().rev().find_map(Value::as_object) {
        source_set_resolved = true;
        framework = object.get("framework").and_then(Value::as_str).map(str::to_owned);
        target = object.get("target").and_then(Value::as_str).unwrap_or(&target).to_owned();
        targets = string_array(object.get("targets"));
        if targets.is_empty() { targets.push(target.clone()); }
        split = object.get("split").and_then(Value::as_str).unwrap_or(&split).to_owned();
        source_root = object.get("sourceRoot").and_then(Value::as_str).map(str::to_owned);
        files = string_array(object.get("sources"));
        excluded = string_array(object.get("excluded"));
        outputs = object
            .get("outputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| {
                Some(PlanOutput {
                    path: item.get("path")?.as_str()?.to_owned(),
                    source: item.get("source").and_then(Value::as_str).map(str::to_owned),
                    target: item.get("target").and_then(Value::as_str).map(str::to_owned),
                    status: item.get("status").and_then(Value::as_str).unwrap_or("unknown").to_owned(),
                    conflict: item.get("conflict").and_then(Value::as_str).map(str::to_owned),
                    contents: item.get("contents").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    symbol: item.get("symbol").and_then(Value::as_str).map(str::to_owned),
                    dependencies: string_array(item.get("dependencies")),
                })
            })
            .collect();
        obsolete = object.get("obsolete").and_then(Value::as_array).cloned().unwrap_or_default();
        if let Some(object_diagnostics) = object.get("diagnostics").and_then(Value::as_array) {
            diagnostics.extend(object_diagnostics.iter().cloned());
        }
        plan_valid = !diagnostics.iter().any(is_error_diagnostic);
    }
    if !source_set_resolved {
        match run_compiler(app, root, &["project", "sources", "uc.project", "--json"]) {
            Ok(metadata_output) if metadata_output.status.success() => {
                let metadata_values = parse_json_stream(&String::from_utf8_lossy(&metadata_output.stdout));
                if let Some(object) = metadata_values.iter().rev().find_map(Value::as_object) {
                    source_set_resolved = true;
                    framework = object.get("framework").and_then(Value::as_str).map(str::to_owned);
                    target = object.get("target").and_then(Value::as_str).unwrap_or(&target).to_owned();
                    targets = string_array(object.get("targets"));
                    if targets.is_empty() { targets.push(target.clone()); }
                    split = object.get("split").and_then(Value::as_str).unwrap_or(&split).to_owned();
                    source_root = object.get("sourceRoot").and_then(Value::as_str).map(str::to_owned);
                    files = string_array(object.get("sources"));
                    excluded = string_array(object.get("excluded"));
                } else {
                    append_log(&mut logs, "UC compiler returned no project source metadata.");
                }
                append_log(&mut logs, &String::from_utf8_lossy(&metadata_output.stderr));
            }
            Ok(metadata_output) => append_log(&mut logs, &command_failure("cannot resolve UC project sources", &metadata_output)),
            Err(error) => append_log(&mut logs, &error),
        }
    }
    if parsed_values.is_empty() && !stdout.is_empty() {
        append_log(&mut logs, &stdout);
    }

    if !source_set_resolved {
        files = discover_sources(root)?;
    }
    let sources = files.clone();
    files.extend(excluded.iter().cloned());
    files.sort();
    files.dedup();

    let watch = output_watch::Watch::new(root, outputs.iter().map(|output| output.path.as_str())
        .chain(obsolete.iter().filter_map(|item| item["path"].as_str())));
    let output_watch = app.state::<StudioState>().watches.lock()
        .map_err(|_| "Output watch unavailable")?.register(watch);
    Ok(ProjectSnapshot {
        framework,
        output_watch,
        // A hint only. The compiler validates the full record on preview and undo.
        reverse_checkpoint: pending_reverse_checkpoint(root),
        name: root.file_name().and_then(|name| name.to_str()).unwrap_or("UC Project").to_owned(),
        root: root.to_string_lossy().into_owned(),
        source_root,
        target,
        targets,
        split,
        files,
        sources,
        excluded,
        outputs,
        obsolete,
        diagnostics,
        logs,
        writes: false,
        plan_valid,
    })
}

fn is_error_diagnostic(diagnostic: &Value) -> bool {
    diagnostic.get("severity").and_then(Value::as_str) == Some("error")
}

fn parse_json_stream(contents: &str) -> Vec<Value> {
    let mut values = Vec::new();
    let mut stream = serde_json::Deserializer::from_str(contents).into_iter::<Value>();
    while let Some(value) = stream.next() {
        match value {
            Ok(value) => values.push(value),
            Err(_) => break,
        }
    }
    values
}

fn run_compiler(app: &AppHandle, root: &Path, args: &[&str]) -> Result<Output, String> {
    run_compiler_os(app, root, &args.iter().map(OsString::from).collect::<Vec<_>>())
}

fn compiler_command(compiler: &Path) -> Command {
    let command = Command::new(compiler);
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        let mut command = command;
        // Studio captures compiler output and talks to the language server
        // through pipes. Neither needs a console host or a foreground window.
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    };
    command
}

fn run_compiler_os(app: &AppHandle, root: &Path, args: &[OsString]) -> Result<Output, String> {
    let compiler = compiler_path(app)?;
    compiler_command(&compiler)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| format!("cannot run UC compiler {}: {error}", compiler.display()))
}

fn compiler_path(app: &AppHandle) -> Result<PathBuf, String> {
    let executable = compiler_executable_name(env::consts::EXE_EXTENSION);
    let path = if cfg!(debug_assertions) {
        workspace_root()?.join("target").join("debug").join(executable)
    } else {
        app.path()
            .resource_dir()
            .map_err(|error| format!("cannot resolve app resources: {error}"))?
            .join("compiler")
            .join(executable)
    };
    if !path.is_file() {
        return Err(format!("UC compiler executable is missing: {}", path.display()));
    }
    Ok(path)
}

fn compiler_executable_name(extension: &str) -> String {
    if extension.is_empty() {
        "uc".to_owned()
    } else {
        format!("uc.{extension}")
    }
}

fn workspace_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot resolve UC workspace root".to_owned())
}

fn state_file(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = app.path().app_config_dir().map_err(|error| format!("cannot resolve UC Studio config directory: {error}"))?;
    fs::create_dir_all(&directory).map_err(|error| format!("cannot create UC Studio config directory: {error}"))?;
    Ok(directory.join("state.json"))
}

fn validate_local_source_history_path(root: &Path, relative_path: &str) -> Result<(), String> {
    if relative_path.contains('\\') || relative_path.chars().any(char::is_control) {
        return Err("local source history requires a normalized project-relative path using '/'".to_owned());
    }
    let relative = normalized_project_source_path(relative_path, "local source history path")?;
    if !relative.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
        return Err("local source history is available only for UC source files".to_owned());
    }
    resolve_source(root, relative_path)?;
    Ok(())
}

fn local_source_history_store_path(app: &AppHandle, root: &Path) -> Result<PathBuf, String> {
    let state_path = state_file(app)?;
    let config_directory = state_path.parent().ok_or("UC Studio config directory is unavailable")?;
    let config_metadata = fs::symlink_metadata(config_directory)
        .map_err(|error| format!("cannot inspect UC Studio config directory: {error}"))?;
    if config_metadata.file_type().is_symlink() || !config_metadata.is_dir() {
        return Err("UC Studio config directory must be a regular directory".to_owned());
    }

    let history_directory = config_directory.join("source-history");
    match fs::symlink_metadata(&history_directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("UC Studio source history location must be a regular directory".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&history_directory)
                .map_err(|error| format!("cannot create UC Studio source history directory: {error}"))?;
        }
        Err(error) => return Err(format!("cannot inspect UC Studio source history directory: {error}")),
    }
    let metadata = fs::symlink_metadata(&history_directory)
        .map_err(|error| format!("cannot inspect UC Studio source history directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("UC Studio source history location must be a regular directory".to_owned());
    }

    Ok(history_directory.join(format!("{:016x}.json", local_source_history_workspace_id(root))))
}

fn local_source_history_workspace_id(root: &Path) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in root.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn validate_recovery_source_path(path: &str) -> Result<(), String> {
    let relative = normalized_project_source_path(path, "recovery snapshot path")?;
    if path.len() > 4096 || !relative.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
        return Err("recovery snapshot paths must be normalized project-relative .uc paths".to_owned());
    }
    Ok(())
}

fn is_recovery_hash(hash: &str) -> bool {
    hash.len() == 16
        && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn recovery_content_hash(contents: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in contents {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn validate_recovery_snapshot_store(bytes: &[u8], root: &Path) -> Result<RecoverySnapshotStore, String> {
    if bytes.len() > MAX_RECOVERY_SNAPSHOT_BYTES {
        return Err("UC Studio recovery snapshot exceeds the 32 MiB storage limit".to_owned());
    }
    let store: RecoverySnapshotStore = serde_json::from_slice(bytes)
        .map_err(|error| format!("UC Studio recovery snapshot is invalid JSON: {error}"))?;
    if store.schema_version != 1 {
        return Err(format!("unsupported UC Studio recovery snapshot schema version {}", store.schema_version));
    }
    if store.workspace_root != root.to_string_lossy() {
        return Err("UC Studio recovery snapshot belongs to a different project".to_owned());
    }
    if store.saved_at_unix_ms > 8_640_000_000_000_000 || store.files.len() > MAX_RECOVERY_BUFFER_FILES {
        return Err("UC Studio recovery snapshot metadata exceeds the supported limits".to_owned());
    }
    let mut total_bytes = 0usize;
    let mut seen = HashSet::with_capacity(store.files.len());
    for buffer in &store.files {
        validate_recovery_source_path(&buffer.path)?;
        if !seen.insert(buffer.path.as_str())
            || !is_recovery_hash(&buffer.baseline_hash)
            || (recovery_content_hash(buffer.contents.as_bytes()) == buffer.baseline_hash) != buffer.missing_original
            || buffer.contents.len() as u64 > MAX_SOURCE_BYTES
        {
            return Err("UC Studio recovery snapshot contains an invalid source buffer".to_owned());
        }
        total_bytes = total_bytes.saturating_add(buffer.contents.len());
        if total_bytes > MAX_RECOVERY_SNAPSHOT_BYTES {
            return Err("UC Studio recovery snapshot exceeds the 32 MiB storage limit".to_owned());
        }
    }
    Ok(store)
}

fn recovery_snapshot_store_path(app: &AppHandle, root: &Path) -> Result<PathBuf, String> {
    let state_path = state_file(app)?;
    let config_directory = state_path.parent().ok_or("UC Studio config directory is unavailable")?;
    let config_metadata = fs::symlink_metadata(config_directory)
        .map_err(|error| format!("cannot inspect UC Studio config directory: {error}"))?;
    if config_metadata.file_type().is_symlink() || !config_metadata.is_dir() {
        return Err("UC Studio config directory must be a regular directory".to_owned());
    }
    let recovery_directory = config_directory.join("recovery-snapshots");
    match fs::symlink_metadata(&recovery_directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("UC Studio recovery snapshot location must be a regular directory".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&recovery_directory)
                .map_err(|error| format!("cannot create UC Studio recovery snapshot directory: {error}"))?;
        }
        Err(error) => return Err(format!("cannot inspect UC Studio recovery snapshot directory: {error}")),
    }
    let metadata = fs::symlink_metadata(&recovery_directory)
        .map_err(|error| format!("cannot inspect UC Studio recovery snapshot directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("UC Studio recovery snapshot location must be a regular directory".to_owned());
    }
    Ok(recovery_directory.join(format!("{:016x}.json", local_source_history_workspace_id(root))))
}

fn read_recovery_snapshot(app: &AppHandle, root: &Path) -> Result<Option<RecoverySnapshotStore>, String> {
    let path = recovery_snapshot_store_path(app, root)?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("UC Studio recovery snapshot file must be a regular file".to_owned());
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot inspect UC Studio recovery snapshot: {error}")),
    };
    if metadata.len() > MAX_RECOVERY_SNAPSHOT_BYTES as u64 {
        return Err("UC Studio recovery snapshot exceeds the 32 MiB storage limit".to_owned());
    }
    let file = fs::File::open(&path).map_err(|error| format!("cannot read UC Studio recovery snapshot: {error}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_RECOVERY_SNAPSHOT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read UC Studio recovery snapshot: {error}"))?;
    if bytes.len() > MAX_RECOVERY_SNAPSHOT_BYTES {
        return Err("UC Studio recovery snapshot exceeds the 32 MiB storage limit".to_owned());
    }
    validate_recovery_snapshot_store(&bytes, root).map(Some)
}

fn persist_recovery_snapshot(app: &AppHandle, root: &Path, serialized: &[u8]) -> Result<(), String> {
    if serialized.len() > MAX_RECOVERY_SNAPSHOT_BYTES {
        return Err("recovery snapshot exceeds the 32 MiB storage limit".to_owned());
    }
    let path = recovery_snapshot_store_path(app, root)?;
    persist_recovery_snapshot_to_path(&path, serialized)
}

fn persist_recovery_snapshot_to_path(path: &Path, serialized: &[u8]) -> Result<(), String> {
    persist_local_file(path, "recovery snapshot", serialized)
}

fn clear_recovery_snapshot(app: &AppHandle, root: &Path) -> Result<(), String> {
    let path = recovery_snapshot_store_path(app, root)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err("UC Studio recovery snapshot file must be a regular file".to_owned())
        }
        Ok(_) => fs::remove_file(&path)
            .map_err(|error| format!("cannot clear UC Studio recovery snapshot: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot inspect UC Studio recovery snapshot: {error}")),
    }
}

fn read_local_source_history_store(app: &AppHandle, root: &Path) -> Result<LocalSourceHistoryStore, String> {
    let path = local_source_history_store_path(app, root)?;
    read_local_source_history_store_from_path(&path, root)
}

fn read_local_source_history_store_from_path(path: &Path, root: &Path) -> Result<LocalSourceHistoryStore, String> {
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("UC Studio source history file must be a regular file".to_owned());
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LocalSourceHistoryStore {
                schema_version: 1,
                workspace_root: root.to_string_lossy().into_owned(),
                entries: Vec::new(),
            });
        }
        Err(error) => return Err(format!("cannot inspect UC Studio source history file: {error}")),
    };
    if metadata.len() > MAX_SOURCE_HISTORY_STORE_BYTES as u64 {
        return Err("UC Studio source history file exceeds the 16 MiB storage limit".to_owned());
    }
    let bytes = fs::read(&path).map_err(|error| format!("cannot read UC Studio source history: {error}"))?;
    let store: LocalSourceHistoryStore = serde_json::from_slice(&bytes)
        .map_err(|error| format!("UC Studio source history is invalid JSON: {error}"))?;
    validate_local_source_history_store(&store, root)?;
    Ok(store)
}

fn validate_local_source_history_store(store: &LocalSourceHistoryStore, root: &Path) -> Result<(), String> {
    if store.schema_version != 1 {
        return Err(format!("unsupported UC Studio source history schema version {}", store.schema_version));
    }
    if store.workspace_root != root.to_string_lossy() {
        return Err("UC Studio source history workspace key does not match the current project".to_owned());
    }
    if store.entries.len() > MAX_SOURCE_HISTORY_TOTAL_VERSIONS {
        return Err("UC Studio source history contains more versions than the Studio limit".to_owned());
    }
    let mut ids = HashSet::with_capacity(store.entries.len());
    let mut versions_per_path = HashMap::<String, usize>::new();
    for entry in &store.entries {
        let relative = normalized_project_source_path(&entry.path, "stored local source history path")?;
        let path_version_count = versions_per_path.entry(entry.path.clone()).or_default();
        *path_version_count += 1;
        if entry.path.contains('\\')
            || !relative.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
            || entry.id.is_empty()
            || entry.id.len() > 128
            || entry.id.chars().any(char::is_control)
            || !ids.insert(entry.id.as_str())
            || entry.saved_at_unix_ms > 8_640_000_000_000_000
            || entry.contents.len() > MAX_SOURCE_HISTORY_VERSION_BYTES
            || *path_version_count > MAX_SOURCE_HISTORY_VERSIONS_PER_FILE
        {
            return Err("UC Studio source history contains an invalid entry".to_owned());
        }
    }
    Ok(())
}

fn record_local_source_history(
    app: &AppHandle,
    root: &Path,
    relative_path: &str,
    previous_contents: &[u8],
) -> Result<Option<String>, String> {
    if previous_contents.len() > MAX_SOURCE_HISTORY_VERSION_BYTES {
        return Ok(Some("local history skipped this version because it exceeds the 1 MiB per-version limit".to_owned()));
    }
    let contents = match String::from_utf8(previous_contents.to_vec()) {
        Ok(contents) => contents,
        Err(_) => return Ok(Some("local history skipped this version because it is not valid UTF-8".to_owned())),
    };

    let _guard = SOURCE_HISTORY_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut store = read_local_source_history_store(app, root)?;
    if store.entries.iter().rev().find(|entry| entry.path == relative_path)
        .is_some_and(|entry| entry.contents == contents)
    {
        return Ok(None);
    }

    let timestamp_nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let sequence = SOURCE_HISTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    append_local_source_history_entry(&mut store, LocalSourceHistoryEntry {
        id: format!("{timestamp_nanos:x}-{:x}-{sequence:x}", std::process::id()),
        path: relative_path.to_owned(),
        saved_at_unix_ms: timestamp_nanos.saturating_div(1_000_000).min(u64::MAX as u128) as u64,
        contents,
    });

    loop {
        let serialized = serde_json::to_vec(&store)
            .map_err(|error| format!("cannot serialize UC Studio source history: {error}"))?;
        if serialized.len() <= MAX_SOURCE_HISTORY_STORE_BYTES {
            persist_local_source_history_store(app, root, &serialized)?;
            return Ok(None);
        }
        if store.entries.len() <= 1 {
            return Ok(Some("local history skipped this version because the history store reached its 16 MiB limit".to_owned()));
        }
        store.entries.remove(0);
    }
}

fn append_local_source_history_entry(store: &mut LocalSourceHistoryStore, entry: LocalSourceHistoryEntry) {
    let path = entry.path.clone();
    store.entries.push(entry);
    while store.entries.iter().filter(|candidate| candidate.path == path).count() > MAX_SOURCE_HISTORY_VERSIONS_PER_FILE {
        if let Some(oldest) = store.entries.iter().position(|candidate| candidate.path == path) {
            store.entries.remove(oldest);
        } else {
            break;
        }
    }
    while store.entries.len() > MAX_SOURCE_HISTORY_TOTAL_VERSIONS {
        store.entries.remove(0);
    }
}

fn persist_local_source_history_store(app: &AppHandle, root: &Path, serialized: &[u8]) -> Result<(), String> {
    let path = local_source_history_store_path(app, root)?;
    persist_local_source_history_store_to_path(&path, serialized)
}

fn persist_local_source_history_store_to_path(path: &Path, serialized: &[u8]) -> Result<(), String> {
    if serialized.len() > MAX_SOURCE_HISTORY_STORE_BYTES {
        return Err("UC Studio source history exceeds the 16 MiB storage limit".to_owned());
    }
    persist_local_file(path, "source history", serialized)
}

fn check_local_file(path: &Path, label: &str, writing: bool) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() =>
            Err(format!("UC Studio {label} file must be a regular file")),
        Ok(meta) if writing && meta.permissions().readonly() =>
            Err(format!("UC Studio {label} file is read-only")),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot inspect UC Studio {label}: {error}")),
    }
}

fn persist_local_file(path: &Path, label: &str, serialized: &[u8]) -> Result<(), String> {
    persist_local_file_with(path, label, |file| file.write_all(serialized))
}

fn persist_local_file_with(
    path: &Path, label: &str, write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| format!("UC Studio {label} directory is unavailable"))?;
    check_local_file(path, label, true)?;
    let replacement = stage_file(parent, true, write)
        .map_err(|error| format!("cannot stage UC Studio {label}: {error}"))?;
    let result = check_local_file(path, label, true).and_then(|_| {
        replace_local_history_file_atomically(&replacement, path)
            .map_err(|error| format!("cannot publish UC Studio {label}: {error}"))
    });
    if result.is_err() { let _ = fs::remove_file(&replacement); }
    result
}

fn replace_local_history_file_atomically(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "Kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(existing_file_name: *const u16, new_file_name: *const u16, flags: u32) -> i32;
        }
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
        let from_wide = from.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<_>>();
        let to_wide = to.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                from_wide.as_ptr(),
                to_wide.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

fn append_studio_log_entries_to(
    directory: &Path,
    entries: &[StudioLogEntry],
    max_bytes: u64,
    retained_backups: usize,
) -> std::io::Result<()> {
    fs::create_dir_all(directory)?;
    let directory_metadata = fs::symlink_metadata(directory)?;
    if directory_metadata.file_type().is_symlink() || !directory_metadata.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "log directory must be a regular directory"));
    }

    let log_path = directory.join("uc-studio.jsonl");
    for entry in entries {
        let entry = normalize_studio_log_entry(entry);
        if entry.message.is_empty() {
            continue;
        }
        let mut line = serde_json::to_vec(&entry)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        line.push(b'\n');

        let current_length = regular_file_length_or_zero(&log_path)?;
        if current_length > 0 && current_length.saturating_add(line.len() as u64) > max_bytes {
            rotate_studio_log(&log_path, retained_backups)?;
        }

        let mut file = fs::OpenOptions::new().create(true).append(true).open(&log_path)?;
        file.write_all(&line)?;
        drop(file);
    }
    Ok(())
}

fn read_studio_log_entries_from(directory: &Path, max_entries: usize) -> std::io::Result<Vec<StudioLogEntry>> {
    if max_entries == 0 {
        return Ok(Vec::new());
    }
    let directory_metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if directory_metadata.file_type().is_symlink() || !directory_metadata.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "log directory must be a regular directory"));
    }

    let log_path = directory.join("uc-studio.jsonl");
    let mut paths = (1..=STUDIO_LOG_BACKUPS).rev()
        .map(|generation| rotated_studio_log_path(&log_path, generation))
        .collect::<Vec<_>>();
    paths.push(log_path);

    let maximum_file_size = STUDIO_LOG_MAX_BYTES + MAX_STUDIO_LOG_MESSAGE_BYTES as u64 + 4 * 1024;
    let mut entries = VecDeque::new();
    for path in paths {
        let length = regular_file_length_or_zero(&path)?;
        if length == 0 || length > maximum_file_size {
            continue;
        }
        let contents = fs::read(&path)?;
        for line in contents.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            let Ok(entry) = serde_json::from_slice::<StudioLogEntry>(line) else {
                continue;
            };
            entries.push_back(normalize_studio_log_entry(&entry));
            if entries.len() > max_entries {
                entries.pop_front();
            }
        }
    }
    Ok(entries.into_iter().collect())
}

fn regular_file_length_or_zero(path: &Path) -> std::io::Result<u64> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("log path {} must be a regular file", path.display()),
        )),
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

fn regular_log_file_exists(path: &Path) -> std::io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("log path {} must be a regular file", path.display()),
        )),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn rotate_studio_log(log_path: &Path, retained_backups: usize) -> std::io::Result<()> {
    if retained_backups == 0 {
        if regular_file_length_or_zero(log_path)? > 0 {
            fs::remove_file(log_path)?;
        }
        return Ok(());
    }

    for generation in (1..=retained_backups).rev() {
        let source = rotated_studio_log_path(log_path, generation);
        if !regular_log_file_exists(&source)? {
            continue;
        }
        if generation == retained_backups {
            fs::remove_file(&source).map_err(|error| std::io::Error::new(
                error.kind(), format!("cannot remove rotated log {}: {error}", source.display()),
            ))?;
        } else {
            let destination = rotated_studio_log_path(log_path, generation + 1);
            if regular_log_file_exists(&destination)? {
                fs::remove_file(&destination).map_err(|error| std::io::Error::new(
                    error.kind(), format!("cannot remove old log backup {}: {error}", destination.display()),
                ))?;
            }
            fs::copy(&source, &destination).map_err(|error| std::io::Error::new(
                error.kind(), format!("cannot copy log backup {} to {}: {error}", source.display(), destination.display()),
            ))?;
        }
    }

    if regular_log_file_exists(log_path)? {
        let destination = rotated_studio_log_path(log_path, 1);
        if regular_log_file_exists(&destination)? {
            fs::remove_file(&destination).map_err(|error| std::io::Error::new(
                error.kind(), format!("cannot remove current log backup {}: {error}", destination.display()),
            ))?;
        }
        fs::copy(log_path, &destination).map_err(|error| std::io::Error::new(
            error.kind(), format!("cannot copy current log {} to {}: {error}", log_path.display(), destination.display()),
        ))?;
        fs::OpenOptions::new().write(true).truncate(true).open(log_path)?.sync_data()?;
    }
    Ok(())
}

fn rotated_studio_log_path(log_path: &Path, generation: usize) -> PathBuf {
    let file_name = log_path.file_name().unwrap_or_default().to_string_lossy();
    log_path.with_file_name(format!("{file_name}.{generation}"))
}

fn normalize_studio_log_entry(entry: &StudioLogEntry) -> StudioLogEntry {
    let channel = match entry.channel.as_str() {
        "studio" | "workspace" | "compiler" | "build" | "generation" | "git" | "recovery" => entry.channel.clone(),
        _ => "studio".to_owned(),
    };
    let severity = match entry.severity.as_str() {
        "info" | "warning" | "error" => entry.severity.clone(),
        _ => "info".to_owned(),
    };
    let mut message = redact_studio_log_secrets(&entry.message);
    if message.len() > MAX_STUDIO_LOG_MESSAGE_BYTES {
        const SUFFIX: &str = " …[truncated]";
        let mut end = MAX_STUDIO_LOG_MESSAGE_BYTES.saturating_sub(SUFFIX.len());
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
        message.push_str(SUFFIX);
    }
    StudioLogEntry { timestamp: entry.timestamp, channel, severity, message }
}

fn redact_studio_log_secrets(message: &str) -> String {
    const SENSITIVE_KEYS: &[&str] = &[
        "api_key", "api-key", "apikey", "access_token", "access-token", "accesstoken", "password", "secret",
    ];
    let mut redacted = String::with_capacity(message.len());
    let mut cursor = 0;
    let mut index = 0;

    while index < message.len() {
        let previous = message[..index].chars().next_back();
        let starts_word = previous.is_none_or(|character| !character.is_ascii_alphanumeric() && character != '_');
        let remaining = &message[index..];

        if starts_word && remaining.get(..6).is_some_and(|word| word.eq_ignore_ascii_case("bearer")) {
            let after_word = index + 6;
            if message.get(after_word..).and_then(|tail| tail.chars().next()).is_some_and(char::is_whitespace) {
                let mut value_start = after_word;
                while let Some(character) = message[value_start..].chars().next() {
                    if !character.is_whitespace() {
                        break;
                    }
                    value_start += character.len_utf8();
                }
                let mut value_end = value_start;
                while let Some(character) = message[value_end..].chars().next() {
                    if !(character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '~' | '+' | '/' | '-' | '=')) {
                        break;
                    }
                    value_end += character.len_utf8();
                }
                if value_end > value_start {
                    redacted.push_str(&message[cursor..value_start]);
                    redacted.push_str("[REDACTED]");
                    cursor = value_end;
                    index = value_end;
                    continue;
                }
            }
        }

        let key = starts_word.then(|| SENSITIVE_KEYS.iter().find(|key| {
            remaining.get(..key.len()).is_some_and(|candidate| candidate.eq_ignore_ascii_case(key))
                && message.get(index + key.len()..).and_then(|tail| tail.chars().next())
                    .is_none_or(|character| !character.is_ascii_alphanumeric() && character != '_')
        })).flatten();
        if let Some(key) = key {
            let key_end = index + key.len();
            let mut value_start = key_end;
            while let Some(character) = message[value_start..].chars().next() {
                if !character.is_whitespace() {
                    break;
                }
                value_start += character.len_utf8();
            }
            if message.as_bytes().get(value_start).is_some_and(|character| matches!(character, b'=' | b':')) {
                value_start += 1;
                while let Some(character) = message[value_start..].chars().next() {
                    if !character.is_whitespace() {
                        break;
                    }
                    value_start += character.len_utf8();
                }
                let mut value_end = value_start;
                if matches!(message.as_bytes().get(value_start), Some(b'\'' | b'"')) {
                    let quote = message.as_bytes()[value_start];
                    value_end += 1;
                    while let Some(character) = message[value_end..].chars().next() {
                        let character_end = value_end + character.len_utf8();
                        value_end = character_end;
                        if character as u32 == quote as u32 {
                            break;
                        }
                    }
                } else {
                    while let Some(character) = message[value_end..].chars().next() {
                        if character.is_whitespace() || matches!(character, ',' | ';') {
                            break;
                        }
                        value_end += character.len_utf8();
                    }
                }
                if value_end > value_start {
                    redacted.push_str(&message[cursor..value_start]);
                    redacted.push_str("[REDACTED]");
                    cursor = value_end;
                    index = value_end;
                    continue;
                }
            }
        }

        let character = remaining.chars().next().expect("index is a character boundary");
        index += character.len_utf8();
    }

    redacted.push_str(&message[cursor..]);
    redacted
}

fn read_application_state(path: &Path) -> Result<Value, String> {
    if !check_local_file(path, "state", false)? {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(path).map_err(|error| format!("cannot read UC Studio state: {error}"))?;
    let value: Value = serde_json::from_str(&text).map_err(|error| format!("UC Studio state is malformed: {error}"))?;
    if !value.is_object() {
        return Err("UC Studio state must be a JSON object".to_owned());
    }
    Ok(value)
}

fn write_application_state(path: &Path, value: &Value) -> Result<(), String> {
    persist_local_file(path, "state", value.to_string().as_bytes())
}

fn save_last_workspace_state(path: &Path, root: &str) -> Result<(), String> {
    let mut value = read_application_state(path)?;
    let previous_root = value.get("last_workspace").and_then(Value::as_str);
    if previous_root != Some(root) {
        value["open_files"] = json!([]);
        value["dirty_sources"] = json!([]);
        value["active_file"] = Value::Null;
    }
    value["last_workspace"] = json!(root);
    write_application_state(path, &value)
}

fn save_workspace_session_state(
    path: &Path,
    root: &str,
    open_files: &[WorkspaceFileRef],
    dirty_sources: &[String],
    active_file: Option<&WorkspaceFileRef>,
) -> Result<(), String> {
    let mut value = read_application_state(path)?;
    value["last_workspace"] = json!(root);
    value["open_files"] = json!(open_files);
    value["dirty_sources"] = json!(dirty_sources);
    value["active_file"] = json!(active_file);
    write_application_state(path, &value)
}

fn validate_session_source_paths(root: &Path, paths: Vec<String>) -> Result<Vec<String>, String> {
    if paths.len() > MAX_OPEN_SESSION_FILES {
        return Err(format!("UC Studio can restore at most {MAX_OPEN_SESSION_FILES} source tabs"));
    }
    let mut validated = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        if path.len() > 4096 {
            return Err("session source path exceeds 4096 bytes".to_owned());
        }
        resolve_source(root, &path)?;
        if seen.insert(path.clone()) {
            validated.push(path);
        }
    }
    Ok(validated)
}

fn validate_session_files(root: &Path, files: Vec<WorkspaceFileRef>) -> Result<Vec<WorkspaceFileRef>, String> {
    if files.len() > MAX_OPEN_SESSION_FILES {
        return Err(format!("UC Studio can restore at most {MAX_OPEN_SESSION_FILES} open files"));
    }
    let mut validated = Vec::new();
    let mut seen = HashSet::new();
    for file in files {
        if file.path.len() > 4096 {
            return Err("session file path exceeds 4096 bytes".to_owned());
        }
        match file.kind.as_str() {
            "source" => {
                resolve_source(root, &file.path)?;
            }
            "output" => validate_session_output_path(&file.path)?,
            _ => return Err(format!("unknown workspace session file kind '{}'", file.kind)),
        }
        if seen.insert((file.kind.clone(), file.path.clone())) {
            validated.push(file);
        }
    }
    Ok(validated)
}

fn validate_session_output_path(path: &str) -> Result<(), String> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|component| component.is_empty() || matches!(component, "." | ".."))
        || relative.is_absolute()
        || relative.components().any(|component| !matches!(component, Component::Normal(_)))
        || relative.to_string_lossy() != path
    {
        return Err("session output path must be a normalized relative path using '/'".to_owned());
    }
    Ok(())
}

fn save_last_workspace(app: &AppHandle, root: &Path) -> Result<(), String> {
    save_last_workspace_state(&state_file(app)?, &root.to_string_lossy())
}

fn read_manifest_target(root: &Path) -> Result<String, String> {
    let manifest = fs::read_to_string(root.join("uc.project"))
        .map_err(|error| format!("cannot read uc.project: {error}"))?;
    Ok(manifest
        .lines()
        .find_map(|line| line.strip_prefix("target="))
        .filter(|target| matches!(*target, "python" | "javascript" | "rust"))
        .unwrap_or("python")
        .to_owned())
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn append_log(logs: &mut String, text: &str) {
    if !logs.is_empty() && !logs.ends_with('\n') {
        logs.push('\n');
    }
    logs.push_str(text);
}

fn command_failure(action: &str, output: &Output) -> String {
    let mut message = format!("{action} (exit code {:?})", output.status.code());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stderr.trim().is_empty() {
        message.push_str(": ");
        message.push_str(stderr.trim());
    } else if !stdout.trim().is_empty() {
        message.push_str(": ");
        message.push_str(stdout.trim());
    }
    message
}

fn resolve_source(root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(relative_path);
    if relative.as_os_str().is_empty()
        || relative.is_absolute()
        || relative.components().any(|component| !matches!(component, Component::Normal(_)))
        || !relative.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
    {
        return Err("source path must be a normalized project-relative .uc path".to_owned());
    }
    let path = root.join(relative);
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("source must be a regular file, not a symlink".to_owned());
    }
    let canonical = fs::canonicalize(&path)
        .map_err(|error| format!("cannot resolve source {}: {error}", path.display()))?;
    if !canonical.starts_with(root) {
        return Err("source path escapes the selected workspace".to_owned());
    }
    Ok(canonical)
}

fn create_source_file_on_disk(
    root: &Path,
    source_root: &str,
    relative_path: &str,
    excluded: &[String],
) -> Result<PathBuf, String> {
    fn normalized_relative_path(path: &str, label: &str) -> Result<PathBuf, String> {
        let relative = Path::new(path);
        if path.is_empty()
            || path.contains(['\\', ':'])
            || path.contains('=')
            || path.chars().any(char::is_control)
            || path.split('/').any(|component| component.is_empty() || matches!(component, "." | ".."))
            || relative.is_absolute()
            || relative.components().any(|component| !matches!(component, Component::Normal(_)))
            || relative.to_string_lossy().replace('\\', "/") != path
        {
            return Err(format!("{label} must be a normalized project-relative path using '/'"));
        }
        Ok(relative.to_path_buf())
    }

    let root = fs::canonicalize(root).map_err(|error| format!("cannot resolve workspace: {error}"))?;
    let source_root_path = normalized_relative_path(source_root, "source root")?;
    let relative = normalized_relative_path(relative_path, "source path")?;
    if !relative.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
        return Err("source path must use the .uc extension".to_owned());
    }
    if !relative.starts_with(&source_root_path) || relative == source_root_path {
        return Err(format!("new source must be beneath project source root '{source_root}'"));
    }
    if excluded.iter().any(|excluded_path| excluded_path == relative_path) {
        return Err(format!("cannot create '{relative_path}': the path is excluded by the project manifest"));
    }

    let parent = relative.parent().ok_or("source path must have a parent directory")?;
    let mut current = root.clone();
    for component in parent.components() {
        let Component::Normal(name) = component else {
            return Err("source path contains an invalid component".to_owned());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!("source directory is not a regular directory: {}", current.display()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current)
                    .map_err(|error| format!("cannot create source directory {}: {error}", current.display()))?;
            }
            Err(error) => return Err(format!("cannot inspect source directory {}: {error}", current.display())),
        }
    }
    let canonical_parent = fs::canonicalize(&current)
        .map_err(|error| format!("cannot resolve source directory {}: {error}", current.display()))?;
    if !canonical_parent.starts_with(&root) {
        return Err("source path escapes the selected workspace".to_owned());
    }

    let path = root.join(&relative);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                format!("source file already exists: {}", path.display())
            } else {
                format!("cannot create source file {}: {error}", path.display())
            }
        })?;
    file.write_all(b"")
        .map_err(|error| format!("cannot initialize source file {}: {error}", path.display()))?;
    Ok(path)
}

struct StagedSourceUpdate {
    relative_path: String,
    report_as_updated_source: bool,
    path: PathBuf,
    replacement: PathBuf,
    backup: PathBuf,
    original_fingerprint: u64,
    original_staged: bool,
    replacement_installed: bool,
    replacement_fingerprint: u64,
}

struct SourceRenameTransaction {
    old_path: PathBuf,
    new_path: PathBuf,
    source_moved: bool,
    updates: Vec<StagedSourceUpdate>,
}

fn rename_file_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "Kernel32")]
        unsafe extern "system" {
            fn MoveFileW(existing_file_name: *const u16, new_file_name: *const u16) -> i32;
        }
        let from_wide = from.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<_>>();
        let to_wide = to.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<_>>();
        let moved = unsafe { MoveFileW(from_wide.as_ptr(), to_wide.as_ptr()) };
        if moved == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(from, to)?;
        if let Err(error) = fs::remove_file(from) {
            let _ = fs::remove_file(to);
            return Err(error);
        }
        Ok(())
    }
}

fn content_fingerprint(contents: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    contents.hash(&mut hasher);
    hasher.finish()
}

impl SourceRenameTransaction {
    fn updated_sources(&self) -> Vec<String> {
        self.updates.iter()
            .filter(|update| update.report_as_updated_source)
            .map(|update| update.relative_path.clone())
            .collect()
    }

    fn rollback(&mut self) -> Result<(), String> {
        let mut errors = Vec::new();
        if self.source_moved {
            match rename_file_no_replace(&self.new_path, &self.old_path) {
                Ok(()) => self.source_moved = false,
                Err(error) => errors.push(format!("cannot restore {} from {}: {error}", self.old_path.display(), self.new_path.display())),
            }
        }
        for update in self.updates.iter_mut().rev() {
            if update.replacement_installed {
                match fs::read(&update.path) {
                    Ok(contents) if content_fingerprint(&contents) == update.replacement_fingerprint => {
                        if let Err(error) = fs::remove_file(&update.path) {
                            errors.push(format!("cannot clear updated source {} before rollback: {error}", update.path.display()));
                            continue;
                        }
                        update.replacement_installed = false;
                    }
                    Ok(_) => {
                        errors.push(format!("source {} changed during rollback; preserving it and backup {}", update.path.display(), update.backup.display()));
                        continue;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => update.replacement_installed = false,
                    Err(error) => {
                        errors.push(format!("cannot inspect updated source {} during rollback: {error}", update.path.display()));
                        continue;
                    }
                }
            }
            if update.original_staged {
                match rename_file_no_replace(&update.backup, &update.path) {
                    Ok(()) => update.original_staged = false,
                    Err(error) => errors.push(format!("cannot restore {} from {}: {error}", update.path.display(), update.backup.display())),
                }
            } else if update.backup.exists() {
                if let Err(error) = fs::remove_file(&update.backup) {
                    errors.push(format!("cannot remove temporary backup {}: {error}", update.backup.display()));
                }
            }
            if update.replacement.exists() {
                if let Err(error) = fs::remove_file(&update.replacement) {
                    errors.push(format!("cannot remove staged source {}: {error}", update.replacement.display()));
                }
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }

    fn finalize(self) -> Vec<String> {
        let mut warnings = Vec::new();
        for update in self.updates {
            if update.backup.exists() {
                if let Err(error) = fs::remove_file(&update.backup) {
                    warnings.push(format!("temporary backup {} remains: {error}", update.backup.display()));
                }
            }
            if update.replacement.exists() {
                if let Err(error) = fs::remove_file(&update.replacement) {
                    warnings.push(format!("staged source {} remains: {error}", update.replacement.display()));
                }
            }
        }
        warnings
    }
}

fn normalized_project_source_path(path: &str, label: &str) -> Result<PathBuf, String> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.contains(['\\', ':'])
        || path.contains('=')
        || path.chars().any(char::is_control)
        || path.split('/').any(|component| component.is_empty() || matches!(component, "." | ".."))
        || relative.is_absolute()
        || relative.components().any(|component| !matches!(component, Component::Normal(_)))
        || relative.to_string_lossy().replace('\\', "/") != path
    {
        return Err(format!("{label} must be a normalized project-relative path using '/'"));
    }
    Ok(relative.to_path_buf())
}

fn validate_regular_source_parent(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    if let Some(parent) = relative.parent() {
        for component in parent.components() {
            let Component::Normal(name) = component else {
                return Err("source path contains an invalid directory component".to_owned());
            };
            current.push(name);
            let metadata = fs::symlink_metadata(&current)
                .map_err(|error| format!("cannot inspect source directory {}: {error}", current.display()))?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(format!("source directory is not a regular directory: {}", current.display()));
            }
        }
    }
    let canonical_parent = fs::canonicalize(&current)
        .map_err(|error| format!("cannot resolve source directory {}: {error}", current.display()))?;
    if !canonical_parent.starts_with(root) {
        return Err("source directory escapes the selected workspace".to_owned());
    }
    Ok(())
}

fn write_unique_source_temp(parent: &Path, contents: &[u8]) -> Result<PathBuf, String> {
    stage_file(parent, false, |file| file.write_all(contents))
}

fn stage_file(
    parent: &Path, private: bool, write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> Result<PathBuf, String> {
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    for _ in 0..128 {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".uc-studio-{}-{timestamp}-{id}.tmp", std::process::id()));
        let mut file = match options.open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot stage file in {}: {error}", parent.display())),
        };
        if let Err(error) = write(&mut file).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(format!("cannot write staged file {}: {error}", path.display()));
        }
        return Ok(path);
    }
    Err(format!("cannot allocate a unique staging file in {}", parent.display()))
}

fn unique_unused_source_path(parent: &Path) -> Result<PathBuf, String> {
    static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(0);
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    for _ in 0..128 {
        let id = NEXT_BACKUP_ID.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".uc-studio-backup-{}-{timestamp}-{id}.tmp", std::process::id()));
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                drop(file);
                fs::remove_file(&path).map_err(|error| format!("cannot prepare temporary backup {}: {error}", path.display()))?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot prepare temporary backup in {}: {error}", parent.display())),
        }
    }
    Err(format!("cannot allocate a unique backup path in {}", parent.display()))
}

fn rewrite_single_source_manifest(contents: &str, from_path: &str, to_path: &str) -> Result<String, String> {
    let mut rewritten = String::with_capacity(contents.len() + to_path.len().saturating_sub(from_path.len()));
    let mut source_field_seen = false;
    for chunk in contents.split_inclusive('\n') {
        let (line, ending) = if let Some(line) = chunk.strip_suffix("\r\n") {
            (line, "\r\n")
        } else if let Some(line) = chunk.strip_suffix('\n') {
            (line, "\n")
        } else if let Some(line) = chunk.strip_suffix('\r') {
            (line, "\r")
        } else {
            (chunk, "")
        };
        if let Some(value) = line.strip_prefix("source=") {
            if source_field_seen {
                return Err("uc.project contains more than one source field".to_owned());
            }
            if value != from_path {
                return Err(format!("uc.project source field does not match '{from_path}'"));
            }
            source_field_seen = true;
            rewritten.push_str("source=");
            rewritten.push_str(to_path);
            rewritten.push_str(ending);
        } else {
            rewritten.push_str(chunk);
        }
    }
    if !source_field_seen {
        return Err("uc.project has no source field to update".to_owned());
    }
    Ok(rewritten)
}

fn rename_single_source_file_on_disk(
    root: &Path,
    from_path: &str,
    to_path: &str,
    included_sources: &[String],
    excluded_paths: &[String],
) -> Result<SourceRenameTransaction, String> {
    let root = fs::canonicalize(root).map_err(|error| format!("cannot resolve workspace: {error}"))?;
    let from = normalized_project_source_path(from_path, "source path")?;
    let to = normalized_project_source_path(to_path, "destination path")?;
    if from == to {
        return Err("source path is unchanged".to_owned());
    }
    if !from.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
        || !to.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
    {
        return Err("source paths must use the .uc extension".to_owned());
    }
    if included_sources.len() != 1 || !included_sources.iter().any(|path| path == from_path) {
        return Err("single-source project rename requires its one included UC source".to_owned());
    }
    if excluded_paths.iter().any(|path| path == from_path || path.eq_ignore_ascii_case(from_path)) {
        return Err(format!("cannot rename '{from_path}': the source is excluded by the project manifest"));
    }
    validate_regular_source_parent(&root, &from)?;
    validate_regular_source_parent(&root, &to)?;
    let old_absolute = resolve_source(&root, from_path)?;
    let new_absolute = root.join(&to);
    match fs::symlink_metadata(&new_absolute) {
        Ok(_) => return Err(format!("source destination already exists: {}", new_absolute.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot inspect source destination {}: {error}", new_absolute.display())),
    }

    let manifest = root.join("uc.project");
    let manifest_metadata = fs::symlink_metadata(&manifest)
        .map_err(|error| format!("cannot inspect project manifest {}: {error}", manifest.display()))?;
    if manifest_metadata.file_type().is_symlink() || !manifest_metadata.is_file() {
        return Err("uc.project must be a regular file before a single-source rename".to_owned());
    }
    let original_manifest = fs::read_to_string(&manifest)
        .map_err(|error| format!("cannot read project manifest {}: {error}", manifest.display()))?;
    if !matches!(original_manifest.lines().next(), Some("UC-PROJECT 1" | "UC-PROJECT 2" | "UC-PROJECT 6")) {
        return Err("single-source rename supports only UC-PROJECT 1, 2 or 6 manifests".to_owned());
    }
    let updated_manifest = rewrite_single_source_manifest(&original_manifest, from_path, to_path)?;
    let original_fingerprint = content_fingerprint(original_manifest.as_bytes());
    let backup = unique_unused_source_path(&root)?;
    let replacement = write_unique_source_temp(&root, updated_manifest.as_bytes())?;
    if let Err(error) = fs::set_permissions(&replacement, manifest_metadata.permissions()) {
        let _ = fs::remove_file(&replacement);
        return Err(format!("cannot preserve project manifest permissions: {error}"));
    }

    let mut transaction = SourceRenameTransaction {
        old_path: old_absolute.clone(),
        new_path: new_absolute.clone(),
        source_moved: false,
        updates: vec![StagedSourceUpdate {
            relative_path: "uc.project".to_owned(),
            report_as_updated_source: false,
            path: manifest.clone(),
            replacement: replacement.clone(),
            backup: backup.clone(),
            original_fingerprint,
            original_staged: false,
            replacement_installed: false,
            replacement_fingerprint: content_fingerprint(updated_manifest.as_bytes()),
        }],
    };

    if let Err(error) = rename_file_no_replace(&manifest, &backup) {
        let failure = format!("cannot stage project manifest {}: {error}", manifest.display());
        return match transaction.rollback() {
            Ok(()) => Err(failure),
            Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
        };
    }
    transaction.updates[0].original_staged = true;
    let original_matches = fs::read(&backup)
        .map(|contents| content_fingerprint(&contents) == original_fingerprint)
        .unwrap_or(false);
    if !original_matches {
        let failure = "project manifest changed while source rename was being staged".to_owned();
        return match transaction.rollback() {
            Ok(()) => Err(failure),
            Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
        };
    }
    if let Err(error) = rename_file_no_replace(&replacement, &manifest) {
        let failure = format!("cannot install updated project manifest {}: {error}", manifest.display());
        return match transaction.rollback() {
            Ok(()) => Err(failure),
            Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
        };
    }
    transaction.updates[0].replacement_installed = true;
    if let Err(error) = rename_file_no_replace(&old_absolute, &new_absolute) {
        let failure = format!("cannot create the destination without replacing another file: {error}");
        return match transaction.rollback() {
            Ok(()) => Err(failure),
            Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
        };
    }
    transaction.source_moved = true;
    Ok(transaction)
}

fn rename_source_file_on_disk(
    root: &Path,
    source_root: &str,
    from_path: &str,
    to_path: &str,
    included_sources: &[String],
    excluded_paths: &[String],
) -> Result<SourceRenameTransaction, String> {
    let root = fs::canonicalize(root).map_err(|error| format!("cannot resolve workspace: {error}"))?;
    let source_root = normalized_project_source_path(source_root, "source root")?;
    let from = normalized_project_source_path(from_path, "source path")?;
    let to = normalized_project_source_path(to_path, "destination path")?;
    if from == to {
        return Err("source path is unchanged".to_owned());
    }
    if !from.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
        || !to.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
    {
        return Err("source paths must use the .uc extension".to_owned());
    }
    if to_path.contains('"') {
        return Err("destination path cannot contain a quote because UC import paths use string literals".to_owned());
    }
    if !from.starts_with(&source_root) || from == source_root || !to.starts_with(&source_root) || to == source_root {
        return Err(format!("source rename must stay beneath project source root '{}'", source_root.display()));
    }
    if !included_sources.iter().any(|path| path == from_path) {
        return Err("only included UC source files can be renamed".to_owned());
    }
    if excluded_paths.iter().any(|path| path == to_path || path.eq_ignore_ascii_case(to_path)) {
        return Err(format!("destination '{to_path}' is excluded by the project manifest"));
    }
    if included_sources.iter().any(|path| path != from_path && path.eq_ignore_ascii_case(to_path)) {
        return Err(format!("another UC source already uses destination '{to_path}'"));
    }

    validate_regular_source_parent(&root, &from)?;
    let old_absolute = resolve_source(&root, from_path)?;
    let new_absolute = root.join(&to);
    let destination_parent = to.parent().ok_or("destination source path must have a parent directory")?;
    if destination_parent == Path::new("") {
        return Err("destination source path must have a parent directory".to_owned());
    }
    let mut current = root.clone();
    for component in destination_parent.components() {
        let Component::Normal(name) = component else {
            return Err("destination directory contains an invalid component".to_owned());
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("cannot inspect destination directory {}: {error}", current.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!("destination is not a regular directory: {}", current.display()));
        }
    }
    let canonical_parent = fs::canonicalize(&current)
        .map_err(|error| format!("cannot resolve destination directory {}: {error}", current.display()))?;
    if !canonical_parent.starts_with(&root) {
        return Err("source destination escapes the selected workspace".to_owned());
    }
    match fs::symlink_metadata(&new_absolute) {
        Ok(_) => return Err(format!("source destination already exists: {}", new_absolute.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot inspect source destination {}: {error}", new_absolute.display())),
    }

    let mut replacements = BTreeMap::<String, (String, u64)>::new();
    for source_path in included_sources {
        let relative = normalized_project_source_path(source_path, "included source path")?;
        validate_regular_source_parent(&root, &relative)?;
        let absolute = resolve_source(&root, source_path)?;
        let metadata = fs::metadata(&absolute)
            .map_err(|error| format!("cannot inspect source {}: {error}", absolute.display()))?;
        if metadata.len() > MAX_SOURCE_BYTES {
            return Err(format!("source file {source_path} exceeds the 10 MiB editor limit"));
        }
        let original = fs::read_to_string(&absolute)
            .map_err(|error| format!("cannot read source {} as UTF-8: {error}", absolute.display()))?;
        let (tokens, lex_diagnostics) = uc_core::lexer::lex(&original);
        if !lex_diagnostics.is_empty() {
            return Err(format!("cannot safely update imports: source {source_path} has lexer errors"));
        }
        let (program, parse_diagnostics) = uc_core::parser::parse(&tokens);
        if !parse_diagnostics.is_empty() {
            return Err(format!("cannot safely update imports: source {source_path} has syntax errors"));
        }
        let mut spans = program.imports.into_iter()
            .filter(|import| import.path == from_path)
            .map(|import| import.span)
            .collect::<Vec<_>>();
        if spans.is_empty() {
            continue;
        }
        spans.sort_by_key(|span| std::cmp::Reverse(span.start.offset));
        let mut updated = original.clone();
        for span in spans {
            let start = span.start.offset;
            let end = span.end.offset;
            if start >= end || end > updated.len() || !updated.is_char_boundary(start) || !updated.is_char_boundary(end) {
                return Err(format!("UC parser returned an invalid import span in {source_path}"));
            }
            updated.replace_range(start..end, &format!("\"{to_path}\""));
        }
        replacements.insert(source_path.clone(), (updated, content_fingerprint(original.as_bytes())));
    }

    let mut transaction = SourceRenameTransaction {
        old_path: old_absolute.clone(),
        new_path: new_absolute.clone(),
        source_moved: false,
        updates: Vec::new(),
    };
    for (relative_path, (updated, original_fingerprint)) in replacements {
        let path = root.join(&relative_path);
        let parent = path.parent().ok_or("source file must have a parent directory")?;
        let backup = match unique_unused_source_path(parent) {
            Ok(path) => path,
            Err(error) => {
                let _ = transaction.rollback();
                return Err(error);
            }
        };
        let replacement = match write_unique_source_temp(parent, updated.as_bytes()) {
            Ok(path) => path,
            Err(error) => {
                let _ = transaction.rollback();
                return Err(error);
            }
        };
        transaction.updates.push(StagedSourceUpdate {
            relative_path,
            report_as_updated_source: true,
            path,
            replacement,
            backup,
            original_fingerprint,
            original_staged: false,
            replacement_installed: false,
            replacement_fingerprint: content_fingerprint(updated.as_bytes()),
        });
    }

    for index in 0..transaction.updates.len() {
        let replacement = transaction.updates[index].replacement.clone();
        let path = transaction.updates[index].path.clone();
        let backup = transaction.updates[index].backup.clone();
        if let Err(error) = rename_file_no_replace(&path, &backup) {
            let failure = format!("cannot stage the original source {} for replacement: {error}", path.display());
            return match transaction.rollback() {
                Ok(()) => Err(failure),
                Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
            };
        }
        transaction.updates[index].original_staged = true;
        let original_matches = fs::read(&backup)
            .map(|contents| content_fingerprint(&contents) == transaction.updates[index].original_fingerprint)
            .unwrap_or(false);
        if !original_matches {
            let failure = format!("source {} changed while imports were being staged", path.display());
            return match transaction.rollback() {
                Ok(()) => Err(failure),
                Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
            };
        }
        if let Err(error) = rename_file_no_replace(&replacement, &path) {
            let failure = format!("cannot install updated imports in {}: {error}", path.display());
            return match transaction.rollback() {
                Ok(()) => Err(failure),
                Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
            };
        }
        transaction.updates[index].replacement_installed = true;
    }
    if let Err(error) = rename_file_no_replace(&old_absolute, &new_absolute) {
        let failure = format!("cannot create the destination without replacing another file: {error}");
        return match transaction.rollback() {
            Ok(()) => Err(failure),
            Err(rollback) => Err(format!("{failure}; rollback failed: {rollback}")),
        };
    }
    transaction.source_moved = true;
    Ok(transaction)
}

fn delete_source_file_on_disk(
    root: &Path,
    source_root: &str,
    source_path: &str,
    included_sources: &[String],
    excluded_paths: &[String],
) -> Result<SourceDeleteTransaction, String> {
    let root = fs::canonicalize(root).map_err(|error| format!("cannot resolve workspace: {error}"))?;
    let source_root = normalized_project_source_path(source_root, "source root")?;
    let source = normalized_project_source_path(source_path, "source path")?;
    if !source.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
        return Err("source path must use the .uc extension".to_owned());
    }
    if !source.starts_with(&source_root) || source == source_root {
        return Err(format!("source deletion must stay beneath project source root '{}'", source_root.display()));
    }
    if excluded_paths.iter().any(|path| path == source_path || path.eq_ignore_ascii_case(source_path)) {
        return Err(format!("cannot delete '{source_path}': the source is excluded by the project manifest"));
    }
    if !included_sources.iter().any(|path| path == source_path) {
        return Err("only included UC source files can be deleted".to_owned());
    }

    validate_regular_source_parent(&root, &source)?;
    let absolute = resolve_source(&root, source_path)?;
    let metadata = fs::metadata(&absolute)
        .map_err(|error| format!("cannot inspect source {} before deletion: {error}", absolute.display()))?;
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(format!("source {source_path} exceeds the 10 MiB editor limit"));
    }
    let original = fs::read(&absolute)
        .map_err(|error| format!("cannot read source {} before deletion: {error}", absolute.display()))?;
    let fingerprint = content_fingerprint(&original);

    for included_path in included_sources {
        if included_path == source_path {
            continue;
        }
        let relative = normalized_project_source_path(included_path, "included source path")?;
        validate_regular_source_parent(&root, &relative)?;
        let path = resolve_source(&root, included_path)?;
        let metadata = fs::metadata(&path)
            .map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
        if metadata.len() > MAX_SOURCE_BYTES {
            return Err(format!("source {included_path} exceeds the 10 MiB editor limit"));
        }
        let contents = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read source {} as UTF-8: {error}", path.display()))?;
        let (tokens, lex_diagnostics) = uc_core::lexer::lex(&contents);
        if !lex_diagnostics.is_empty() {
            return Err(format!("cannot safely delete source: {included_path} has lexer errors"));
        }
        let (program, parse_diagnostics) = uc_core::parser::parse(&tokens);
        if !parse_diagnostics.is_empty() {
            return Err(format!("cannot safely delete source: {included_path} has syntax errors"));
        }
        if program.imports.iter().any(|import| import.path == source_path) {
            return Err(format!("cannot delete '{source_path}': included source '{included_path}' imports it"));
        }
    }

    let parent = absolute.parent().ok_or("source file must have a parent directory")?;
    let backup = unique_unused_source_path(parent)?;
    rename_file_no_replace(&absolute, &backup)
        .map_err(|error| format!("cannot stage source {} for deletion: {error}", absolute.display()))?;
    match fs::read(&backup) {
        Ok(contents) if content_fingerprint(&contents) == fingerprint => {}
        Ok(_) => {
            return match rename_file_no_replace(&backup, &absolute) {
                Ok(()) => Err(format!("source {} changed while deletion was being staged", absolute.display())),
                Err(rollback) => Err(format!("source {} changed while deletion was staged; restoring it failed: {rollback}; staged source remains at {}", absolute.display(), backup.display())),
            };
        }
        Err(error) => {
            return match rename_file_no_replace(&backup, &absolute) {
                Ok(()) => Err(format!("cannot verify staged source {}: {error}", absolute.display())),
                Err(rollback) => Err(format!("cannot verify staged source {}: {error}; restoring it failed: {rollback}; staged source remains at {}", absolute.display(), backup.display())),
            };
        }
    }
    Ok(SourceDeleteTransaction { original_path: absolute, backup_path: backup, fingerprint, staged: true })
}

fn discover_sources(root: &Path) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    walk_sources(root, root, &mut found, 0).map_err(|error| format!("cannot list workspace sources: {error}"))?;
    found.sort();
    Ok(found)
}

struct SourceDeleteTransaction {
    original_path: PathBuf,
    backup_path: PathBuf,
    fingerprint: u64,
    staged: bool,
}

impl SourceDeleteTransaction {
    fn rollback(&mut self) -> Result<(), String> {
        if !self.staged {
            return Ok(());
        }
        match fs::symlink_metadata(&self.backup_path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(format!("staged source backup is no longer a regular file; preserving it at {}", self.backup_path.display()));
            }
            Ok(_) => {}
            Err(error) => return Err(format!("cannot inspect staged source backup {}: {error}", self.backup_path.display())),
        }
        rename_file_no_replace(&self.backup_path, &self.original_path)
            .map_err(|error| format!("cannot restore {} from {}: {error}", self.original_path.display(), self.backup_path.display()))?;
        self.staged = false;
        Ok(())
    }

    fn finalize(self) -> Vec<String> {
        if !self.staged {
            return Vec::new();
        }
        match fs::symlink_metadata(&self.backup_path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return vec![format!("staged source is no longer a regular file; preserving it at {}", self.backup_path.display())];
            }
            Ok(_) => {}
            Err(error) => return vec![format!("cannot inspect staged source {} after deletion: {error}", self.backup_path.display())],
        }
        match fs::read(&self.backup_path) {
            Ok(contents) if content_fingerprint(&contents) == self.fingerprint => {}
            Ok(_) => return vec![format!("staged source changed after deletion began; preserving it at {}", self.backup_path.display())],
            Err(error) => return vec![format!("cannot verify staged source {} after deletion: {error}", self.backup_path.display())],
        }
        fs::remove_file(&self.backup_path)
            .err()
            .map(|error| vec![format!("deleted source backup {} remains: {error}", self.backup_path.display())])
            .unwrap_or_default()
    }
}

fn walk_sources(root: &Path, current: &Path, found: &mut Vec<String>, depth: usize) -> std::io::Result<()> {
    if depth > 64 {
        return Ok(());
    }
    let mut entries = fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            if matches!(entry.file_name().to_str(), Some(".git" | "target" | "build" | "node_modules" | ".uc-generated")) {
                continue;
            }
            walk_sources(root, &path, found, depth + 1)?;
        } else if metadata.is_file() && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
            if let Ok(relative) = path.strip_prefix(root) {
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(local_chat::Chat::default())
        .manage(StudioState::default())
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.state::<local_chat::Chat>().cancel(None);
                window.state::<StudioState>().debugger.cancel(None);
            }
        })
        // Sync commands can perform disk, compiler, or Git work; keep them off the WebView main thread.
        .invoke_handler(tauri::generate_handler![
            local_chat::review_chat,
            local_chat::stop_chat,
            local_chat::send_chat,
            toolchains::find_toolchains,
            toolchains::check_tool_version,
            native::validate_generated,
            native::begin_validation,
            native::cancel_validation,
            get_last_workspace,
            append_studio_logs,
            read_studio_logs,
            git_status,
            git_initialize_repository,
            git_diff,
            git_blame,
            git_stage_file,
            git_commit,
            git_branches,
            git_create_and_switch_branch,
            git_switch_branch,
            git_merge_branch_fast_forward,
            git_delete_merged_branch,
            git_tags,
            git_create_annotated_tag,
            git_stashes,
            git_create_stash,
            git_apply_stash,
            git_drop_stash,
            git_history,
            get_workspace_session,
            save_open_files,
            save_recovery_snapshot,
            get_recovery_snapshot,
            open_project,
            inspect_native_project,
            create_project,
            read_source,
            search_project_sources,
            validate_source,
            source_graph,
            model_constructors,
            discover_tests,
            direct::review_direct,
            direct::run_direct,
            direct::debug_direct,
            direct::debugger::control_direct,
            direct::debugger::watch_direct,
            direct::cancel_direct,
            native::begin_test,
            native::cancel_test,
            native::run_test,
            native::run_test_batch,
            debug::reserve_debug,
            debug::launch_debug,
            debug::send_debug,
            debug::stop_debug,
            format_source,
            complete_source,
            inspect_source,
            generated_definition,
            generated_statement,
            save_sources,
            local_source_history,
            read_local_source_history_version,
            create_source_file,
            rename_source_file,
            delete_source_file,
            preview_project,
            poll_output_changes,
            source_revisions,
            save_source_copy,
            build_project,
            reverse_project,
            framework_project,
            lint_plugin,
            export_project_file,
            agent_preview_proposal,
            agent_apply_proposal,
            agent_undo_last_apply,
            agent_audit_history,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run UC Studio");
}

#[cfg(test)]
mod tests {
    #[test]
    fn model_declarations_require_a_project_root_declaration_file() {
        assert!(super::validate_export_filename("models.next.d.ts", "typescript-models").is_ok());
        for path in ["models.ts", "../models.d.ts", ".d.ts", "NUL.d.ts", "other/file.d.ts"] {
            assert!(super::validate_export_filename(path, "typescript-models").is_err());
        }
    }

    #[test]
    fn recovered_copy_never_replaces_existing_files() {
        let root = std::env::temp_dir().join(format!("uc-copy-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("copy.uc");
        super::write_source_copy(&path, "// 🌿\r\n").unwrap();
        assert!(super::write_source_copy(&path, "replacement").is_err());
        assert!(super::write_source_copy(&root.join("other.txt"), "bad").is_err());
        assert!(super::write_source_copy(&root.join("big.uc"), &"x".repeat(10 * 1024 * 1024 + 1)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "// 🌿\r\n");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    fn test_compiler() -> std::path::PathBuf {
        let compiler = std::env::var_os("UC_TEST_COMPILER").map(std::path::PathBuf::from)
            .unwrap_or_else(|| workspace_root().unwrap().join("target").join("debug")
                .join(compiler_executable_name(std::env::consts::EXE_EXTENSION)));
        assert!(compiler.is_absolute() && compiler.is_file(),
            "Build the UC compiler or set UC_TEST_COMPILER to its absolute path: {}", compiler.display());
        compiler
    }

    #[test]
    fn save_preserves_external_edits_and_rechecks_after_merge() {
        use super::source_save::{save, Edit, Outcome::{Conflict, Saved}};
        let parent = std::env::temp_dir();
        let dir = parent.join(format!("uc-save-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let root = fs::canonicalize(&dir).unwrap();
        let path = root.join("main.uc");
        fs::write(&path, "external").unwrap();
        let edit = |base: &str, text: &str| Edit { path: "main.uc".into(), expected: base.into(), contents: text.into() };
        let attempt = |base, text| save(&root, &[edit(base, text)], |_, _| panic!("unexpected history"));
        assert_eq!(attempt("base", "mine").unwrap(), Conflict { path: "main.uc".into(), disk: "external".into() });
        assert_eq!(fs::read(&path).unwrap(), b"external");
        fs::write(&path, "changed again").unwrap();
        assert_eq!(attempt("external", "merged").unwrap(), Conflict { path: "main.uc".into(), disk: "changed again".into() });
        assert_eq!(attempt("base", "changed again").unwrap(), Saved(vec![]));
        save(&root, &[edit("changed again", "ok")], |_, old| {
            assert_eq!(old, b"changed again");
            None
        }).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"ok");
        fs::remove_file(&path).unwrap();
        assert!(attempt("ok", "replacement").is_err());
        assert!(!path.exists());
        fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn format_edits_use_editor_offsets_after_unicode() {
        let text = "fn main(){print(\"🌱\");}";
        let edits = super::format_source(text.into()).unwrap();
        assert_eq!(edits.last().unwrap()["from"], text.encode_utf16().count());
        assert_eq!(edits.last().unwrap()["insert"], "\n");
        assert!(super::format_source("fn main() {}".to_owned() + "\n").unwrap().is_empty());
    }

    #[test]
    fn type_hints_follow_selected_target_across_imports_and_split_modes() {
        let units = [
            super::SourceUnit {path:"lib.uc".into(), source:
                "@target(python) export fn get() -> Int { return 1; } @target(rust) export fn get() -> Bool { return true; }".into()},
            super::SourceUnit {path:"main.uc".into(), source:
                "import \"lib.uc\";\nfn main() { let x = get(); print(x); }".into()},
        ];
        for split in ["single", "function"] {
            let result = super::compile_live_sources(&mut Default::default(), std::path::Path::new("."), &units,
                vec![super::Target::Python, super::Target::Rust], None, split, None, Some("main.uc"), None);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            assert!(result.outputs.is_empty());
            assert_eq!(result.hints["python"][0], serde_json::json!({"line":1,"character":17,"type":"Int"}));
            assert_eq!(result.hints["rust"][0]["type"], "Bool");
            assert_eq!(result.semantic_tokens["python"], result.semantic_tokens["rust"]);
            assert_eq!(&result.semantic_tokens["python"][..15],
                &[1,3,4,0,1, 0,13,1,2,3, 0,4,3,0,0]);
        }
    }

    #[test]
    fn cursor_maps_nested_call_inside_second_source_to_selected_target_only() {
        let sources = [
            super::SourceUnit { path:"src/main.uc".into(), source:"import \"src/lib.uc\"; fn main() { run(); }".into() },
            super::SourceUnit { path:"src/lib.uc".into(), source:"export fn run() {\r\n if (true) { print(\"🌱\"); print(\"second\"); }\r\n}".into() },
        ];
        let targets = vec![super::Target::Python, super::Target::JavaScript, super::Target::Rust];
        let paths = serde_json::json!({"python":"out/py", "javascript":"out/js", "rust":"out/rs"});
        for split in ["function", "single"] {
            for target in &targets {
                let cursor = super::PreviewCursor {target:target.name().into(), line:1,
                    character:" if (true) { print(\"🌱\"); print(\"sec".encode_utf16().count()};
                let result = super::compile_live_sources(&mut Default::default(), std::path::Path::new("."), &sources, targets.clone(), None, split,
                    Some(&paths), Some("src/lib.uc"), Some(&cursor));
                let hit = result.destination.expect("cursor in second statement");
                let output = result.outputs.iter().find(|f| f["path"] == hit["path"]).unwrap();
                assert_eq!(output["target"], target.name());
                let text = output["contents"].as_str().unwrap();
                assert!(text.lines().nth(hit["line"].as_u64().unwrap() as usize - 1).unwrap().contains("second"));
                assert_eq!(hit["hash"], super::recovery_content_hash(text.as_bytes()));
            }
        }
    }

    #[test]
    fn preview_statement_checks_output_identity_before_mapping_the_line() {
        let sources = [super::SourceUnit { path: "src/source.uc".into(),
            source: "fn main() {\n  print(\"Hello from UC xD\");\n}".into() }];
        for target in [super::Target::Python, super::Target::JavaScript, super::Target::Rust] {
            for split in [true, false] {
                let output = uc_core::source_map::compile(&sources, target, split).unwrap();
                let (name, text) = output.files().iter().find(|(_, text)| text.contains("Hello from UC xD")).unwrap();
                let base = if split { "build/sub" } else { "build/custom" };
                let path = if split { format!("{base}/{name}") } else { base.to_owned() };
                let line = text.lines().position(|row| row.contains("Hello from UC xD")).unwrap() + 1;
                let hash = super::recovery_content_hash(text.as_bytes());
                let lookup = |p: &str, n, h: &str| super::preview_statement(&output, &sources, base, split, p, n, h);
                let position = lookup(&path, line, &hash).unwrap().unwrap();
                assert_eq!(position["path"], "src/source.uc");
                assert_eq!(position["line"], 1);
                assert_eq!(position["character"], 2);
                assert_eq!(position["hash"], super::recovery_content_hash(sources[0].source.as_bytes()));
                assert!(lookup(&path, 1, &hash).unwrap().is_none());
                assert!(lookup(&path, line, "stale").is_err());
                assert!(lookup("other", line, &hash).is_err());
            }
        }
    }

    #[test]
    fn generated_locals_resolve_to_parameter_loop_and_shadowed_declaration_names() {
        let sources = [
            super::SourceUnit { path: "src/main.uc".into(), source:
                "import \"src/lib.uc\";\nfn main() { run(3); }".into() },
            super::SourceUnit { path: "src/lib.uc".into(), source: [
                "export fn run(input_value: Int) {",
                "  var /* 🌱 */ total = input_value;",
                "  if (true) {",
                "    let total = 2;",
                "    print(total);",
                "  } else {",
                "    for item in [1, 2] {",
                "      while (false) {",
                "        let nested = item;",
                "        print(nested);",
                "      }",
                "    }",
                "  }",
                "  total = 4;",
                "  print(total);",
                "}",
            ].join("\r\n") },
        ];
        for target in [super::Target::Python, super::Target::JavaScript, super::Target::Rust] {
            let result = uc_core::compile_sources(&sources, target);
            assert!(result.generated_source.is_some(), "{:?}", result.diagnostics);
            let generated = result.generated_source.unwrap();
            let ids = generated.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .filter(|s| s.starts_with("_uc_local_")).collect::<std::collections::BTreeSet<_>>();
            assert_eq!(ids.len(), 5);
            let mut locations = Vec::new();
            for id in ids {
                let loc = super::generated_location(&sources, false, target, id).unwrap();
                assert_eq!(loc["path"], "src/lib.uc");
                assert_eq!(super::generated_location(&sources, true, target, id).unwrap(), loc);
                assert!(super::generated_location(&sources, false, target, &format!("{id}_wrong")).is_none());
                let line = loc["line"].as_u64().unwrap() as usize;
                let text = sources[1].source.lines().nth(line).unwrap();
                let name = loc["name"].as_str().unwrap();
                let expected = text[..text.find(name).unwrap()].encode_utf16().count();
                assert_eq!(loc["character"], expected);
                locations.push((line, name.to_owned()));
            }
            locations.sort();
            assert_eq!(locations, vec![(0, "input_value".into()), (1, "total".into()),
                (3, "total".into()), (6, "item".into()), (8, "nested".into())]);
        }
    }

    #[test]
    fn generated_definition_resolves_target_and_utf16_across_sources() {
        let sources = [
            super::SourceUnit { path: "src/main.uc".into(), source:
                "import \"src/lib.uc\";\nfn main() { print(greet()); }".into() },
            super::SourceUnit { path: "src/lib.uc".into(), source:
                "@target(python)\n/* 🌱 */ export fn greet() -> Int { return 1; }\r\n@target(javascript)\nexport fn greet() -> Int { return 2; }\n@target(rust)\nexport fn greet() -> Int { return 3; }".into() },
        ];
        for (target, line, character) in [(super::Target::Python, 1, 16), (super::Target::JavaScript, 3, 7), (super::Target::Rust, 5, 7)] {
            let generated = uc_core::compile_sources(&sources, target).generated_source.unwrap();
            let id = generated.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .find(|token| token.starts_with("_uc_fn_") && token.ends_with("_greet")).unwrap();
            for split in [true, false] {
                let location = super::generated_location(&sources, split, target, id).unwrap();
                assert_eq!(location, serde_json::json!({"path":"src/lib.uc", "name":"greet", "line":line, "character":character}));
            }
            assert!(super::generated_location(&sources, false, target, "_uc_fn_0000000000000000_greet").is_none());
            assert!(super::generated_location(&sources, false, target, "_uc_print").is_none());
        }
    }

    #[test]
    fn live_preview_uses_unsaved_text_for_all_targets_and_stops_on_errors() {
        let paths = serde_json::json!({"python": "build/main.py", "javascript": "build/main.js"});
        let mut source = super::SourceUnit {
            path: "main.uc".into(), source: r#"fn main() { print("Hello from UC xD"); }"#.into(),
        };
        let mut cache = uc_core::ParseCache::default();
        let mut compile = |unit: &super::SourceUnit, split| super::compile_live_sources(
            &mut cache, std::path::Path::new("."), std::slice::from_ref(unit),
            vec![super::Target::Python, super::Target::JavaScript], None, split, Some(&paths), None, None,
        );
        let result = compile(&source, "single");
        assert_eq!(result.outputs.len(), 2);
        assert_eq!(result.outputs[0]["path"], "build/main.py");
        for output in result.outputs {
            assert!(output["contents"].as_str().unwrap().contains("Hello from UC xD"));
        }
        source.source = "fn main() { print(missing); }".into();
        let invalid = compile(&source, "single");
        assert!(!invalid.diagnostics.is_empty());
        assert!(invalid.outputs.is_empty());
        source.source = r#"fn main() { print("Hello from UC XD"); }"#.into();
        let repaired = compile(&source, "single");
        assert!(repaired.diagnostics.is_empty());
        assert_eq!(repaired.outputs.len(), 2);
        for output in repaired.outputs {
            assert!(output["contents"].as_str().unwrap().contains("Hello from UC XD"));
        }
    }

    #[test]
    fn live_split_preview_keeps_target_directory_and_function_contents() {
        let paths = serde_json::json!({"python": "build/python"});
        let source = super::SourceUnit {
            path: "main.uc".into(), source: r#"fn main() { print("Live split"); }"#.into(),
        };
        let result = super::compile_live_sources(&mut Default::default(), std::path::Path::new("."), &[source],
            vec![super::Target::Python], None, "function", Some(&paths), None, None);
        assert!(result.outputs.iter().all(|o| o["path"].as_str().unwrap().starts_with("build/python/")));
        assert!(result.outputs.iter().any(|o| o["contents"].as_str().unwrap().contains("Live split")));
        assert!(result.outputs.iter().any(|o| o["source"] == "main.uc" && o["symbol"].as_str().unwrap().starts_with("fn:main:")));
    }

    use super::{
        append_local_source_history_entry,
        append_studio_log_entries_to,
        ProjectMatcher, ProjectSearchOptions,
        ascii_case_insensitive_match_spans, bounded_search_snippet, compiler_executable_name,
        create_source_file_on_disk, is_error_diagnostic, lsp_document_uri, lsp_workspace_uri,
        delete_source_file_on_disk, rename_file_no_replace, rename_single_source_file_on_disk, rename_source_file_on_disk,
        parse_json_stream, read_application_state, read_lsp_message, require_included_source, save_last_workspace_state,
        read_studio_log_entries_from, redact_studio_log_secrets, rotated_studio_log_path,
        read_local_source_history_store_from_path, persist_local_source_history_store_to_path,
        project_init_arguments,
        LocalSourceHistoryEntry, LocalSourceHistoryStore, MAX_SOURCE_HISTORY_STORE_BYTES,
        MAX_SOURCE_HISTORY_TOTAL_VERSIONS, MAX_SOURCE_HISTORY_VERSIONS_PER_FILE,
        persist_recovery_snapshot_to_path, read_recovery_source_contents, recovery_content_hash,
        validate_recovery_snapshot_store, RecoveryBuffer, RecoverySnapshotStore, MAX_SOURCE_BYTES,
        git_status_for_workspace, parse_git_status_porcelain,
        save_workspace_session_state, source_diagnostics_json,
        sync_lsp_project, validate_session_files, workspace_root, write_lsp_message, LspClient,
        ProjectSourceContext, StudioLogEntry, WorkspaceFileRef,
    };
    use serde_json::json;
    use std::{collections::HashMap, fs, io::Cursor, path::Path, process::Command, time::{SystemTime, UNIX_EPOCH}};
    use uc_core::{
        SourceDiagnostic,
        diagnostic::{Diagnostic, Position, Span},
    };

    #[test]
    fn client_export_limits_names_and_reads() {
        for path in ["client.ts", "client.next.ts", "_api-2.ts"] {
            assert!(super::validate_export_filename(path, "api-client").is_ok());
        }
        for path in ["../client.ts", "a/b.ts", "a\\b.ts", "C:x.ts", "app.py", ".ts",
            "Nul.ts", "COM1.next.ts", ".hidden.ts", "client.d.ts", "-x.ts"] {
            assert!(super::validate_export_filename(path, "api-client").is_err(), "{path}");
        }
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-client-{}-{unique}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let file = root.join("client.ts");
        assert!(super::client_on_disk(&root).is_err());
        assert_eq!(super::client_on_disk(&file).unwrap(), None);
        fs::write(&file, "existing").unwrap();
        assert_eq!(super::client_on_disk(&file).unwrap().as_deref(), Some("existing"));
        fs::write(&file, vec![b'x'; super::CLIENT_LIMIT + 1]).unwrap();
        assert!(super::client_on_disk(&file).is_err());
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn schema_export_is_restricted_to_sql_in_the_project_root() {
        for name in ["uc_db.py", "uc_db_v2.py"] {
            assert!(super::validate_export_filename(name, "sqlite-python").is_ok());
        }
        for name in ["app.py", "sqlite3.py", "../uc_db.py", "uc_db.py.exe", "uc_db/x.py"] {
            assert!(super::validate_export_filename(name, "sqlite-python").is_err());
        }
        for name in ["schema.sql", "shop.v2.sql"] {
            assert!(super::validate_export_filename(name, "sqlite-schema").is_ok());
            assert!(super::validate_export_filename(name, "build").is_err());
        }
        for name in ["../schema.sql", ".sql", "schema.db", "CON.sql", "a/b.sql", "schema.sql.exe", "C:\\bad.sql"] {
            assert!(super::validate_export_filename(name, "sqlite-schema").is_err(), "{name}");
        }
    }

    #[test]
    fn openapi_export_only_accepts_spec_names() {
        for path in ["openapi.json", "next.openapi.json", "api.v2.openapi.json"] {
            assert!(super::validate_export_filename(path, "openapi").is_ok());
            assert!(super::validate_export_filename(path, "api-client").is_err());
        }
        for path in ["client.ts", "package.json", "settings.json", "../openapi.json",
            "x/next.openapi.json", "CON.openapi.json", ".openapi.json"] {
            assert!(super::validate_export_filename(path, "openapi").is_err(), "{path}");
        }
    }

    #[test]
    fn compiler_name_is_portable_across_windows_and_unix() {
        assert_eq!(compiler_executable_name("exe"), "uc.exe");
        assert_eq!(compiler_executable_name(""), "uc");
    }

    #[test]
    fn migration_requires_current_preview_and_separate_new_file() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let base = std::env::temp_dir().join(format!("uc-import-{}-{unique}", std::process::id()));
        fs::create_dir_all(base.join("src")).unwrap();
        let base = base.canonicalize().unwrap();
        let review = super::MigrationReview { id: 8, root: base.join("existing"), models: Some("model Item { id: Int }".into()), source: None };
        assert!(super::checked_import(None, 8, &base, false).is_err());
        assert!(super::checked_import(Some(&review), 7, &base, false).is_err());
        assert!(super::checked_import(Some(&review), 8, &review.root, false).is_err());
        assert!(super::checked_import(Some(&review), 8, &review.root.join("nested"), false).is_err());
        assert!(super::checked_import(Some(&review), 8, &base, true).is_err());
        let schema = super::checked_import(Some(&review), 8, &base, false).unwrap();
        super::write_import(&base, &schema, false).unwrap();
        assert!(super::write_import(&base, "replacement", false).is_err());
        assert_eq!(fs::read_to_string(base.join("src/models.uc")).unwrap(), schema);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn project_wizard_creates_catalogs_with_the_real_compiler() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let parent = std::env::temp_dir().join(format!("uc-studio-catalog-{}-{unique}", std::process::id()));
        fs::create_dir(&parent).unwrap();
        let compiler = test_compiler();
        for adapter in ["flask", "fastapi"] {
            let mut plain = Vec::new();
            super::append_web_template(&mut plain, Some(adapter), "python", "single", None).unwrap();
            assert_eq!(plain, ["--framework", adapter]);
            let mut args = project_init_arguments(adapter, "python", None, "single", Some("sources")).unwrap();
            let template = format!("{adapter}-catalog");
            super::append_web_template(&mut args, Some(&template), "python", "single", None).unwrap();
            let run = Command::new(&compiler).current_dir(&parent).args(&args).output().unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let root = parent.join(adapter);
            let config = fs::read_to_string(root.join("uc.project")).unwrap();
            assert!(config.contains(&format!("framework={adapter}\n")));
            assert!(root.join("sources/main.uc").is_file() && root.join("CATALOG.md").is_file());
            assert!(root.join("catalog_host.py").is_file() && !root.join("demo.db").exists());
            let build = Command::new(&compiler).current_dir(&root).args(["project", "build"]).output().unwrap();
            assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
            assert!(fs::read_to_string(root.join("uc_routes.py")).unwrap().contains("/api/products"));
        }
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn project_wizard_rejects_incompatible_catalog_choices() {
        for (name, target, split, extras) in [
            ("flask-catalog", "rust", "single", vec![]),
            ("fastapi-catalog", "python", "function", vec![]),
            ("flask-catalog", "python", "single", vec!["javascript".to_owned()]),
            ("other-catalog", "python", "single", vec![]),
        ] {
            let mut args = Vec::new();
            assert!(super::append_web_template(&mut args, Some(name), target, split, Some(&extras)).is_err());
            assert!(args.is_empty());
        }
    }

    #[test]
    fn project_wizard_options_create_multitarget_split_source_root_scaffold() {
        let additional_targets = vec!["javascript".to_owned()];
        let arguments = project_init_arguments(
            "wizard project",
            "python",
            Some(&additional_targets),
            "function",
            Some("sources"),
        ).unwrap();
        assert_eq!(
            arguments,
            vec![
                "project", "init", "wizard project", "--target", "python", "--split", "function",
                "--targets", "python,javascript", "--source-root", "sources",
            ],
        );

        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let parent = std::env::temp_dir().join(format!("uc-studio-project-wizard-{}-{unique}", std::process::id()));
        fs::create_dir_all(&parent).unwrap();
        let compiler = test_compiler();

        let initialized = Command::new(&compiler)
            .current_dir(&parent)
            .args(&arguments)
            .output()
            .unwrap();
        assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));

        let project_root = parent.join("wizard project");
        let manifest = fs::read_to_string(project_root.join("uc.project")).unwrap();
        assert!(manifest.starts_with("UC-PROJECT 5\n"), "{manifest}");
        assert!(manifest.contains("target=python\n"), "{manifest}");
        assert!(manifest.contains("targets=python,javascript\n"), "{manifest}");
        assert!(manifest.contains("sourceRoot=sources\n"), "{manifest}");
        assert!(manifest.contains("split=function\n"), "{manifest}");
        assert!(project_root.join("sources/main.uc").is_file());

        let metadata = Command::new(&compiler)
            .current_dir(&project_root)
            .args(["project", "sources", "uc.project", "--json"])
            .output()
            .unwrap();
        assert!(metadata.status.success(), "{}", String::from_utf8_lossy(&metadata.stderr));
        let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
        assert_eq!(metadata["target"], "python");
        assert_eq!(metadata["targets"], json!(["python", "javascript"]));
        assert_eq!(metadata["sourceRoot"], "sources");
        assert_eq!(metadata["split"], "function");

        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn project_wizard_rejects_invalid_target_split_and_source_root_options() {
        let duplicate_targets = vec!["python".to_owned()];
        assert!(project_init_arguments(
            "demo", "python", Some(&duplicate_targets), "single", None,
        ).unwrap_err().contains("selected more than once"));
        assert!(project_init_arguments(
            "demo", "wasm", None, "single", None,
        ).unwrap_err().contains("target must be python, javascript, or rust"));
        assert!(project_init_arguments(
            "demo", "python", None, "package", None,
        ).unwrap_err().contains("split mode must be single or function"));
        assert!(project_init_arguments(
            "demo", "python", None, "single", Some("  "),
        ).unwrap_err().contains("source folder must be a non-empty"));
    }

    #[test]
    fn local_source_history_store_round_trips_and_rejects_foreign_or_unsafe_entries() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-source-history-{}-{unique}", std::process::id()));
        let root = directory.join("project");
        fs::create_dir_all(&root).unwrap();
        let path = directory.join("history.json");
        let store = LocalSourceHistoryStore {
            schema_version: 1,
            workspace_root: root.to_string_lossy().into_owned(),
            entries: vec![LocalSourceHistoryEntry {
                id: "version-1".to_owned(),
                path: "src/main.uc".to_owned(),
                saved_at_unix_ms: 1234,
                contents: "fn main() { print(1); }\n".to_owned(),
            }],
        };

        let serialized = serde_json::to_vec(&store).unwrap();
        persist_local_source_history_store_to_path(&path, &serialized).unwrap();
        let restored = read_local_source_history_store_from_path(&path, &root).unwrap();
        assert_eq!(restored.schema_version, 1);
        assert_eq!(restored.workspace_root, root.to_string_lossy());
        assert_eq!(restored.entries.len(), 1);
        assert_eq!(restored.entries[0].id, "version-1");
        assert_eq!(restored.entries[0].contents, "fn main() { print(1); }\n");

        let foreign = LocalSourceHistoryStore {
            workspace_root: "another-project".to_owned(),
            ..store
        };
        fs::write(&path, serde_json::to_vec(&foreign).unwrap()).unwrap();
        assert!(read_local_source_history_store_from_path(&path, &root)
            .unwrap_err()
            .contains("workspace key does not match"));

        let unsafe_entry = LocalSourceHistoryStore {
            schema_version: 1,
            workspace_root: root.to_string_lossy().into_owned(),
            entries: vec![LocalSourceHistoryEntry {
                id: "unsafe-path".to_owned(),
                path: "../outside.uc".to_owned(),
                saved_at_unix_ms: 1234,
                contents: "fn main() {}\n".to_owned(),
            }],
        };
        fs::write(&path, serde_json::to_vec(&unsafe_entry).unwrap()).unwrap();
        assert!(read_local_source_history_store_from_path(&path, &root).is_err());
        assert!(persist_local_source_history_store_to_path(&path, &vec![b'x'; MAX_SOURCE_HISTORY_STORE_BYTES + 1]).is_err());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn local_source_history_prunes_to_per_file_and_workspace_limits() {
        let mut per_file = LocalSourceHistoryStore {
            schema_version: 1,
            workspace_root: "project".to_owned(),
            entries: Vec::new(),
        };
        for index in 0..=MAX_SOURCE_HISTORY_VERSIONS_PER_FILE {
            append_local_source_history_entry(&mut per_file, LocalSourceHistoryEntry {
                id: format!("same-file-{index}"),
                path: "src/main.uc".to_owned(),
                saved_at_unix_ms: index as u64,
                contents: format!("version-{index}"),
            });
        }
        assert_eq!(per_file.entries.len(), MAX_SOURCE_HISTORY_VERSIONS_PER_FILE);
        assert_eq!(per_file.entries.first().unwrap().contents, "version-1");
        assert_eq!(per_file.entries.last().unwrap().contents, format!("version-{MAX_SOURCE_HISTORY_VERSIONS_PER_FILE}"));

        let mut workspace = LocalSourceHistoryStore {
            schema_version: 1,
            workspace_root: "project".to_owned(),
            entries: Vec::new(),
        };
        for index in 0..=MAX_SOURCE_HISTORY_TOTAL_VERSIONS {
            append_local_source_history_entry(&mut workspace, LocalSourceHistoryEntry {
                id: format!("workspace-{index}"),
                path: format!("src/file-{index}.uc"),
                saved_at_unix_ms: index as u64,
                contents: format!("file-{index}"),
            });
        }
        assert_eq!(workspace.entries.len(), MAX_SOURCE_HISTORY_TOTAL_VERSIONS);
        assert_eq!(workspace.entries.first().unwrap().path, "src/file-1.uc");
        assert_eq!(workspace.entries.last().unwrap().path, format!("src/file-{MAX_SOURCE_HISTORY_TOTAL_VERSIONS}.uc"));
    }

    #[test]
    fn studio_log_entries_are_redacted_and_written_as_jsonl() {
        assert_eq!(
            redact_studio_log_secrets("api_key=abc password: \"p a s s\" Bearer token-123"),
            "api_key=[REDACTED] password: [REDACTED] Bearer [REDACTED]",
        );

        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-logs-{}-{unique}", std::process::id()));
        let entries = [StudioLogEntry {
            timestamp: 1234,
            channel: "generation".to_owned(),
            severity: "error".to_owned(),
            message: "build failed: access_token=should-not-be-saved".to_owned(),
        }];

        append_studio_log_entries_to(&directory, &entries, 4096, 3).unwrap();
        let path = directory.join("uc-studio.jsonl");
        let contents = fs::read_to_string(&path).unwrap();
        let record: serde_json::Value = serde_json::from_str(contents.trim()).unwrap();
        assert_eq!(record["timestamp"], 1234);
        assert_eq!(record["channel"], "generation");
        assert_eq!(record["severity"], "error");
        assert_eq!(record["message"], "build failed: access_token=[REDACTED]");
        assert!(!contents.contains("should-not-be-saved"));

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn studio_log_rotation_keeps_only_the_configured_number_of_bounded_files() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-log-rotation-{}-{unique}", std::process::id()));
        let entries = (0..8).map(|index| StudioLogEntry {
            timestamp: index,
            channel: "studio".to_owned(),
            severity: "info".to_owned(),
            message: format!("entry-{index:02}-{}", "x".repeat(45)),
        }).collect::<Vec<_>>();

        append_studio_log_entries_to(&directory, &entries, 240, 2).unwrap();
        let current = directory.join("uc-studio.jsonl");
        let first_backup = rotated_studio_log_path(&current, 1);
        let second_backup = rotated_studio_log_path(&current, 2);
        let third_backup = rotated_studio_log_path(&current, 3);
        for path in [&current, &first_backup, &second_backup] {
            assert!(path.is_file(), "expected rotated log at {}", path.display());
            assert!(fs::metadata(path).unwrap().len() <= 240);
        }
        assert!(!third_backup.exists());
        let current_text = fs::read_to_string(current).unwrap();
        assert!(current_text.contains("entry-07"));
        assert!(!current_text.contains("entry-00"));
        let history = read_studio_log_entries_from(&directory, 3).unwrap();
        assert_eq!(history.iter().map(|entry| entry.timestamp).collect::<Vec<_>>(), vec![5, 6, 7]);
        assert!(read_studio_log_entries_from(&directory, 0).unwrap().is_empty());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn git_status_parser_handles_nul_separated_paths_renames_and_row_limits() {
        let bytes = b" M src/main.uc\0?? notes draft.txt\0R  build/new.py\0build/old.py\0";
        let (changes, count, truncated) = parse_git_status_porcelain(bytes, Some("build"), 2).unwrap();
        assert_eq!(count, 3);
        assert!(truncated);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].path, "src/main.uc");
        assert_eq!(changes[0].state, "modified");
        assert_eq!(changes[0].category, "uc");
        assert_eq!(changes[1].path, "notes draft.txt");
        assert_eq!(changes[1].state, "untracked");
        assert_eq!(changes[1].category, "native");

        let (all_changes, all_count, all_truncated) = parse_git_status_porcelain(bytes, Some("build"), 8).unwrap();
        assert_eq!(all_count, 3);
        assert!(!all_truncated);
        assert_eq!(all_changes[2].path, "build/new.py");
        assert_eq!(all_changes[2].previous_path.as_deref(), Some("build/old.py"));
        assert_eq!(all_changes[2].state, "renamed");
        assert_eq!(all_changes[2].category, "generated");
        assert!(parse_git_status_porcelain(b" M path-without-nul", None, 10).is_ok());
        assert!(parse_git_status_porcelain(b"bad", None, 10).is_err());
    }

    #[test]
    fn git_status_is_read_only_and_categorizes_workspace_changes() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-studio-git-status-{}-{unique}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(
            root.join("uc.project"),
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
        ).unwrap();
        fs::write(root.join("src/main.uc"), "fn main() {}\n").unwrap();
        fs::write(root.join("build/main.py"), "print('initial')\n").unwrap();

        let initialize = Command::new("git").current_dir(&root).args(["init", "--quiet"]).output().unwrap();
        assert!(initialize.status.success(), "git init failed: {}", String::from_utf8_lossy(&initialize.stderr));
        for args in [
            vec!["add", "uc.project", "src/main.uc", "build/main.py"],
            vec!["-c", "user.name=UC Test", "-c", "user.email=uc-test@example.invalid", "commit", "--quiet", "-m", "initial"],
        ] {
            let output = Command::new("git").current_dir(&root).args(args).output().unwrap();
            assert!(output.status.success(), "git fixture command failed: {}", String::from_utf8_lossy(&output.stderr));
        }

        fs::write(root.join("src/main.uc"), "fn main() { print(1); }\n").unwrap();
        fs::write(root.join("build/main.py"), "print('changed')\n").unwrap();
        fs::write(root.join(".gitignore"), "build/\n").unwrap();
        fs::write(root.join("notes.txt"), "untracked\n").unwrap();
        let index_before = fs::read(root.join(".git/index")).unwrap();
        let snapshot = git_status_for_workspace(&root).unwrap();
        assert!(snapshot.change_count >= 4);
        assert!(!snapshot.truncated);
        assert!(snapshot.changes.iter().any(|change| change.path == "src/main.uc" && change.category == "uc"));
        assert!(snapshot.changes.iter().any(|change| change.path == "build/main.py" && change.category == "generated"));
        assert!(snapshot.changes.iter().any(|change| change.path == ".gitignore" && change.category == "config"));
        assert!(snapshot.changes.iter().any(|change| change.path == "notes.txt" && change.category == "native"));
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), "fn main() { print(1); }\n");
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), index_before);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn plan_json_stream_keeps_diagnostics_and_plan_separate() {
        let values = parse_json_stream(
            "[{\"severity\":\"warning\",\"message\":\"careful\"}]\n{\"outputs\":[{\"path\":\"build/main.py\"}]}\n",
        );
        assert_eq!(values.len(), 2);
        assert_eq!(values[0][0]["severity"], "warning");
        assert_eq!(values[1]["outputs"][0]["path"], "build/main.py");
        assert!(!is_error_diagnostic(&values[0][0]));
        assert!(is_error_diagnostic(&json!({"severity":"error"})));
    }

    #[test]
    fn project_search_options_preserve_literal_overlap_and_word_boundaries() {
        let spans = |query, text, match_case, whole_word, regex| {
            let matcher = ProjectMatcher::new(query, ProjectSearchOptions { match_case, whole_word, regex })
                .unwrap();
            matcher.spans(text).filter(|&(start, end)| matcher.accepts(text, start, end)).collect::<Vec<_>>()
        };
        assert_eq!(spans("aa", "aAa", false, false, false), [(0, 2), (1, 3)]);
        assert_eq!(spans("A.", "a. A. Ab", true, false, false), [(3, 5)]);
        assert_eq!(spans("id", "id id2 _id id_ éid ID", false, true, false), [(0, 2), (20, 22)]);
        assert_eq!(spans(r"id\d+", "😀ID23 id5b", false, true, true), [(4, 8)]);
        assert_eq!(spans(r"id\d+", "😀ID23 id5b", true, false, true), [(9, 12)]);
        assert_eq!(spans(r"^|$", "abc", false, false, true), Vec::<(usize, usize)>::new());
        assert_eq!(spans("é", "É", false, false, true), [(0, 2)]);
        for pattern in ["(", r"(?=a)", "a{99999999}"] {
            assert!(ProjectMatcher::new(pattern, ProjectSearchOptions { regex: true, ..Default::default() }).is_err());
        }
    }

    #[test]
    fn project_search_matches_ascii_without_corrupting_utf8_offsets() {
        let text = "😀 let greeting = \"Hello UC\";";
        let spans = ascii_case_insensitive_match_spans(text, "hello").collect::<Vec<_>>();
        assert_eq!(spans.len(), 1);
        let (start, end) = spans[0];
        assert_eq!(&text[start..end], "Hello");
        assert_eq!(text[..start].encode_utf16().count(), 19);
        assert_eq!(ascii_case_insensitive_match_spans("é", "É").count(), 0);
        assert_eq!(ascii_case_insensitive_match_spans("é", "é").count(), 1);

        let long_line = format!("{}target{}", "é".repeat(150), "é".repeat(150));
        let target_start = long_line.find("target").unwrap();
        let snippet = bounded_search_snippet(&long_line, target_start, target_start + 6);
        assert!(snippet.starts_with('…'));
        assert!(snippet.ends_with('…'));
        assert!(snippet.contains("target"));
    }

    #[test]
    fn storage_full_after_partial_write_preserves_previous_session_and_drafts() {
        use std::io::{Error, ErrorKind, Write};
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("uc-partial-{}-{unique}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for label in ["state", "recovery snapshot", "source history"] {
            let path = dir.join(format!("{label}.json"));
            let fail = || super::persist_local_file_with(&path, label, |file| {
                file.write_all(b"{\"last_workspace\":")?;
                Err(Error::new(ErrorKind::StorageFull, "simulated full volume"))
            });
            assert!(fail().unwrap_err().contains("simulated full volume"));
            assert!(!path.exists());
            let before = br#"{"last_workspace":"original","open_files":["a.uc"],"custom":7}"#;
            fs::write(&path, before).unwrap();
            let error = fail().unwrap_err();
            assert!(error.contains(label) && error.contains("simulated full volume"));
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            if label == "state" {
                save_last_workspace_state(&path, "retry").unwrap();
                let state = read_application_state(&path).unwrap();
                assert_eq!(state["last_workspace"], "retry");
                assert_eq!(state["custom"], 7);
            }
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn locked_session_keeps_previous_json_and_allows_retry_after_unlock() {
        use std::os::windows::fs::OpenOptionsExt;
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("uc-locked-{}-{unique}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        save_last_workspace_state(&path, "first").unwrap();
        let before = fs::read(&path).unwrap();
        let locked = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let error = save_last_workspace_state(&path, "second").unwrap_err();
        assert!(error.contains("cannot publish UC Studio state"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        drop(locked);
        save_last_workspace_state(&path, "second").unwrap();
        assert_eq!(read_application_state(&path).unwrap()["last_workspace"], "second");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn workspace_session_persists_open_tabs_and_clears_them_when_the_workspace_changes() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-session-{}-{unique}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let state_path = directory.join("state.json");
        let open_files = vec![
            WorkspaceFileRef { kind: "source".to_owned(), path: "src/main.uc".to_owned() },
            WorkspaceFileRef { kind: "source".to_owned(), path: "src/lib.uc".to_owned() },
            WorkspaceFileRef { kind: "output".to_owned(), path: "build/main.py".to_owned() },
        ];
        let dirty_sources = vec!["src/lib.uc".to_owned()];

        save_last_workspace_state(&state_path, "C:/workspace/one").unwrap();
        save_workspace_session_state(
            &state_path,
            "C:/workspace/one",
            &open_files,
            &dirty_sources,
            Some(&open_files[0]),
        )
        .unwrap();
        let state = read_application_state(&state_path).unwrap();
        assert_eq!(state["open_files"], json!([
            {"kind":"source","path":"src/main.uc"},
            {"kind":"source","path":"src/lib.uc"},
            {"kind":"output","path":"build/main.py"}
        ]));
        assert_eq!(state["dirty_sources"], json!(["src/lib.uc"]));
        assert_eq!(state["active_file"], json!({"kind":"source","path":"src/main.uc"}));

        save_last_workspace_state(&state_path, "C:/workspace/two").unwrap();
        let state = read_application_state(&state_path).unwrap();
        assert_eq!(state["open_files"], json!([]));
        assert_eq!(state["dirty_sources"], json!([]));
        assert!(state["active_file"].is_null());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn persisted_session_paths_are_normalized_regular_uc_files_and_deduplicated() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-studio-session-paths-{}-{unique}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/main.uc"), "fn main() {}\n").unwrap();
        let root = fs::canonicalize(root).unwrap();

        let validated = validate_session_files(
            &root,
            vec![
                WorkspaceFileRef { kind: "source".to_owned(), path: "src/main.uc".to_owned() },
                WorkspaceFileRef { kind: "source".to_owned(), path: "src/main.uc".to_owned() },
                WorkspaceFileRef { kind: "output".to_owned(), path: "build/main.py".to_owned() },
            ],
        )
        .unwrap();
        assert_eq!(validated.len(), 2);
        for file in [
            WorkspaceFileRef { kind: "source".to_owned(), path: "../outside.uc".to_owned() },
            WorkspaceFileRef { kind: "source".to_owned(), path: "src/missing.uc".to_owned() },
            WorkspaceFileRef { kind: "output".to_owned(), path: "../outside.py".to_owned() },
            WorkspaceFileRef { kind: "unknown".to_owned(), path: "file.txt".to_owned() },
        ] {
            assert!(validate_session_files(&root, vec![file.clone()]).is_err(), "accepted {file:?}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_retains_only_selected_existing_drafts_and_rejects_reused_names() {
        let draft = |path: &str, text: &str| RecoveryBuffer {
            missing_original: false,
            path: path.into(), contents: text.into(), baseline_hash: recovery_content_hash(b"original"),
        };
        let old = vec![draft("held.uc", "🌱"), draft("completed.uc", "done")];
        let keep = vec!["held.uc".into(), "never-existed.uc".into()];
        let mut current = vec![draft("current.uc", "new")];
        super::retain_recovery_buffers(&mut current, old.clone(), &keep).unwrap();
        assert_eq!(current.len(), 2);
        assert_eq!(current[1].contents, "🌱");
        super::retain_recovery_buffers(&mut current, old.clone(), &keep).unwrap();
        assert_eq!(current.len(), 2);
        current[1].contents = "different".into();
        assert!(super::retain_recovery_buffers(&mut current, old, &keep).is_err());
    }

    #[test]
    fn recovery_retained_drafts_count_toward_the_snapshot_limit() {
        let draft = |index: usize| RecoveryBuffer {
            missing_original: false,
            path: format!("draft-{index}.uc"), contents: "changed".into(),
            baseline_hash: recovery_content_hash(b"original"),
        };
        let mut current: Vec<_> = (0..super::MAX_RECOVERY_BUFFER_FILES).map(draft).collect();
        let extra = draft(current.len());
        let keep = vec![extra.path.clone()];
        assert!(super::retain_recovery_buffers(&mut current, vec![extra], &keep).is_err());
        assert_eq!(current.len(), super::MAX_RECOVERY_BUFFER_FILES);
    }

    #[test]
    fn recovery_snapshot_validates_workspace_paths_and_content_hashes() {
        assert_eq!(recovery_content_hash(b"hello"), "a430d84680aabd0b");
        let root = Path::new("C:/workspace/demo");
        let store = RecoverySnapshotStore {
            schema_version: 1,
            workspace_root: root.to_string_lossy().into_owned(),
            saved_at_unix_ms: 1_800_000_000_000,
            files: vec![RecoveryBuffer {
                missing_original: false,
                path: "src/main.uc".to_owned(),
                contents: "fn main() { print(2); }\n".to_owned(),
                baseline_hash: recovery_content_hash(b"fn main() { print(1); }\n"),
            }],
        };
        let bytes = serde_json::to_vec(&store).unwrap();
        let parsed = validate_recovery_snapshot_store(&bytes, root).unwrap();
        assert_eq!(parsed.files[0].path, "src/main.uc");
        assert!(validate_recovery_snapshot_store(&bytes, Path::new("C:/workspace/other")).is_err());

        let mut unsafe_store = store;
        unsafe_store.files[0].path = "../outside.uc".to_owned();
        assert!(validate_recovery_snapshot_store(&serde_json::to_vec(&unsafe_store).unwrap(), root).is_err());
    }

    #[test]
    fn recovery_snapshot_rejects_duplicate_and_unmodified_buffers() {
        let root = Path::new("C:/workspace/demo");
        let baseline = "fn main() {}\n";
        let dirty = RecoveryBuffer {
            missing_original: false,
            path: "src/main.uc".to_owned(),
            contents: "fn main() { print(1); }\n".to_owned(),
            baseline_hash: recovery_content_hash(baseline.as_bytes()),
        };
        let mut store = RecoverySnapshotStore {
            schema_version: 1,
            workspace_root: root.to_string_lossy().into_owned(),
            saved_at_unix_ms: 1_800_000_000_000,
            files: vec![dirty.clone(), dirty.clone()],
        };
        assert!(validate_recovery_snapshot_store(&serde_json::to_vec(&store).unwrap(), root).is_err());
        store.files = vec![RecoveryBuffer {
            missing_original: false,
            path: "src/main.uc".to_owned(),
            contents: baseline.to_owned(),
            baseline_hash: recovery_content_hash(baseline.as_bytes()),
        }];
        assert!(validate_recovery_snapshot_store(&serde_json::to_vec(&store).unwrap(), root).is_err());
        store.files[0].missing_original = true;
        let bytes = serde_json::to_vec(&store).unwrap();
        assert!(validate_recovery_snapshot_store(&bytes, root).unwrap().files[0].missing_original);
        store.files[0].contents.push('x');
        assert!(validate_recovery_snapshot_store(&serde_json::to_vec(&store).unwrap(), root).is_err());
    }

    #[test]
    fn recovery_snapshot_persistence_replaces_the_file_without_leaving_staging_files() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-recovery-{}-{unique}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("workspace.json");
        persist_recovery_snapshot_to_path(&path, b"old snapshot").unwrap();
        persist_recovery_snapshot_to_path(&path, b"new snapshot").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new snapshot");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn recovery_disk_comparison_reads_only_bounded_regular_source_files() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-recovery-read-{}-{unique}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("main.uc");
        fs::write(&source, b"source").unwrap();
        assert_eq!(read_recovery_source_contents(&source).unwrap(), b"source");
        let oversized = directory.join("oversized.uc");
        fs::File::create(&oversized).unwrap().set_len(MAX_SOURCE_BYTES + 1).unwrap();
        assert!(read_recovery_source_contents(&oversized).is_none());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn live_diagnostics_keep_project_path_and_source_location() {
        let span = Span {
            start: Position { offset: 8, line: 2, column: 5 },
            end: Position { offset: 15, line: 2, column: 12 },
        };
        let diagnostics = [SourceDiagnostic {
            path: "src/main.uc".to_owned(),
            diagnostic: Diagnostic::error("UC2031", "unknown local 'missing'", span),
        }];
        let project_root = Path::new("C:/workspace/demo");
        let expected_path = project_root
            .join("src/main.uc")
            .to_string_lossy()
            .into_owned();
        let json = source_diagnostics_json(project_root, &diagnostics);
        assert_eq!(json[0]["path"].as_str(), Some(expected_path.as_str()));
        assert_eq!(json[0]["line"], 2);
        assert_eq!(json[0]["column"], 5);
        assert_eq!(json[0]["severity"], "error");
        assert_eq!(json[0]["code"], "UC2031");
    }

    #[test]
    fn lsp_document_uris_escape_paths_and_distinguish_workspaces() {
        let first = lsp_document_uri(Path::new("C:/workspace/one"), "src/my file.uc");
        let second = lsp_document_uri(Path::new("C:/workspace/two"), "src/my file.uc");
        assert!(first.contains("src/my%20file.uc"));
        assert_ne!(first, second);
    }

    #[test]
    fn source_rename_updates_only_parsed_import_paths_and_moves_the_file() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = workspace_root().unwrap().join("target").join(format!("uc-studio-rename-source-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src/lib")).unwrap();
        fs::create_dir_all(directory.join("src/new")).unwrap();
        fs::write(directory.join("src/lib/greeting.uc"), "export fn greet() -> String { return \"hello\"; }\n").unwrap();
        let importer = "import \"src/lib/greeting.uc\";\nfn main() { print(\"src/lib/greeting.uc\"); }\n";
        fs::write(directory.join("src/main.uc"), importer).unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/lib/greeting.uc".to_owned(), "src/main.uc".to_owned()];

        let transaction = rename_source_file_on_disk(
            &root,
            "src",
            "src/lib/greeting.uc",
            "src/new/welcome.uc",
            &included,
            &[],
        ).unwrap();
        assert_eq!(transaction.updated_sources(), vec!["src/main.uc"]);
        assert!(!root.join("src/lib/greeting.uc").exists());
        assert!(root.join("src/new/welcome.uc").is_file());
        let updated_importer = fs::read_to_string(root.join("src/main.uc")).unwrap();
        assert!(updated_importer.starts_with("import \"src/new/welcome.uc\";"));
        assert!(updated_importer.contains("print(\"src/lib/greeting.uc\")"));
        assert!(transaction.finalize().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn source_rename_rejects_outside_excluded_existing_and_missing_paths_without_changes() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-reject-rename-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src/lib")).unwrap();
        fs::write(directory.join("src/lib/old.uc"), "fn old() { }\n").unwrap();
        fs::write(directory.join("src/existing.uc"), "fn existing() { }\n").unwrap();
        fs::write(directory.join("src/main.uc"), "import \"src/lib/old.uc\";\nfn main() { }\n").unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/lib/old.uc".to_owned(), "src/main.uc".to_owned()];
        let excluded = vec!["src/excluded.uc".to_owned()];

        for destination in [
            "outside.uc",
            "src/../escape.uc",
            "src/existing.uc",
            "src/excluded.uc",
            "src/missing-folder/new.uc",
        ] {
            assert!(
                rename_source_file_on_disk(&root, "src", "src/lib/old.uc", destination, &included, &excluded).is_err(),
                "accepted invalid source destination {destination}"
            );
        }
        assert!(rename_source_file_on_disk(
            &root,
            "src",
            "src/missing.uc",
            "src/new.uc",
            &included,
            &excluded,
        ).is_err());
        assert!(root.join("src/lib/old.uc").is_file());
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), "import \"src/lib/old.uc\";\nfn main() { }\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn source_rename_refuses_invalid_included_syntax_without_changes() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-invalid-rename-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src/lib")).unwrap();
        fs::create_dir_all(directory.join("src/new")).unwrap();
        fs::write(directory.join("src/lib/old.uc"), "export fn old() { }\n").unwrap();
        let invalid_importer = "import \"src/lib/old.uc\";\nfn main( {\n";
        fs::write(directory.join("src/main.uc"), invalid_importer).unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/lib/old.uc".to_owned(), "src/main.uc".to_owned()];

        let error = match rename_source_file_on_disk(
            &root,
            "src",
            "src/lib/old.uc",
            "src/new/old.uc",
            &included,
            &[],
        ) {
            Err(error) => error,
            Ok(mut transaction) => {
                transaction.rollback().unwrap();
                panic!("renamed source despite syntax errors in an included file");
            }
        };

        assert!(error.contains("source src/main.uc has syntax errors"));
        assert!(root.join("src/lib/old.uc").is_file());
        assert!(!root.join("src/new/old.uc").exists());
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), invalid_importer);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn source_rename_transaction_rolls_back_imports_and_file_path() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = workspace_root().unwrap().join("target").join(format!("uc-studio-rollback-rename-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src/lib")).unwrap();
        fs::create_dir_all(directory.join("src/new")).unwrap();
        fs::write(directory.join("src/lib/old.uc"), "export fn old() { }\n").unwrap();
        fs::write(directory.join("src/main.uc"), "import \"src/lib/old.uc\";\nfn main() { }\n").unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/lib/old.uc".to_owned(), "src/main.uc".to_owned()];

        let mut transaction = rename_source_file_on_disk(
            &root,
            "src",
            "src/lib/old.uc",
            "src/new/old.uc",
            &included,
            &[],
        ).unwrap();
        transaction.rollback().unwrap();
        assert!(root.join("src/lib/old.uc").is_file());
        assert!(!root.join("src/new/old.uc").exists());
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), "import \"src/lib/old.uc\";\nfn main() { }\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn flask_live_preview_checks_binding_even_after_a_cache_hit() {
        let mut cache = Default::default();
        let paths = serde_json::json!({"python":"uc_routes.py"});
        let mut check = |source: &str, framework| super::compile_live_sources(
            &mut cache, std::path::Path::new("."), &[super::SourceUnit { path:"src/main.uc".into(), source:source.into() }],
            vec![super::Target::Python], framework, "single", Some(&paths), None, None,
        );
        let flask = Some(uc_project::Framework::Flask);
        assert_eq!(check("fn main() {}", None).outputs.len(), 1);
        let missing = check("fn main() {}", flask);
        assert!(missing.outputs.is_empty());
        assert_eq!(missing.diagnostics[0]["code"], "UC4001");
        let invalid = check("fn main() {}\nfn greet() {}", flask);
        assert!(invalid.outputs.is_empty());
        assert_eq!(invalid.diagnostics[0]["code"], "UC4002");
        assert_eq!(invalid.diagnostics[0]["line"], 2);
        let fixed = check("fn main() {}\nfn greet(text: String) -> String { return text; }", flask);
        assert!(fixed.diagnostics.is_empty());
        assert_eq!(fixed.outputs.len(), 1);
    }

    #[test]
    fn single_source_rename_updates_manifest_and_rolls_back_atomically() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = workspace_root().unwrap().join("target").join(format!("uc-studio-single-rename-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src")).unwrap();
        fs::create_dir_all(directory.join("archive")).unwrap();
        let original_manifest = "UC-PROJECT 1\r\n# keep this comment\r\ntarget=python\r\nsource=src/main.uc\r\noutput=build/main.py\r\n";
        let updated_manifest = "UC-PROJECT 1\r\n# keep this comment\r\ntarget=python\r\nsource=archive/start.uc\r\noutput=build/main.py\r\n";
        fs::write(directory.join("uc.project"), original_manifest).unwrap();
        fs::write(directory.join("src/main.uc"), "fn main() { print(1); }\n").unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/main.uc".to_owned()];

        let mut transaction = rename_single_source_file_on_disk(
            &root,
            "src/main.uc",
            "archive/start.uc",
            &included,
            &[],
        ).unwrap();
        assert!(transaction.updated_sources().is_empty());
        assert!(!root.join("src/main.uc").exists());
        assert!(root.join("archive/start.uc").is_file());
        assert_eq!(fs::read_to_string(root.join("uc.project")).unwrap(), updated_manifest);
        transaction.rollback().unwrap();
        assert!(root.join("src/main.uc").is_file());
        assert!(!root.join("archive/start.uc").exists());
        assert_eq!(fs::read_to_string(root.join("uc.project")).unwrap(), original_manifest);

        let transaction = rename_single_source_file_on_disk(
            &root,
            "src/main.uc",
            "archive/start.uc",
            &included,
            &[],
        ).unwrap();
        let manifest_backup = transaction.updates[0].backup.clone();
        assert!(transaction.finalize().is_empty());
        assert!(!manifest_backup.exists());
        assert!(!root.join("src/main.uc").exists());
        assert!(root.join("archive/start.uc").is_file());
        assert_eq!(fs::read_to_string(root.join("uc.project")).unwrap(), updated_manifest);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn single_source_rename_rejects_unsafe_destinations_and_manifest_mismatch() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = workspace_root().unwrap().join("target").join(format!("uc-studio-reject-single-rename-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src")).unwrap();
        fs::write(directory.join("uc.project"), "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n").unwrap();
        fs::write(directory.join("src/main.uc"), "fn main() { }\n").unwrap();
        fs::write(directory.join("src/existing.uc"), "fn existing() { }\n").unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/main.uc".to_owned()];

        for destination in ["src/../escape.uc", "src/missing/new.uc", "src/existing.uc", "src/main.py"] {
            assert!(rename_single_source_file_on_disk(&root, "src/main.uc", destination, &included, &[]).is_err());
        }
        assert!(rename_single_source_file_on_disk(
            &root,
            "src/main.uc",
            "src/new.uc",
            &included,
            &["src/main.uc".to_owned()],
        ).is_err());
        assert!(rename_single_source_file_on_disk(&root, "src/main.uc", "src/new.uc", &[], &[]).is_err());

        let mismatched_manifest = "UC-PROJECT 1\ntarget=python\nsource=src/other.uc\noutput=build/main.py\n";
        fs::write(root.join("uc.project"), mismatched_manifest).unwrap();
        let result = rename_single_source_file_on_disk(&root, "src/main.uc", "src/new.uc", &included, &[]);
        match result {
            Err(error) => assert!(error.contains("does not match 'src/main.uc'")),
            Ok(mut transaction) => {
                transaction.rollback().unwrap();
                panic!("renamed single source while the project manifest named another path");
            }
        }
        assert!(root.join("src/main.uc").is_file());
        assert_eq!(fs::read_to_string(root.join("uc.project")).unwrap(), mismatched_manifest);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn no_replace_file_move_preserves_an_existing_destination() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = workspace_root().unwrap().join("target").join(format!("uc-studio-no-replace-{}-{unique}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("source.uc");
        let destination = directory.join("destination.uc");
        fs::write(&source, "source contents").unwrap();
        fs::write(&destination, "existing destination").unwrap();
        let root = fs::canonicalize(directory).unwrap();

        assert!(rename_file_no_replace(&root.join("source.uc"), &root.join("destination.uc")).is_err());
        assert_eq!(fs::read_to_string(root.join("source.uc")).unwrap(), "source contents");
        assert_eq!(fs::read_to_string(root.join("destination.uc")).unwrap(), "existing destination");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn source_delete_can_roll_back_or_finalize_the_staged_file() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = workspace_root().unwrap().join("target").join(format!("uc-studio-delete-source-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src/lib")).unwrap();
        fs::write(directory.join("src/lib/old.uc"), "export fn old() { }\n").unwrap();
        fs::write(directory.join("src/main.uc"), "fn main() { }\n").unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/lib/old.uc".to_owned(), "src/main.uc".to_owned()];

        let mut rollback = delete_source_file_on_disk(&root, "src", "src/lib/old.uc", &included, &[]).unwrap();
        assert!(!root.join("src/lib/old.uc").exists());
        assert!(rollback.backup_path.is_file());
        rollback.rollback().unwrap();
        assert_eq!(fs::read_to_string(root.join("src/lib/old.uc")).unwrap(), "export fn old() { }\n");
        assert!(!rollback.backup_path.exists());

        let finalized = delete_source_file_on_disk(&root, "src", "src/lib/old.uc", &included, &[]).unwrap();
        let backup = finalized.backup_path.clone();
        assert!(finalized.finalize().is_empty());
        assert!(!root.join("src/lib/old.uc").exists());
        assert!(!backup.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn source_delete_rejects_references_invalid_syntax_and_unsafe_paths_without_changes() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("uc-studio-reject-delete-{}-{unique}", std::process::id()));
        fs::create_dir_all(directory.join("src/lib")).unwrap();
        let original = "export fn old() { }\n";
        fs::write(directory.join("src/lib/old.uc"), original).unwrap();
        let importer = "import \"src/lib/old.uc\";\nfn main() { }\n";
        fs::write(directory.join("src/main.uc"), importer).unwrap();
        let root = fs::canonicalize(directory).unwrap();
        let included = vec!["src/lib/old.uc".to_owned(), "src/main.uc".to_owned()];

        let reference_error = match delete_source_file_on_disk(&root, "src", "src/lib/old.uc", &included, &[]) {
            Err(error) => error,
            Ok(mut transaction) => {
                transaction.rollback().unwrap();
                panic!("deleted a UC source that another included source imports");
            }
        };
        assert!(reference_error.contains("src/main.uc' imports it"));
        fs::write(root.join("src/main.uc"), "fn main( {\n").unwrap();
        let syntax_error = match delete_source_file_on_disk(&root, "src", "src/lib/old.uc", &included, &[]) {
            Err(error) => error,
            Ok(mut transaction) => {
                transaction.rollback().unwrap();
                panic!("deleted a UC source despite syntax errors in another included source");
            }
        };
        assert!(syntax_error.contains("src/main.uc has syntax errors"));

        for path in ["outside.uc", "src/../escape.uc", "src/missing.uc"] {
            assert!(delete_source_file_on_disk(&root, "src", path, &included, &[]).is_err());
        }
        assert!(delete_source_file_on_disk(
            &root,
            "src",
            "src/lib/old.uc",
            &included,
            &["src/lib/old.uc".to_owned()],
        ).is_err());
        assert!(delete_source_file_on_disk(&root, "src", "src/lib/old.uc", &["src/main.uc".to_owned()], &[]).is_err());
        assert!(root.join("src/lib/old.uc").is_file());
        assert_eq!(fs::read_to_string(root.join("src/lib/old.uc")).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_source_files_create_nested_directories_without_replacing_files() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-studio-create-source-{}-{unique}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        let root = fs::canonicalize(root).unwrap();

        let created = create_source_file_on_disk(&root, "src", "src/features/auth/login.uc", &[]).unwrap();
        assert!(created.is_file());
        assert_eq!(fs::read(&created).unwrap(), b"");
        assert!(create_source_file_on_disk(&root, "src", "src/features/auth/login.uc", &[]).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_source_files_reject_paths_outside_the_root_and_excluded_paths() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-studio-invalid-source-{}-{unique}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let excluded = vec!["src/generated.uc".to_owned()];

        for path in [
            "build/escape.uc",
            "src/../escape.uc",
            "src/./escape.uc",
            "src//escape.uc",
            "src\\escape.uc",
            "src/escape=name.uc",
            "src/generated.uc",
        ] {
            assert!(
                create_source_file_on_disk(&root, "src", path, &excluded).is_err(),
                "accepted invalid new source path {path}"
            );
        }
        assert!(!root.join("build").exists());
        assert!(!root.join("escape.uc").exists());
        assert!(!root.join("src/generated.uc").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lsp_client_frames_json_messages_with_content_length() {
        let expected = json!({"jsonrpc":"2.0","id":7,"method":"textDocument/completion"});
        let mut encoded = Vec::new();
        write_lsp_message(&mut encoded, &expected).unwrap();
        let decoded = read_lsp_message(&mut Cursor::new(encoded)).unwrap();
        assert_eq!(decoded, expected);
    }

    #[test]
    fn persistent_lsp_client_tracks_documents_and_symbol_actions() {
        let compiler = test_compiler();
        let mut client = LspClient::start_with_compiler(&compiler).unwrap();
        let uri = lsp_document_uri(Path::new("C:/workspace/demo"), "src/main.uc");
        let first_source = "fn alpha() { }\nfn main() { alp }";
        let first_character = first_source.lines().nth(1).unwrap().find("alp").unwrap() + 3;
        let first = client.completion(&uri, first_source, 1, first_character).unwrap();
        assert!(first.iter().any(|item| item["label"] == "alpha"));

        let changed_source = "fn beta() { }\nfn main() { bet }";
        let changed_character = changed_source.lines().nth(1).unwrap().find("bet").unwrap() + 3;
        let changed = client.completion(&uri, changed_source, 1, changed_character).unwrap();
        assert!(changed.iter().any(|item| item["label"] == "beta"));
        assert!(!changed.iter().any(|item| item["label"] == "alpha"));

        let rename_source = "fn identity(value: Int) -> Int { let result: Int = value; return result; } fn main() { let answer: Int = identity(7); print(answer); }";
        let result_character = rename_source.rfind("result").unwrap();
        let prepared = client
            .request_at(
                &uri,
                rename_source,
                "textDocument/prepareRename",
                0,
                result_character,
                None,
            )
            .unwrap();
        assert_eq!(prepared["placeholder"], "result");
        let references = client
            .request_at(
                &uri,
                rename_source,
                "textDocument/references",
                0,
                result_character,
                None,
            )
            .unwrap();
        assert_eq!(references.as_array().unwrap().len(), 2);
        let rename = client
            .request_at(
                &uri,
                rename_source,
                "textDocument/rename",
                0,
                result_character,
                Some("computed"),
            )
            .unwrap();
        assert_eq!(rename["changes"][&uri].as_array().unwrap().len(), 2);
    }

    #[test]
    fn project_lsp_sync_uses_included_sources_and_unsaved_buffers() {
        let compiler = test_compiler();

        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uc-studio-lsp-{}-{unique}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let library_path = root.join("src/lib.uc");
        let main_path = root.join("src/main.uc");
        fs::write(&library_path, "export fn add(value: Int) -> Int { return value; }\n").unwrap();
        fs::write(&main_path, "import \"src/lib.uc\";\nfn main() { let answer: Int = add(1); }\n").unwrap();
        fs::write(root.join("src/excluded.uc"), "export fn secret() {}\n").unwrap();

        let context = ProjectSourceContext {
            previously_read: Default::default(),
            root: root.clone(),
            source_root: Some("src".to_owned()),
            sources: vec!["src/lib.uc".to_owned(), "src/main.uc".to_owned()],
            excluded: vec!["src/excluded.uc".to_owned()],
            target: "python".to_owned(),
            targets: vec!["python".to_owned()],
            split: "single".to_owned(),
        };
        require_included_source(&context, &root, "src/main.uc").unwrap();
        assert!(require_included_source(&context, &root, "src/excluded.uc").is_err());

        let mut client = LspClient::start_with_workspace(&compiler, Some(lsp_workspace_uri(&root))).unwrap();
        let main_override = "import \"src/lib.uc\";\nfn main() { let answer: Int = add(2); }\n";
        let overrides = HashMap::from([("src/main.uc".to_owned(), main_override.to_owned())]);
        sync_lsp_project(&mut client, &root, &context, &overrides).unwrap();
        let library_uri = lsp_document_uri(&root, "src/lib.uc");
        let main_uri = lsp_document_uri(&root, "src/main.uc");
        let excluded_uri = lsp_document_uri(&root, "src/excluded.uc");
        assert!(client.documents.contains_key(&library_uri));
        assert!(client.documents.contains_key(&main_uri));
        assert!(!client.documents.contains_key(&excluded_uri));
        assert_eq!(client.documents[&main_uri].text, main_override);

        let call_offset = main_override.find("add(2)").unwrap();
        let argument = main_override.lines().nth(1).unwrap().find("2)").unwrap();
        let broken = main_override.replace("add(2);", "add(2)");
        let fixes = client.request_at(&main_uri, &broken, "textDocument/codeAction", 1, argument, None).unwrap();
        assert_eq!(fixes[0]["edit"]["changes"][&main_uri][0]["newText"], ";");
        let hint = client.request_at(&main_uri, main_override, "textDocument/signatureHelp", 1, argument, None).unwrap();
        assert_eq!(hint["signatures"][0]["label"], "fn add(value: Int) -> Int");
        assert_eq!(hint["activeParameter"], 0);
        let position = {
            let prefix = &main_override[..call_offset];
            let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
            let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
            json!({"line": line, "character": prefix[line_start..].encode_utf16().count()})
        };
        let definition = client.request_at(&main_uri, main_override, "textDocument/definition", position["line"].as_u64().unwrap() as usize, position["character"].as_u64().unwrap() as usize, None).unwrap();
        assert_eq!(definition["uri"], library_uri);

        let changed_library = "/// Unsaved library docs 🌱\nexport fn sum(value: Int) -> Int { return value; }\n";
        let changed_main = main_override.replace("add(2)", "sum(2)");
        let overrides = HashMap::from([
            ("src/lib.uc".to_owned(), changed_library.to_owned()),
            ("src/main.uc".to_owned(), changed_main.clone()),
        ]);
        sync_lsp_project(&mut client, &root, &context, &overrides).unwrap();
        let new_offset = changed_main.find("sum(2)").unwrap();
        let prefix = &changed_main[..new_offset];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
        let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
        let character = prefix[line_start..].encode_utf16().count();
        let definition = client.request_at(&main_uri, &changed_main, "textDocument/definition", line, character, None).unwrap();
        assert_eq!(definition["uri"], library_uri);
        let hover = client.request_at(&main_uri, &changed_main, "textDocument/hover", line, character, None).unwrap();
        assert_eq!(hover["contents"]["value"], "fn sum(value: Int) -> Int\n\nUnsaved library docs 🌱");
        let hint = client.request_at(&main_uri, &changed_main, "textDocument/signatureHelp", line, character + 4, None).unwrap();
        assert_eq!(hint["signatures"][0]["documentation"]["value"], "Unsaved library docs 🌱");
        let items = client.completion(&main_uri, &changed_main, line, character).unwrap();
        let item = items.iter().find(|item| item["label"] == "sum").unwrap();
        assert_eq!(item["documentation"]["value"], "Unsaved library docs 🌱");
        assert_eq!(client.documents[&library_uri].text, changed_library);
        assert_eq!(fs::read_to_string(library_path).unwrap(), "export fn add(value: Int) -> Int { return value; }\n");

        client.request("shutdown", json!({})).unwrap();
        client.notify("exit", json!({})).unwrap();
        client.child.wait().unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
