//! Shared read-only UC project resolution for the command line and desktop editor.
pub mod sqlite;
use std::{env, fs, path::{Component, Path, PathBuf}};
use uc_core::Target;

pub const PROJECT_MAGIC: &str = "UC-PROJECT 1";
pub const PROJECT_MAGIC_V2: &str = "UC-PROJECT 2";
pub const PROJECT_MAGIC_V3: &str = "UC-PROJECT 3";
pub const PROJECT_MAGIC_V4: &str = "UC-PROJECT 4";
pub const PROJECT_MAGIC_V5: &str = "UC-PROJECT 5";
pub const PROJECT_MAGIC_V6: &str = "UC-PROJECT 6";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framework { Flask, FastApi }

impl Framework {
    pub fn name(self) -> &'static str {
        match self { Self::Flask => "flask", Self::FastApi => "fastapi" }
    }

    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "flask" => Ok(Self::Flask),
            "fastapi" => Ok(Self::FastApi),
            _ => Err(format!("unsupported framework '{name}'; choose flask or fastapi")),
        }
    }

    pub fn validate(self, program: &uc_core::semantic::TypedProgram) -> Option<uc_core::diagnostic::Diagnostic> {
        use uc_core::{ast::Type, diagnostic::Diagnostic};
        match self {
            Self::Flask | Self::FastApi => {
                let signature = format!("{} GET / requires fn greet(name: String) -> String in the Python target", self.name());
                match program.functions.iter().find(|f| f.name == "greet") {
                    Some(f) if f.writes_database => Some(Diagnostic::error("UC4003",
                        "GET / requires a greet function that cannot write to a database", f.name_span)),
                    Some(f) if !f.is_test && f.return_type == Type::String &&
                        matches!(f.parameters.as_slice(), [param] if param.ty == Type::String) => None,
                    Some(f) => Some(Diagnostic::error("UC4002", signature, f.name_span)),
                    None => {
                        let main = program.functions.iter().find(|f| f.name == "main")
                            .expect("checked program has main");
                        Some(Diagnostic::error("UC4001", signature, main.name_span))
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct ResolvedProject {
    pub config: ProjectConfig,
    pub root: PathBuf,
    pub source_path: PathBuf,
    pub source_anchor_path: PathBuf,
    pub source_files: Vec<(PathBuf, PathBuf)>,
    pub output_path: PathBuf,
}

impl ResolvedProject {
    pub fn source_paths(&self) -> Vec<String> {
        self.source_files.iter().map(|(relative, _)| manifest_path_string(relative)).collect()
    }

    pub fn output_for(&self, target: Target) -> PathBuf {
        if self.config.targets.len() == 1 { return self.config.output.clone(); }
        let directory = self.config.output.join(target.name());
        match self.config.split {
            SplitMode::Single => directory.join(format!("main.{}", target.extension())),
            SplitMode::Function => directory,
        }
    }

    pub fn for_target(&self, target: Target) -> Self {
        let mut config = self.config.clone();
        config.target = target;
        config.output = self.output_for(target);
        let output_path = self.root.join(&config.output);
        Self {
            config,
            root: self.root.clone(),
            source_path: self.source_path.clone(),
            source_anchor_path: self.source_anchor_path.clone(),
            source_files: self.source_files.clone(),
            output_path,
        }
    }
}

pub fn resolve_project(manifest_path: PathBuf) -> Result<ResolvedProject, String> {
    let manifest_metadata = fs::symlink_metadata(&manifest_path)
        .map_err(|error| format!("cannot inspect project manifest {}: {error}", manifest_path.display()))?;
    if manifest_metadata.file_type().is_symlink() || !manifest_metadata.is_file() {
        return Err("project manifest must be a regular file, not a symlink".to_owned());
    }
    let manifest_text = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("cannot read project manifest {}: {error}", manifest_path.display()))?;
    let project = parse_project(&manifest_text)?;

    let manifest_absolute = if manifest_path.is_absolute() {
        manifest_path.clone()
    } else {
        env::current_dir()
            .map_err(|error| format!("cannot resolve current directory: {error}"))?
            .join(&manifest_path)
    };
    let project_dir = manifest_absolute
        .parent()
        .ok_or("project manifest must have a parent directory")?;
    let root = fs::canonicalize(project_dir)
        .map_err(|error| format!("cannot resolve project directory: {error}"))?;
    let (source_files, source_anchor_path) = if project.source_root {
        let source_root = resolve_directory(&root, &project.source, "UC source root")?;
        let excluded: std::collections::BTreeSet<_> = project.excluded_sources.iter().map(|path| manifest_path_string(path)).collect();
        let source_files = discover_uc_sources(&root, &project.source, &source_root)?
            .into_iter()
            .filter(|(relative, _)| !excluded.contains(&manifest_path_string(relative)))
            .collect::<Vec<_>>();
        (source_files, source_root)
    } else {
        let source_path = resolve_file(&root, &project.source, "UC source")?;
        (vec![(project.source.clone(), source_path.clone())], source_path)
    };
    if source_files.is_empty() {
        return Err(format!(
            "UC source root '{}' contains no included .uc files",
            manifest_path_string(&project.source)
        ));
    }
    let source_path = source_files[0].1.clone();
    let output_path = root.join(&project.output);
    Ok(ResolvedProject { config: project, root, source_path, source_anchor_path, source_files, output_path })
}

#[derive(Clone)]
pub struct ProjectConfig {
    pub framework: Option<Framework>,
    pub target: Target,
    pub targets: Vec<Target>,
    pub source: PathBuf,
    pub source_root: bool,
    pub output: PathBuf,
    pub split: SplitMode,
    pub excluded_sources: Vec<PathBuf>,
}

impl ProjectConfig {
    pub fn compile_single(&self, sources: &[uc_core::SourceUnit], target: Target) -> uc_core::MultiSourceCompilation {
        let Some(framework) = self.framework else { return uc_core::compile_sources(sources, target) };
        uc_core::ParseCache::default().compile_validated(
            &mut Default::default(), sources, target, |_| {}, |program| framework.validate(program),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitMode {
    Single,
    Function,
}

fn parse_project(contents: &str) -> Result<ProjectConfig, String> {
    let mut lines = contents.lines();
    let version = match lines.next() {
        Some(PROJECT_MAGIC) => 1,
        Some(PROJECT_MAGIC_V2) => 2,
        Some(PROJECT_MAGIC_V3) => 3,
        Some(PROJECT_MAGIC_V4) => 4,
        Some(PROJECT_MAGIC_V5) => 5,
        Some(PROJECT_MAGIC_V6) => 6,
        _ => return Err(format!("unsupported project manifest; expected {PROJECT_MAGIC}, {PROJECT_MAGIC_V2}, {PROJECT_MAGIC_V3}, {PROJECT_MAGIC_V4}, {PROJECT_MAGIC_V5}, or {PROJECT_MAGIC_V6}")),
    };
    let mut framework = None;
    let mut target = None;
    let mut targets = None;
    let mut source = None;
    let mut source_root = None;
    let mut output = None;
    let mut split = None;
    let mut excluded_sources = Vec::new();
    for line in lines {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("malformed project manifest field '{line}'"))?;
        let value = value.trim();
        if value.is_empty() || value.contains(['\n', '\r', '\t', '=']) {
            return Err(format!("invalid value for project field '{key}'"));
        }
        match key {
            "framework" if version != 6 => return Err("'framework' requires UC-PROJECT 6".into()),
            "framework" if framework.is_some() => return Err("duplicate project field 'framework'".into()),
            "framework" => framework = Some(Framework::parse(value)?),
            "target" if target.is_none() => {
                target = Some(Target::parse(value).ok_or_else(|| {
                    format!("unsupported project target '{value}'; choose python, javascript, or rust")
                })?);
            }
            "targets" if version < 5 => {
                return Err("'targets' requires UC-PROJECT 5".to_owned());
            }
            "targets" if targets.is_none() => targets = Some(parse_target_list(value)?),
            "source" if version >= 3 && version < 5 => {
                return Err(format!("UC-PROJECT {version} uses 'sourceRoot', not 'source'"));
            }
            "source" if (version < 3 || version >= 5) && source.is_none() => {
                source = Some(parse_relative_path(value, "source path")?);
            }
            "sourceRoot" if version < 3 => {
                return Err("'sourceRoot' requires UC-PROJECT 3".to_owned());
            }
            "sourceRoot" if version >= 3 && source_root.is_none() => {
                source_root = Some(parse_relative_path(value, "source root")?);
            }
            "output" if output.is_none() => {
                output = Some(parse_relative_path(value, "output path")?);
            }
            "split" if split.is_none() => {
                split = Some(match value {
                    "single" if version >= 2 => SplitMode::Single,
                    "function" if version >= 2 => SplitMode::Function,
                    _ => return Err(format!("unsupported split mode '{value}' for UC-PROJECT {version}")),
                });
            }
            "exclude" if version < 4 => {
                return Err("'exclude' requires UC-PROJECT 4".to_owned());
            }
            "exclude" => excluded_sources.push(parse_relative_path(value, "excluded source path")?),
            "target" | "targets" | "source" | "sourceRoot" | "output" | "split" => {
                return Err(format!("duplicate project field '{key}'"));
            }
            _ => return Err(format!("unknown project manifest field '{key}'")),
        }
    }
    let target = target.ok_or("project manifest is missing 'target'")?;
    let targets = match (version, targets) {
        (5, Some(targets)) => targets,
        (5, None) => return Err("UC-PROJECT 5 is missing 'targets'".to_owned()),
        (_, Some(_)) => return Err("'targets' requires UC-PROJECT 5".to_owned()),
        (_, None) => vec![target],
    };
    if !targets.contains(&target) {
        return Err(format!("default target '{}' must appear in 'targets'", target.name()));
    }
    let (source, is_source_root) = if version >= 5 {
        match (source, source_root) {
            (Some(source), None) => (source, false),
            (None, Some(source_root)) => (source_root, true),
            (Some(_), Some(_)) => return Err(format!("UC-PROJECT {version} may specify either 'source' or 'sourceRoot', not both")),
            (None, None) => return Err(format!("UC-PROJECT {version} is missing 'source' or 'sourceRoot'")),
        }
    } else if version >= 3 {
        if source.is_some() {
            return Err("UC-PROJECT 3 uses 'sourceRoot', not 'source'".to_owned());
        }
        (source_root.ok_or("UC-PROJECT 3 is missing 'sourceRoot'")?, true)
    } else {
        if source_root.is_some() {
            return Err("'sourceRoot' requires UC-PROJECT 3".to_owned());
        }
        (source.ok_or("project manifest is missing 'source'")?, false)
    };
    let output = output.ok_or("project manifest is missing 'output'")?;
    let split = match version {
        1 if split.is_none() => SplitMode::Single,
        2..=6 => split.ok_or("project manifest is missing 'split'")?,
        _ => return Err("invalid project format version".to_owned()),
    };
    if !is_source_root && !source
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
    {
        return Err("project source path must use the .uc extension".to_owned());
    }
    if version != 5 && split == SplitMode::Single
        && !output
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| target.accepts_extension(extension))
    {
        return Err(format!(
            "project output for {} must use one of these extensions: {}",
            target.name(),
            target.extensions().iter().map(|extension| format!(".{extension}")).collect::<Vec<_>>().join(", ")
        ));
    }
    if source == output {
        return Err("project source and output paths must differ".to_owned());
    }
    if !is_source_root && !excluded_sources.is_empty() {
        return Err("'exclude' requires a project source root".to_owned());
    }
    validate_exclusions(&source, &excluded_sources)?;
    if version == 6 {
        match framework.ok_or("UC-PROJECT 6 is missing 'framework'")? {
            adapter if target != Target::Python || split != SplitMode::Single || output != Path::new("uc_routes.py") =>
                return Err(format!("{} requires target=python, split=single and output=uc_routes.py", adapter.name())),
            Framework::Flask | Framework::FastApi => {}
        }
    }
    Ok(ProjectConfig { framework, target, targets, source, source_root: is_source_root, output, split, excluded_sources })
}

pub fn parse_target_list(value: &str) -> Result<Vec<Target>, String> {
    let mut targets = Vec::new();
    for name in value.split(',').map(str::trim) {
        let target = Target::parse(name)
            .ok_or_else(|| format!("unsupported target '{name}'; choose python, javascript, or rust"))?;
        if targets.contains(&target) {
            return Err(format!("duplicate target '{name}' in target list"));
        }
        targets.push(target);
    }
    if targets.len() < 2 {
        return Err("a multi-target project requires at least two distinct targets".to_owned());
    }
    Ok(targets)
}

pub fn parse_relative_path(value: &str, label: &str) -> Result<PathBuf, String> {
    if value.is_empty()
        || value.starts_with('/')
        || value.contains(['\\', ':', '\n', '\r', '\t', '='])
        || value.split('/').any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(format!("{label} must be a normalized relative path using '/' separators"));
    }
    let path = PathBuf::from(value);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("{label} must stay within the project directory"));
    }
    Ok(path)
}

pub fn validate_exclusions(source_root: &Path, excluded_sources: &[PathBuf]) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for path in excluded_sources {
        let value = manifest_path_string(path);
        if value.contains(['*', '?', '[', ']']) {
            return Err(format!("excluded source '{value}' must name one exact file; glob patterns are unsupported"));
        }
        if path == source_root || !path.starts_with(source_root) {
            return Err(format!(
                "excluded source '{}' must be a file path beneath sourceRoot",
                value
            ));
        }
        if !path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
            return Err(format!("excluded source '{value}' must use the .uc extension"));
        }
        let normalized = value.to_ascii_lowercase();
        if !seen.insert(normalized.clone()) {
            return Err(format!("duplicate excluded source path '{normalized}'"));
        }
    }
    Ok(())
}

