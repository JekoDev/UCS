//! Reverse edits to a single generated project output with multiple UC sources.
use std::{collections::BTreeSet, ffi::OsString, fs, path::PathBuf};
use serde_json::{json, Value};
use uc_core::{diagnostic::Span, SourceUnit, Target};
use uc_project::{manifest_path_string, resolve_project, ResolvedProject, SplitMode};
use crate::{output::{self, ReversePreview, SourceFingerprint}, project::read_project_sources};

const CONSUMED: &[u8] = b"UC-PROJECT-REVERSE-UNDO 1 consumed\n";

fn baseline_path(project: &ResolvedProject, digest: u64) -> PathBuf {
    project.root.join(format!(".uc-reverse-{digest:016x}.ucbaseline"))
}

pub(crate) fn save_baseline(project: &ResolvedProject, sources: &[SourceUnit], digest: u64) -> Result<(), String> {
    if !project.config.source_root || project.config.split != SplitMode::Single {
        return Err("--reverse-baseline requires a source root and single output per target".into());
    }
    let path = baseline_path(project, digest);
    let units = sources.iter().map(|unit| (&unit.path, &unit.source)).collect::<Vec<_>>();
    let bytes = serde_json::to_vec(&("uc.reverse.baseline/1", units)).map_err(|e| e.to_string())?;
    match output::read_regular_file_if_present(&path, "project reverse baseline")? {
        Some(existing) if existing == bytes => Ok(()),
        Some(_) => Err(format!("refusing to overwrite a different reverse baseline at {}", path.display())),
        None => output::write_exclusive_sidecar(&path, &bytes, "project reverse baseline"),
    }
}

fn load_baseline(project: &ResolvedProject, digest: u64, current: &[SourceUnit]) -> Result<Vec<SourceUnit>, String> {
    let path = baseline_path(project, digest);
    let bytes = output::read_regular_file_if_present(&path, "project reverse baseline")?
        .ok_or("UC inputs changed since generation and no matching --reverse-baseline snapshot is available")?;
    let (version, units): (String, Vec<(String, String)>) = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid reverse baseline: {e}"))?;
    if version != "uc.reverse.baseline/1" || units.len() != current.len()
        || units.iter().zip(current).any(|((path, _), unit)| path != &unit.path)
    {
        return Err("reverse baseline schema or included source paths changed".into());
    }
    let sources = units.into_iter().map(|(path, source)| SourceUnit { path, source }).collect::<Vec<_>>();
    if SourceFingerprint::project(&sources, true).digest() != digest {
        return Err("reverse baseline does not match the recorded project digest".into());
    }
    Ok(sources)
}

fn localize_conflicts(error: &super::ProposalError, units: &[SourceUnit]) -> Result<Value, String> {
    let mut conflicts: Vec<Value> = serde_json::from_str(&super::proposal_conflicts_json(error))
        .map_err(|e| e.to_string())?;
    for conflict in &mut conflicts {
        let mut line = conflict["source_line"].as_u64().ok_or("invalid conflict line")? as usize;
        for unit in units {
            let lines = unit.source.bytes().filter(|&b| b == b'\n').count() + 1;
            if line <= lines {
                conflict["path"] = json!(unit.path);
                conflict["source_line"] = json!(line);
                break;
            }
            line -= lines;
        }
    }
    Ok(Value::Array(conflicts))
}

// Exactly one separator byte between units, as in uc_core::typecheck_sources.
// Never split on the separator. Source text can contain any UTF-8 bytes.
pub(super) fn joined(units: &[SourceUnit]) -> String {
    units.iter().map(|u| u.source.as_str()).collect::<Vec<_>>().join("\n")
}

pub(super) fn apply_spans(units: &[SourceUnit], replacements: &[(Span, String)]) -> Result<Vec<SourceUnit>, String> {
    let mut result = units.to_vec();
    let mut base = 0;
    let mut count = 0;
    for unit in &mut result {
        let end = base + unit.source.len();
        let mut edits = Vec::new();
        for (span, text) in replacements {
            if span.start.offset >= base && span.end.offset <= end {
                let mut local = *span;
                local.start.offset -= base;
                local.end.offset -= base;
                edits.push((local, text.clone()));
            }
        }
        count += edits.len();
        if !edits.is_empty() {
            unit.source = super::replace_spans(&unit.source, edits)?;
        }
        base = end + 1;
    }
    if count != replacements.len() { return Err("reverse edit crosses project file boundaries".into()); }
    Ok(result)
}

