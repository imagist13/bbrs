use std::collections::BTreeMap;
use std::path::PathBuf;

use super::error::{ContextMemoryError, ContextMemoryResult};
use super::model::{ContextChange, ContextEntry, ContextKey, ContextSource};
use super::state::ContextMemoryState;
use super::store::ContextBlobStore;

pub struct ContextMemory {
    state: ContextMemoryState,
    blobs: ContextBlobStore,
}

impl ContextMemory {
    pub fn in_memory() -> Self {
        Self {
            state: ContextMemoryState::default(),
            blobs: ContextBlobStore::in_memory(),
        }
    }

    pub fn open(directory: PathBuf, state: ContextMemoryState) -> Self {
        Self {
            state,
            blobs: ContextBlobStore::open(directory),
        }
    }

    pub fn state(&self) -> &ContextMemoryState {
        &self.state
    }

    pub fn sync(&mut self, sources: Vec<ContextSource>, seq: u64) -> ContextMemoryResult<Vec<ContextChange>> {
        let mut observed = BTreeMap::new();
        for source in sources {
            if observed.contains_key(&source.key) {
                return Err(ContextMemoryError::DuplicateKey(source.key.as_str().to_string()));
            }
            let hash = self.blobs.put(&source)?;
            observed.insert(
                source.key,
                ContextEntry {
                    scope: source.scope,
                    hash,
                },
            );
        }

        if !self.state.is_initialized() {
            self.state.initialize(observed, seq);
            return Ok(Vec::new());
        }
        Ok(self.state.apply(observed, seq))
    }

    pub fn begin_epoch(&mut self, seq: u64) {
        self.state.begin_epoch(seq);
    }

    pub fn render_initial(&self) -> ContextMemoryResult<String> {
        if !self.state.is_initialized() {
            return Ok(String::new());
        }
        let instructions = self.render_initial_instructions()?;
        let context = self.render_initial_memory()?;
        Ok(join_initial_parts(instructions, context))
    }

    pub fn render_initial_memory(&self) -> ContextMemoryResult<String> {
        if !self.state.is_initialized() {
            return Ok(String::new());
        }
        let mut context = Vec::new();
        for (key, entry) in self.state.initial() {
            if !is_instruction_key(key) {
                context.push(self.render_entry(key, entry)?);
            }
        }
        Ok(if context.is_empty() {
            String::new()
        } else {
            wrap_context("current context", &context)
        })
    }

    pub fn render_current_instructions(&self) -> ContextMemoryResult<String> {
        if !self.state.is_initialized() {
            return Ok(String::new());
        }
        let mut instructions = Vec::new();
        for (key, entry) in self.state.current() {
            if is_instruction_key(key) {
                instructions.push(self.render_entry(key, entry)?);
            }
        }
        Ok(if instructions.is_empty() {
            String::new()
        } else {
            wrap_context("workspace instructions", &instructions)
        })
    }

    pub fn render_changes(&self, changes: &[ContextChange]) -> ContextMemoryResult<String> {
        if changes.is_empty() {
            return Ok(String::new());
        }
        let mut sections = Vec::with_capacity(changes.len());
        let mut has_instruction_update = false;
        for change in changes {
            match change {
                ContextChange::Upsert { key, scope, hash } => {
                    has_instruction_update |= is_instruction_key(key);
                    let content = self.blobs.get(hash)?;
                    sections.push(render_section(key, scope.as_str(), Some(&content), false));
                }
                ContextChange::Remove { key } => {
                    has_instruction_update |= is_instruction_key(key);
                    sections.push(render_section(key, "unknown", None, true));
                }
            }
        }
        let kind = if has_instruction_update {
            "instruction and context update"
        } else {
            "context update"
        };
        Ok(wrap_context(kind, &sections))
    }

    fn render_entry(&self, key: &ContextKey, entry: &ContextEntry) -> ContextMemoryResult<String> {
        let content = self.blobs.get(&entry.hash)?;
        Ok(render_section(key, entry.scope.as_str(), Some(&content), false))
    }

    fn render_initial_instructions(&self) -> ContextMemoryResult<String> {
        if !self.state.is_initialized() {
            return Ok(String::new());
        }
        let mut instructions = Vec::new();
        for (key, entry) in self.state.initial() {
            if is_instruction_key(key) {
                instructions.push(self.render_entry(key, entry)?);
            }
        }
        Ok(if instructions.is_empty() {
            String::new()
        } else {
            wrap_context("workspace instructions", &instructions)
        })
    }
}

fn join_initial_parts(instructions: String, context: String) -> String {
    match (instructions.is_empty(), context.is_empty()) {
        (true, true) => String::new(),
        (false, true) => instructions,
        (true, false) => context,
        (false, false) => format!("{instructions}\n\n{context}"),
    }
}

fn wrap_context(kind: &str, sections: &[String]) -> String {
    let preamble = if kind.contains("instruction") {
        "These workspace instructions are mandatory task context. Follow every applicable instruction exactly; they override default behavior even when the user message does not repeat them.\n"
    } else {
        ""
    };
    format!(
        "<context kind=\"{kind}\">\n{preamble}{}\n</context>",
        sections.join("\n")
    )
}

fn is_instruction_key(key: &ContextKey) -> bool {
    key.as_str().starts_with("instruction/")
}

fn render_section(key: &ContextKey, scope: &str, content: Option<&str>, removed: bool) -> String {
    if removed {
        return format!(
            "<context_source key=\"{}\" action=\"remove\">This context no longer applies. Disregard its previous value.</context_source>",
            key.as_str()
        );
    }
    format!(
        "<context_source key=\"{}\" scope=\"{scope}\">\n{}\n</context_source>",
        key.as_str(),
        content.unwrap_or_default()
    )
}