pub fn manifest_path_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn resolve_file(root: &Path, relative: &Path, label: &str) -> Result<PathBuf, String> {
    let mut current = root.to_path_buf();
    for (index, component) in relative.components().enumerate() {
        let Component::Normal(name) = component else {
            return Err(format!("{label} path contains an invalid component"));
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("cannot inspect {label} {}: {error}", current.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("refusing symlink traversal in {label} path: {}", current.display()));
        }
        let is_last = index + 1 == relative.components().count();
        if (is_last && !metadata.is_file()) || (!is_last && !metadata.is_dir()) {
            return Err(format!("invalid {label} path component: {}", current.display()));
        }
    }
    let canonical = fs::canonicalize(&current)
        .map_err(|error| format!("cannot resolve {label} {}: {error}", current.display()))?;
    if !canonical.starts_with(root) {
        return Err(format!("{label} resolves outside the project directory"));
    }
    Ok(canonical)
}

fn resolve_directory(root: &Path, relative: &Path, label: &str) -> Result<PathBuf, String> {
    let mut current = root.to_path_buf();
    for (index, component) in relative.components().enumerate() {
        let Component::Normal(name) = component else {
            return Err(format!("{label} path contains an invalid component"));
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("cannot inspect {label} {}: {error}", current.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("refusing symlink traversal in {label} path: {}", current.display()));
        }
        if !metadata.is_dir() {
            return Err(format!("invalid {label} path component: {}", current.display()));
        }
        if index + 1 == relative.components().count() && !metadata.is_dir() {
            return Err(format!("{label} must be a directory: {}", current.display()));
        }
    }
    let canonical = fs::canonicalize(&current)
        .map_err(|error| format!("cannot resolve {label} {}: {error}", current.display()))?;
    if !canonical.starts_with(root) {
        return Err(format!("{label} resolves outside the project directory"));
    }
    Ok(canonical)
}

