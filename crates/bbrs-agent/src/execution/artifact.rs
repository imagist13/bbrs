use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Stable metadata reference to an immutable tool or runtime output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRef {
    pub id: String,
    pub digest: String,
    pub size_bytes: u64,
    pub summary: String,
}

/// Content-addressed evidence retained independently of the model context.
///
/// Context compaction may remove an artifact from a request, but never from
/// this store. A later projection can therefore re-materialize the same fact
/// without invoking the producing tool again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    #[serde(flatten)]
    pub reference: ArtifactRef,
    pub content: String,
    /// Smaller representation safe to materialize in model context. The full
    /// `content` remains available to the runtime and future retrieval tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_content: Option<String>,
}

impl Artifact {
    pub(crate) fn model_text(&self) -> &str {
        self.model_content.as_deref().unwrap_or(&self.content)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArtifactStore {
    artifacts: BTreeMap<String, Artifact>,
}

impl ArtifactStore {
    pub fn store_text(&mut self, content: &str) -> ArtifactRef {
        let digest = format!("sha256:{:x}", Sha256::digest(content.as_bytes()));
        let id = format!("artifact:{digest}");
        self.artifacts.entry(id.clone()).or_insert_with(|| Artifact {
            reference: ArtifactRef {
                id: id.clone(),
                digest,
                size_bytes: content.len() as u64,
                summary: summarize(content),
            },
            content: content.to_string(),
            model_content: None,
        });
        self.reference(&id).expect("newly inserted artifact must exist").clone()
    }

    /// Store the complete output while giving model projections a bounded view.
    ///
    /// Both strings participate in the identity so two calls with the same
    /// model summary but different retained evidence remain distinct.
    pub(crate) fn store_text_with_view(&mut self, content: &str, model_content: &str) -> ArtifactRef {
        if content == model_content {
            return self.store_text(content);
        }

        let mut hasher = Sha256::new();
        hasher.update((content.len() as u64).to_le_bytes());
        hasher.update(content.as_bytes());
        hasher.update((model_content.len() as u64).to_le_bytes());
        hasher.update(model_content.as_bytes());
        let digest = format!("sha256:{:x}", hasher.finalize());
        let id = format!("artifact:{digest}");
        self.artifacts.entry(id.clone()).or_insert_with(|| Artifact {
            reference: ArtifactRef {
                id: id.clone(),
                digest,
                size_bytes: content.len() as u64,
                summary: summarize(model_content),
            },
            content: content.to_string(),
            model_content: Some(model_content.to_string()),
        });
        self.reference(&id).expect("newly inserted artifact must exist").clone()
    }

    pub fn get(&self, id: &str) -> Option<&Artifact> {
        self.artifacts.get(id)
    }

    fn reference(&self, id: &str) -> Option<&ArtifactRef> {
        self.artifacts.get(id).map(|artifact| &artifact.reference)
    }

    pub fn len(&self) -> usize {
        self.artifacts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.artifacts.is_empty()
    }
}

fn summarize(content: &str) -> String {
    const LIMIT: usize = 160;
    let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut summary: String = normalized.chars().take(LIMIT).collect();
    if normalized.chars().count() > LIMIT {
        summary.push('…');
    }
    summary
}

#[cfg(test)]
#[path = "artifact_test.rs"]
mod artifact_test;
