use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::diff::{ChangeKind, WorkspaceDiff};
use super::error::SandboxError;
use super::manifest::{WorkspaceManifest, copy_workspace, relative_path};
use super::verification::{VerificationRecord, VerificationState};
use crate::ExecutionResult;

pub const DEFAULT_IGNORED_DIRECTORIES: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".bbrs",
    "target",
    "node_modules",
    ".next",
    ".turbo",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxOptions {
    pub ignored_directories: BTreeSet<String>,
}

impl Default for SandboxOptions {
    fn default() -> Self {
        Self {
            ignored_directories: DEFAULT_IGNORED_DIRECTORIES
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
        }
    }
}

impl SandboxOptions {
    pub(crate) fn is_ignored(&self, relative: &Path) -> bool {
        relative.components().any(|component| {
            component
                .as_os_str()
                .to_str()
                .is_some_and(|part| self.ignored_directories.contains(part))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxState {
    Active,
    Applied,
}

#[derive(Debug, Clone)]
struct SandboxMetadata {
    schema_version: u32,
    source_root: PathBuf,
    options: SandboxOptions,
    baseline: WorkspaceManifest,
    state: SandboxState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ApplyJournalPhase {
    Applying,
    Committed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ApplyJournal {
    schema_version: u32,
    phase: ApplyJournalPhase,
    touched_paths: Vec<String>,
}

const APPLY_JOURNAL_FILE: &str = "apply-journal.json";
const VERIFICATION_FILE: &str = "verification.json";

#[derive(Debug, Clone)]
pub struct ApplyPlan {
    source_root: PathBuf,
    baseline_digest: String,
    candidate_digest: String,
    diff: WorkspaceDiff,
    plan_digest: String,
}

impl ApplyPlan {
    pub fn diff(&self) -> &WorkspaceDiff {
        &self.diff
    }

    pub fn digest(&self) -> &str {
        &self.plan_digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    pub applied_paths: Vec<String>,
    pub plan_digest: String,
}

#[derive(Debug)]
pub struct WorkspaceSandbox {
    root: PathBuf,
    source_root: PathBuf,
    options: SandboxOptions,
    baseline: WorkspaceManifest,
    state: SandboxState,
}

impl WorkspaceSandbox {
    pub fn create(source_root: &Path, sandbox_root: &Path, options: SandboxOptions) -> Result<Self, SandboxError> {
        let source_root = fs::canonicalize(source_root).map_err(|error| SandboxError::io(source_root, error))?;
        let sandbox_root = std::path::absolute(sandbox_root).map_err(|error| SandboxError::io(sandbox_root, error))?;
        if path_is_within(&sandbox_root, &source_root) {
            return Err(SandboxError::RootInsideSource(sandbox_root));
        }
        if sandbox_root.exists() {
            let mut entries = fs::read_dir(&sandbox_root).map_err(|error| SandboxError::io(&sandbox_root, error))?;
            if entries.next().is_some() {
                return Err(SandboxError::RootNotEmpty(sandbox_root));
            }
        } else {
            fs::create_dir_all(&sandbox_root).map_err(|error| SandboxError::io(&sandbox_root, error))?;
        }
        for directory in [sandbox_root.join("home"), sandbox_root.join("tmp")] {
            fs::create_dir_all(&directory).map_err(|error| SandboxError::io(&directory, error))?;
        }

        let baseline_root = sandbox_root.join("baseline");
        let workspace_root = sandbox_root.join("workspace");
        copy_workspace(&source_root, &baseline_root, &options)?;
        copy_workspace(&baseline_root, &workspace_root, &options)?;
        let baseline = WorkspaceManifest::capture(&baseline_root, &options)?;
        let metadata = SandboxMetadata {
            schema_version: 1,
            source_root: source_root.clone(),
            options: options.clone(),
            baseline: baseline.clone(),
            state: SandboxState::Active,
        };
        write_metadata(&sandbox_root, &metadata)?;

        Ok(Self {
            root: sandbox_root,
            source_root,
            options,
            baseline,
            state: SandboxState::Active,
        })
    }

    pub fn open(root: &Path) -> Result<Self, SandboxError> {
        let root = fs::canonicalize(root).map_err(|error| SandboxError::io(root, error))?;
        let mut metadata = read_metadata(&root)?;
        if metadata.schema_version != 1 {
            return Err(SandboxError::InvalidMetadata(format!(
                "unsupported schema version {}",
                metadata.schema_version
            )));
        }
        recover_apply_journal(&root, &mut metadata)?;
        let source_root =
            fs::canonicalize(&metadata.source_root).map_err(|error| SandboxError::io(&metadata.source_root, error))?;
        Ok(Self {
            root,
            source_root,
            options: metadata.options,
            baseline: metadata.baseline,
            state: metadata.state,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn source_root(&self) -> &Path {
        &self.source_root
    }

    pub fn workspace_root(&self) -> PathBuf {
        self.root.join("workspace")
    }

    pub fn home_root(&self) -> PathBuf {
        self.root.join("home")
    }

    pub fn temp_root(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn state(&self) -> SandboxState {
        self.state
    }

    pub fn baseline(&self) -> &WorkspaceManifest {
        &self.baseline
    }

    pub fn current_manifest(&self) -> Result<WorkspaceManifest, SandboxError> {
        WorkspaceManifest::capture(&self.workspace_root(), &self.options)
    }

    pub fn diff(&self) -> Result<WorkspaceDiff, SandboxError> {
        let current = self.current_manifest()?;
        WorkspaceDiff::compute(
            &self.root.join("baseline"),
            &self.workspace_root(),
            &self.baseline,
            &current,
        )
    }

    pub fn reset_workspace(&self) -> Result<(), SandboxError> {
        let workspace = self.workspace_root();
        if workspace.exists() {
            fs::remove_dir_all(&workspace).map_err(|error| SandboxError::io(&workspace, error))?;
        }
        copy_workspace(&self.root.join("baseline"), &workspace, &self.options)
    }

    pub fn create_apply_plan(&self) -> Result<ApplyPlan, SandboxError> {
        self.create_apply_plan_inner(None)
    }

    pub fn create_apply_plan_for(&self, paths: &[String]) -> Result<ApplyPlan, SandboxError> {
        let selected = paths
            .iter()
            .map(|path| normalize_requested_path(path))
            .collect::<Result<BTreeSet<_>, _>>()?;
        self.create_apply_plan_inner(Some(&selected))
    }

    pub fn create_verified_apply_plan(&self) -> Result<ApplyPlan, SandboxError> {
        self.require_current_verification()?;
        self.create_apply_plan()
    }

    pub fn create_verified_apply_plan_for(&self, paths: &[String]) -> Result<ApplyPlan, SandboxError> {
        self.require_current_verification()?;
        self.create_apply_plan_for(paths)
    }

    fn create_apply_plan_inner(&self, selected: Option<&BTreeSet<String>>) -> Result<ApplyPlan, SandboxError> {
        if self.state != SandboxState::Active {
            return Err(SandboxError::NotActive);
        }
        self.ensure_source_unchanged()?;
        let current = self.current_manifest()?;
        let full_diff = WorkspaceDiff::compute(
            &self.root.join("baseline"),
            &self.workspace_root(),
            &self.baseline,
            &current,
        )?;
        let diff = if let Some(selected) = selected {
            let changed = full_diff
                .changes
                .iter()
                .map(|change| change.path.as_str())
                .collect::<BTreeSet<_>>();
            if let Some(unknown) = selected.iter().find(|path| !changed.contains(path.as_str())) {
                return Err(SandboxError::UnknownChange(unknown.clone()));
            }
            WorkspaceDiff::from_changes(
                full_diff
                    .changes
                    .into_iter()
                    .filter(|change| selected.contains(&change.path))
                    .collect(),
            )
        } else {
            full_diff
        };
        if diff.is_empty() {
            return Err(SandboxError::EmptyDiff);
        }
        let plan_digest = format!(
            "sha256:{:x}",
            Sha256::digest(
                format!(
                    "{}:{}:{}:{}",
                    self.source_root.display(),
                    self.baseline.digest(),
                    current.digest(),
                    diff.digest
                )
                .as_bytes()
            )
        );
        Ok(ApplyPlan {
            source_root: self.source_root.clone(),
            baseline_digest: self.baseline.digest(),
            candidate_digest: current.digest(),
            diff,
            plan_digest,
        })
    }

    pub fn apply(&mut self, plan: &ApplyPlan) -> Result<ApplyReport, SandboxError> {
        if self.state != SandboxState::Active {
            return Err(SandboxError::NotActive);
        }
        let current = self.current_manifest()?;
        if plan.source_root != self.source_root
            || plan.baseline_digest != self.baseline.digest()
            || plan.candidate_digest != current.digest()
        {
            return Err(SandboxError::StaleApplyPlan);
        }
        self.ensure_source_unchanged()?;

        let workspace_root = self.workspace_root();
        let journal_path = self.root.join(APPLY_JOURNAL_FILE);
        if journal_path.exists() {
            return Err(SandboxError::InvalidMetadata(
                "an unfinished apply journal already exists".to_string(),
            ));
        }
        let mut journal = ApplyJournal {
            schema_version: 1,
            phase: ApplyJournalPhase::Applying,
            touched_paths: Vec::new(),
        };
        write_journal(&journal_path, &journal)?;

        let mut applied = Vec::new();
        for change in &plan.diff.changes {
            journal.touched_paths.push(change.path.clone());
            write_journal(&journal_path, &journal)?;
            if let Err(error) = apply_change(&self.source_root, &workspace_root, &change.path, change.kind) {
                rollback_paths(
                    &self.source_root,
                    &self.root.join("baseline"),
                    &self.baseline,
                    &journal.touched_paths,
                )?;
                remove_file_if_exists(&journal_path)?;
                return Err(error);
            }
            applied.push(change.path.clone());
        }

        journal.phase = ApplyJournalPhase::Committed;
        write_journal(&journal_path, &journal)?;
        self.state = SandboxState::Applied;
        let metadata = SandboxMetadata {
            schema_version: 1,
            source_root: self.source_root.clone(),
            options: self.options.clone(),
            baseline: self.baseline.clone(),
            state: self.state,
        };
        write_metadata(&self.root, &metadata)?;
        remove_file_if_exists(&journal_path)?;
        Ok(ApplyReport {
            applied_paths: applied,
            plan_digest: plan.plan_digest.clone(),
        })
    }

    pub fn discard(self) -> Result<(), SandboxError> {
        if !self.root.join("sandbox.json").is_file() {
            return Err(SandboxError::InvalidMetadata("sandbox marker is missing".to_string()));
        }
        fs::remove_dir_all(&self.root).map_err(|error| SandboxError::io(&self.root, error))
    }

    pub fn verification_state(&self) -> Result<VerificationState, SandboxError> {
        let path = self.root.join(VERIFICATION_FILE);
        if !path.is_file() {
            return Ok(VerificationState::Missing);
        }
        let bytes = fs::read(&path).map_err(|error| SandboxError::io(&path, error))?;
        let record: VerificationRecord =
            serde_json::from_slice(&bytes).map_err(|error| SandboxError::InvalidMetadata(error.to_string()))?;
        if record.schema_version != 1 {
            return Err(SandboxError::InvalidMetadata(format!(
                "unsupported verification schema version {}",
                record.schema_version
            )));
        }
        if record.revision != self.current_manifest()?.digest() {
            return Ok(VerificationState::Stale);
        }
        Ok(if record.success {
            VerificationState::Verified
        } else {
            VerificationState::Failed
        })
    }

    pub fn record_verification(
        &self,
        command: Vec<String>,
        exit_code: Option<i32>,
    ) -> Result<VerificationRecord, SandboxError> {
        if self.state != SandboxState::Active {
            return Err(SandboxError::NotActive);
        }
        let record = VerificationRecord {
            schema_version: 1,
            revision: self.current_manifest()?.digest(),
            command,
            exit_code,
            success: exit_code == Some(0),
            recorded_at_unix_secs: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        };
        write_json_synced(&self.root.join(VERIFICATION_FILE), &record)?;
        Ok(record)
    }

    pub fn execute_os_isolated(&self, command: &[String]) -> Result<ExecutionResult, SandboxError> {
        let (program, args) = command
            .split_first()
            .ok_or_else(|| SandboxError::InvalidMetadata("verification command is empty".to_string()))?;
        let sandbox = crate::bbrs::workspace_builder(&self.workspace_root(), None).build()?;
        let arg_refs = args.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(sandbox.run(program, &arg_refs)?)
    }

    fn ensure_source_unchanged(&self) -> Result<(), SandboxError> {
        let source = WorkspaceManifest::capture(&self.source_root, &self.options)?;
        if source != self.baseline {
            let paths = self.baseline.changed_paths(&source).join(", ");
            return Err(SandboxError::SourceConflict { paths });
        }
        Ok(())
    }

    fn require_current_verification(&self) -> Result<(), SandboxError> {
        let state = self.verification_state()?;
        if state == VerificationState::Verified {
            Ok(())
        } else {
            Err(SandboxError::VerificationRequired(format!("{state:?}")))
        }
    }
}

fn apply_change(source_root: &Path, workspace_root: &Path, path: &str, kind: ChangeKind) -> Result<(), SandboxError> {
    let target = relative_path(source_root, path);
    match kind {
        ChangeKind::Created | ChangeKind::Modified => {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| SandboxError::io(parent, error))?;
            }
            fs::copy(relative_path(workspace_root, path), &target).map_err(|error| SandboxError::io(&target, error))?;
        }
        ChangeKind::Deleted => {
            if target.exists() {
                fs::remove_file(&target).map_err(|error| SandboxError::io(&target, error))?;
            }
        }
    }
    Ok(())
}

fn rollback_paths(
    source_root: &Path,
    baseline_root: &Path,
    baseline: &WorkspaceManifest,
    paths: &[String],
) -> Result<(), SandboxError> {
    for path in paths {
        let target = relative_path(source_root, path);
        if baseline.files.contains_key(path) {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| SandboxError::io(parent, error))?;
            }
            fs::copy(relative_path(baseline_root, path), &target).map_err(|error| SandboxError::io(&target, error))?;
        } else if target.exists() {
            fs::remove_file(&target).map_err(|error| SandboxError::io(&target, error))?;
        }
    }
    Ok(())
}

fn normalize_requested_path(input: &str) -> Result<String, SandboxError> {
    let normalized = input.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return Err(SandboxError::InvalidRelativePath(input.to_string()));
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            std::path::Component::CurDir => {}
            _ => return Err(SandboxError::InvalidRelativePath(input.to_string())),
        }
    }
    if parts.is_empty() {
        return Err(SandboxError::InvalidRelativePath(input.to_string()));
    }
    Ok(parts.join("/"))
}

fn write_journal(path: &Path, journal: &ApplyJournal) -> Result<(), SandboxError> {
    write_json_synced(path, journal)
}

fn read_journal(path: &Path) -> Result<Option<ApplyJournal>, SandboxError> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|error| SandboxError::io(path, error))?;
    let journal: ApplyJournal =
        serde_json::from_slice(&bytes).map_err(|error| SandboxError::InvalidMetadata(error.to_string()))?;
    if journal.schema_version != 1 {
        return Err(SandboxError::InvalidMetadata(format!(
            "unsupported apply journal schema version {}",
            journal.schema_version
        )));
    }
    Ok(Some(journal))
}

fn recover_apply_journal(root: &Path, metadata: &mut SandboxMetadata) -> Result<(), SandboxError> {
    let path = root.join(APPLY_JOURNAL_FILE);
    let Some(journal) = read_journal(&path)? else {
        return Ok(());
    };
    match journal.phase {
        ApplyJournalPhase::Applying => {
            rollback_paths(
                &metadata.source_root,
                &root.join("baseline"),
                &metadata.baseline,
                &journal.touched_paths,
            )?;
            metadata.state = SandboxState::Active;
        }
        ApplyJournalPhase::Committed => {
            metadata.state = SandboxState::Applied;
        }
    }
    write_metadata(root, metadata)?;
    remove_file_if_exists(&path)?;
    Ok(())
}

fn write_metadata(root: &Path, metadata: &SandboxMetadata) -> Result<(), SandboxError> {
    let payload = serde_json::json!({
        "schema_version": metadata.schema_version,
        "source_root": metadata.source_root,
        "options": metadata.options,
        "baseline": metadata.baseline,
        "state": metadata.state,
    });
    write_json_synced(&root.join("sandbox.json"), &payload)
}

fn read_metadata(root: &Path) -> Result<SandboxMetadata, SandboxError> {
    let path = root.join("sandbox.json");
    let bytes = fs::read(&path).map_err(|error| SandboxError::io(&path, error))?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|error| SandboxError::InvalidMetadata(error.to_string()))?;
    Ok(SandboxMetadata {
        schema_version: value["schema_version"]
            .as_u64()
            .ok_or_else(|| SandboxError::InvalidMetadata("schema_version is missing".to_string()))?
            as u32,
        source_root: PathBuf::from(
            value["source_root"]
                .as_str()
                .ok_or_else(|| SandboxError::InvalidMetadata("source_root is missing".to_string()))?,
        ),
        options: serde_json::from_value(value["options"].clone())
            .map_err(|error| SandboxError::InvalidMetadata(error.to_string()))?,
        baseline: serde_json::from_value(value["baseline"].clone())
            .map_err(|error| SandboxError::InvalidMetadata(error.to_string()))?,
        state: serde_json::from_value(value["state"].clone())
            .map_err(|error| SandboxError::InvalidMetadata(error.to_string()))?,
    })
}

fn write_json_synced<T: Serialize>(path: &Path, value: &T) -> Result<(), SandboxError> {
    let bytes = serde_json::to_vec_pretty(value).expect("sandbox JSON serialization cannot fail");
    let mut file = fs::File::create(path).map_err(|error| SandboxError::io(path, error))?;
    file.write_all(&bytes).map_err(|error| SandboxError::io(path, error))?;
    file.sync_all().map_err(|error| SandboxError::io(path, error))
}

fn remove_file_if_exists(path: &Path) -> Result<(), SandboxError> {
    if path.exists() {
        fs::remove_file(path).map_err(|error| SandboxError::io(path, error))?;
    }
    Ok(())
}

fn path_is_within(path: &Path, root: &Path) -> bool {
    let path = comparable_path(path);
    let root = comparable_path(root);
    #[cfg(windows)]
    {
        let path = path.to_lowercase();
        let root = root.to_lowercase();
        path.starts_with(root.as_str())
    }
    #[cfg(not(windows))]
    {
        path.starts_with(&root)
    }
}

#[cfg(windows)]
fn comparable_path(path: &Path) -> String {
    path.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\")
}

#[cfg(not(windows))]
fn comparable_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}