pub(super) fn compile(units: &[SourceUnit], target: Target) -> Result<String, String> {
    let result = uc_core::compile_sources(units, target);
    if let Some(error) = result.diagnostics.iter().find(|d| d.diagnostic.severity == uc_core::diagnostic::Severity::Error) {
        return Err(format!("{} {}: {}", target.name(), error.path, error.diagnostic.message));
    }
    result.generated_source.ok_or_else(|| format!("no {} output for project", target.name()))
}

pub(super) fn run(action: &str, args: &[OsString]) -> Result<i32, String> {
    let manifest = PathBuf::from(&args[0]);
    let finish = matches!(action, "preview-finish" | "finish");
    let replay = finish || matches!(action, "preview-undo" | "undo");
    let preview_only = matches!(action, "preview" | "preview-undo" | "preview-finish");
    let requested = if finish || action == "preview-undo" { None } else {
        Some(args.get(1).and_then(|v| v.to_str()).ok_or("specify the project-relative generated file")?)
    };
    let mut accepted = BTreeSet::new();
    let mut json_output = false;
    let mut reviewed = false;
    let mut flags = args[if requested.is_none() { 1 } else { 2 }..].iter();
    while let Some(flag) = flags.next() {
        match flag.to_str() {
            Some("--json") => json_output = true,
            Some("--reviewed-stdin") if !preview_only && !reviewed => reviewed = true,
            Some("--accept") if !preview_only => {
                let path = flags.next().and_then(|v| v.to_str()).ok_or("--accept needs a UC path")?;
                if !accepted.insert(path.to_owned()) { return Err("duplicate accepted path".into()); }
            }
            _ => return Err(format!("unexpected project reverse option {}", flag.to_string_lossy())),
        }
    }
    if action == "finish" && !reviewed {
        return Err("finish requires --reviewed-stdin with the reviewed preview-finish JSON".into());
    }
    // Read through EOF before inspecting the project so a slow producer cannot
    // leave the proposal based on an outdated snapshot.
    let review = if reviewed {
        Some(serde_json::from_reader::<_, Value>(std::io::stdin().lock())
            .map_err(|e| format!("invalid reviewed preview JSON: {e}"))?)
    } else { None };
    let project_text = fs::read_to_string(&manifest).map_err(|e| e.to_string())?;
    let project = resolve_project(manifest.clone())?;
    if project.config.split != SplitMode::Single || !project.config.source_root {
        return Err("project reverse requires a source root and single output per target".into());
    }
    let checkpoint = project.root.join(".uc-reverse.ucundo");
    let existing = if action == "preview" { None } else {
        output::read_regular_file_if_present(&checkpoint, "project reverse checkpoint")?
    };
    let checkpoint_data = if replay {
        let bytes = existing.as_deref().filter(|v| *v != CONSUMED).ok_or("no project reverse checkpoint")?;
        Some(serde_json::from_slice::<Value>(bytes).map_err(|e| e.to_string())?)
    } else { None };
    let requested = requested.or_else(|| checkpoint_data.as_ref()?.get("output")?.as_str())
        .ok_or("missing checkpoint output")?;
    let target = project.config.targets.iter().copied()
        .find(|&t| manifest_path_string(&project.output_for(t)) == requested)
        .ok_or("select an exact project-relative output configured by this project")?;
    let native_path = project.root.join(project.output_for(target));
    let current = read_project_sources(&project)?;
    let mut original = current.clone();
    if let Some(saved) = &checkpoint_data {
        // Never resolve a destination from checkpoint contents.
        for unit in &mut original {
            if let Some(text) = saved["original"].get(&unit.path) {
                unit.source = text.as_str().ok_or("invalid checkpoint source")?.to_owned();
            }
        }
    } else if existing.as_deref().is_some_and(|v| v != CONSUMED) {
        return Err("existing project reverse checkpoint must be undone or archived first".into());
    }
    let digest = output::project_source_digest(&native_path)?;
    let original_digest = SourceFingerprint::project(&original, true).digest();
    let source_changed = original_digest != digest;
    let saved = source_changed.then(|| load_baseline(&project, digest, &original)).transpose()?;
    let baseline = saved.as_deref().unwrap_or(&original);
    let generated = compile(baseline, target)?;
    let fingerprint = SourceFingerprint::project(baseline, true);
    let (native, sidecar) = output::project_reverse_inputs(&native_path, target, &fingerprint, generated.as_bytes())?;
    let source = joined(&original).into_bytes();
    let input = ReversePreview {
        target, native_changed: generated.as_bytes() != native, source_changed,
        source_baseline: joined(baseline).into_bytes(), source, native_baseline: generated.into_bytes(), native,
    };
    if !input.native_changed {
        if action != "preview" { return Err("no generated changes to import".into()); }
        let state = if source_changed { "uc_changed" } else { "clean" };
        if json_output { println!("{}", json!({"state":state,"changes":[],"writes":false,"proposal_available":false})); }
        else { println!("No generated changes."); }
        return Ok(0);
    }
    let proposal = match super::propose_edits(&input, Some((baseline, &original))) {
        Ok(proposal) => proposal,
        Err(error) if action == "preview" && json_output => {
            let diagnostics: Value = serde_json::from_str(&super::proposal_diagnostics_json(&error)).map_err(|e| e.to_string())?;
            let conflicts = localize_conflicts(&error, &original)?;
            println!("{}", json!({"proposal_available":false,"writes":false,"reason":error.reason,
                "conflicts":conflicts,"diagnostics":diagnostics}));
            return Ok(0);
        }
        Err(error) => {
            if let Value::Array(conflicts) = localize_conflicts(&error, &original)? {
                for conflict in conflicts {
                    eprintln!("{}:{}:{} conflict in {}", conflict["path"].as_str().unwrap_or("?"),
                        conflict["source_line"], conflict["source_column"], conflict["function"]);
                }
            }
            return Err(error.reason);
        }
    };
    let proposed = proposal.project_sources.ok_or("missing project proposal")?;
    if project.config.framework.is_some() {
        for units in [Some(&proposed), replay.then_some(&original)].into_iter().flatten() {
            let checked = project.config.compile_single(units, target);
            if let Some(error) = checked.diagnostics.iter().find(|d| d.diagnostic.severity == uc_core::diagnostic::Severity::Error) {
                return Err(format!("{}: {}", error.path, error.diagnostic));
            }
        }
    }
    for &other in &project.config.targets {
        if other != target { compile(&proposed, other)?; }
        if replay { compile(&original, other)?; }
    }
    let mut changes = Vec::new();
    let mut entries = Vec::new();
    let mut before = serde_json::Map::new();
    let mut required = BTreeSet::new();
    for (i, (old, new)) in original.iter().zip(&proposed).enumerate() {
        if replay && current[i].source != new.source {
            return Err(format!("{} changed after reverse apply", old.path));
        }
        if old.source == new.source { continue; }
        required.insert(old.path.clone());
        before.insert(old.path.clone(), json!(old.source));
        if finish { continue; }
        let (from, to) = if replay { (new, old) } else { (old, new) };
        changes.push(json!({"path":old.path,"before":from.source,"after":to.source}));
        entries.push((project.source_files[i].1.clone(), Some(from.source.as_bytes().to_vec()), to.source.as_bytes().to_vec()));
    }
    if required.is_empty() && action != "preview" { return Err("no project sources would change".into()); }
    let record = if action == "preview" { Vec::new() } else {
        let mut record = json!({
            "schema":"uc.project.reverse/1","project":project_text,"output":requested,
            "native":std::str::from_utf8(&input.native).map_err(|e| e.to_string())?,
            "manifest":std::str::from_utf8(&sidecar).map_err(|e| e.to_string())?,"original":before,
        });
        if source_changed { record["preMergeDigest"] = json!(format!("{original_digest:016x}")); }
        serde_json::to_vec(&record).map_err(|e| e.to_string())?
    };
    if replay && existing.as_ref() != Some(&record) {
        return Err("project, output or manifest changed since reverse apply".into());
    }
    // Reconcile exactly one reviewed target. All UC files stay read-only.
    let mut output_changed = false;
    if finish {
        let generated = compile(&current, target)?;
        let next_manifest = output::project_output_manifest(
            &project.source_anchor_path, &native_path, &current, generated.as_bytes(), target,
        )?;
        output_changed = generated.as_bytes() != input.native;
        if preview_only && !json_output {
            println!("Finish import for {requested}. Refresh its manifest and retire the undo checkpoint.");
            if output_changed { super::print_source_diff(&input.native, &generated); }
            else { println!("Generated file already matches. No output text changes."); }
            return Ok(0);
        }
        required.clear();
        required.insert(requested.to_owned());
        changes.push(json!({"path":requested,"before":std::str::from_utf8(&input.native).map_err(|e| e.to_string())?,
            "after":generated}));
        if output_changed {
            entries.push((native_path.clone(), Some(input.native.clone()), generated.into_bytes()));
        }
        entries.push((output::generated_manifest_path(&native_path)?, Some(sidecar.clone()), next_manifest));
    }
    if review.is_some() || (preview_only && json_output) {
        let mut preview = json!({
            "target":target.name(),"native":requested,"proposal_available":!required.is_empty(),
            "source_changed":source_changed,"already_present":required.is_empty(),
            "proposal_edit_count":proposal.edit_count,"changes":changes,"writes":false,
            "inputs":{
                "sources":format!("{original_digest:016x}"),
                "project":format!("{:016x}", output::fnv1a64(project_text.as_bytes())),
                "native":format!("{:016x}", output::fnv1a64(&input.native)),
                "manifest":format!("{:016x}", output::fnv1a64(&sidecar))
            }
        });
        if replay {
            preview["action"] = json!(if finish { "finish" } else { "undo" });
            if finish {
                preview["output_changed"] = json!(output_changed);
                preview["refresh_manifest"] = json!(format!("{requested}.ucmanifest"));
                preview["consumes_checkpoint"] = json!(true);
            }
            preview["inputs"]["sources"] = json!(format!("{:016x}", SourceFingerprint::project(&current, true).digest()));
            preview["inputs"]["checkpoint"] = json!(format!("{:016x}", output::fnv1a64(&record)));
        }
        if let Some(review) = review {
            if review != preview {
                return Err("reviewed preview no longer matches the project. Preview and review again".into());
            }
        } else {
            println!("{preview}");
            return Ok(0);
        }
    }
    if preview_only {
        if replay { println!("Undo import from {requested}"); }
        if required.is_empty() { println!("Native edits already present in UC."); }
        let (from, to) = if replay { (&proposed, &original) } else { (&original, &proposed) };
        for (old, new) in from.iter().zip(to).filter(|(a,b)| a.source != b.source) {
            println!("{}", old.path);
            super::print_source_diff(old.source.as_bytes(), &new.source);
        }
        return Ok(0);
    }
    if required != accepted {
        if finish { return Err(format!("finish requires --accept {requested}")); }
        return Err(format!("repeat --accept for exactly these UC paths: {required:?}"));
    }
    let fresh = resolve_project(manifest.clone())?;
    if source_changed { load_baseline(&fresh, digest, &original)?; }
    if fs::read(&manifest).map_err(|e| e.to_string())? != project_text.as_bytes()
        || fresh.source_files != project.source_files
        || read_project_sources(&fresh)?.iter().zip(&current).any(|(a,b)| a.path != b.path || a.source != b.source)
        || output::project_reverse_inputs(&native_path, target, &fingerprint, &input.native_baseline)? != (input.native, sidecar)
    { return Err("project changed during reverse operation".into()); }
    entries.push((checkpoint, existing, if replay { CONSUMED.to_vec() } else { record }));
    let backups = output::replace_file_set_transaction(&entries).map_err(|e| e.to_string())?;
    if json_output {
        println!("{}", json!({"action":action,"files":required,"writes":true,"backup_warnings":backups}));
    } else {
        println!("Project reverse {action} completed for {required:?}");
        if !backups.is_empty() { eprintln!("Retained transaction backups: {backups:?}"); }
    }
    Ok(0)
}
