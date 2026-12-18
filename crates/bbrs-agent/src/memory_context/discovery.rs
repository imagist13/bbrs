use std::fs;
use std::path::{Path, PathBuf};

use bbrs_memory::context_memory::{ContextMemoryError, ContextMemoryResult, ContextScope, ContextSource};

use crate::agents_md;

pub(crate) fn discover_context_sources(
    workspace: &Path,
    memory_dir: Option<&Path>,
) -> ContextMemoryResult<Vec<ContextSource>> {
    let mut sources = discover_instruction_sources(workspace)?;
    sources.extend(discover_memory_sources(memory_dir)?);
    Ok(sources)
}

fn discover_instruction_sources(workspace: &Path) -> ContextMemoryResult<Vec<ContextSource>> {
    let files = agents_md::collect_workspace_agents_md(&workspace.to_string_lossy());
    let mut sources = Vec::with_capacity(files.len());
    for file in files {
        let key = if file.is_global {
            "instruction/global".to_string()
        } else {
            format!("instruction/project/{}", normalize_path(&file.path))
        };
        let scope = if file.is_global {
            ContextScope::User
        } else {
            ContextScope::Project
        };
        let content = scoped_instruction_content(workspace, &file);
        sources.push(ContextSource::new(key, scope, content)?);
    }
    Ok(sources)
}

fn scoped_instruction_content(workspace: &Path, file: &agents_md::AgentsMdFile) -> String {
    let Ok(relative) = file.path.strip_prefix(workspace) else {
        return file.content.clone();
    };
    let Some(parent) = relative.parent() else {
        return file.content.clone();
    };
    if parent.as_os_str().is_empty() {
        return file.content.clone();
    }
    format!(
        "These instructions apply to files under `{}/`.\n\n{}",
        normalize_path(parent),
        file.content
    )
}

fn discover_memory_sources(memory_dir: Option<&Path>) -> ContextMemoryResult<Vec<ContextSource>> {
    let Some(memory_dir) = memory_dir else {
        return Ok(Vec::new());
    };
    if !memory_dir.exists() {
        return Ok(Vec::new());
    }

    let mut paths = Vec::new();
    collect_markdown_files(memory_dir, &mut paths)?;
    paths.sort();

    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        let relative = path.strip_prefix(memory_dir).map_err(|error| {
            ContextMemoryError::InvalidState(format!(
                "memory path {} is outside {}: {error}",
                path.display(),
                memory_dir.display()
            ))
        })?;
        let key = context_key(relative);
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => return Err(ContextMemoryError::Io { path, source }),
        };
        if content.trim().is_empty() {
            continue;
        }
        let scope = context_scope(relative);
        sources.push(ContextSource::new(key, scope, content)?);
    }
    Ok(sources)
}

fn collect_markdown_files(directory: &Path, paths: &mut Vec<PathBuf>) -> ContextMemoryResult<()> {
    let entries = fs::read_dir(directory).map_err(|source| ContextMemoryError::Io {
        path: directory.to_path_buf(),
        source,
    })?;
    let mut entries: Vec<_> =
        entries
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|source| ContextMemoryError::Io {
                path: directory.to_path_buf(),
                source,
            })?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type().map_err(|source| ContextMemoryError::Io {
            path: path.clone(),
            source,
        })?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_markdown_files(&path, paths)?;
        } else if file_type.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            paths.push(path);
        }
    }
    Ok(())
}

fn context_key(relative: &Path) -> String {
    format!("memory/{}", normalize_path(relative))
}

fn context_scope(relative: &Path) -> ContextScope {
    let user_scoped = relative
        .components()
        .next()
        .is_some_and(|component| component.as_os_str().to_string_lossy().starts_with("user"));
    if user_scoped {
        ContextScope::User
    } else {
        ContextScope::Project
    }
}

fn normalize_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