fn discover_uc_sources(
    project_root: &Path,
    source_root_relative: &Path,
    source_root_absolute: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    fn visit(
        project_root: &Path,
        source_root_relative: &Path,
        source_root_absolute: &Path,
        directory: &Path,
        relative_directory: &Path,
        found: &mut Vec<(PathBuf, PathBuf)>,
    ) -> Result<(), String> {
        let mut entries = fs::read_dir(directory)
            .map_err(|error| format!("cannot read UC source directory {}: {error}", directory.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("cannot enumerate UC source directory {}: {error}", directory.display()))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            if name.to_str().is_none() {
                return Err(format!("UC source directory contains a non-UTF-8 path: {}", entry.path().display()));
            }
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("cannot inspect source path {}: {error}", path.display()))?;
            if metadata.file_type().is_symlink() {
                return Err(format!("refusing symlink traversal in UC source root: {}", path.display()));
            }
            let relative = relative_directory.join(&name);
            if metadata.is_dir() {
                visit(
                    project_root,
                    source_root_relative,
                    source_root_absolute,
                    &path,
                    &relative,
                    found,
                )?;
            } else if metadata.is_file()
                && path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("uc"))
            {
                let canonical = fs::canonicalize(&path)
                    .map_err(|error| format!("cannot resolve UC source {}: {error}", path.display()))?;
                if !canonical.starts_with(project_root) || !canonical.starts_with(source_root_absolute) {
                    return Err(format!("UC source resolves outside its source root: {}", path.display()));
                }
                found.push((source_root_relative.join(&relative), canonical));
            }
        }
        Ok(())
    }

    let mut found = Vec::new();
    visit(
        project_root,
        source_root_relative,
        source_root_absolute,
        source_root_absolute,
        Path::new(""),
        &mut found,
    )?;
    found.sort_by_key(|(relative, _)| manifest_path_string(relative));
    Ok(found)
}
