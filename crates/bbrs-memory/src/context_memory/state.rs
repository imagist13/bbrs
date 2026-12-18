use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::error::ContextMemoryResult;
use super::model::{ContextChange, ContextEntry, ContextHash, ContextKey, ContextScope};

const STATE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextMemoryState {
    version: u32,
    initialized: bool,
    epoch: u64,
    epoch_start_seq: u64,
    through_seq: u64,
    initial: BTreeMap<ContextKey, ContextEntry>,
    current: BTreeMap<ContextKey, ContextEntry>,
}

impl Default for ContextMemoryState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            initialized: false,
            epoch: 0,
            epoch_start_seq: 0,
            through_seq: 0,
            initial: BTreeMap::new(),
            current: BTreeMap::new(),
        }
    }
}

impl ContextMemoryState {
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn initial(&self) -> &BTreeMap<ContextKey, ContextEntry> {
        &self.initial
    }

    pub fn current(&self) -> &BTreeMap<ContextKey, ContextEntry> {
        &self.current
    }

    pub(super) fn initialize(&mut self, observed: BTreeMap<ContextKey, ContextEntry>, seq: u64) {
        self.initialized = true;
        self.epoch = 1;
        self.epoch_start_seq = seq;
        self.through_seq = seq;
        self.initial = observed.clone();
        self.current = observed;
    }

    pub(super) fn apply(&mut self, observed: BTreeMap<ContextKey, ContextEntry>, seq: u64) -> Vec<ContextChange> {
        let mut changes = Vec::new();

        for (key, entry) in &observed {
            if self.current.get(key) != Some(entry) {
                changes.push(ContextChange::Upsert {
                    key: key.clone(),
                    scope: entry.scope,
                    hash: entry.hash.clone(),
                });
            }
        }
        for key in self.current.keys() {
            if !observed.contains_key(key) {
                changes.push(ContextChange::Remove { key: key.clone() });
            }
        }

        self.current = observed;
        self.through_seq = seq;
        changes
    }

    pub fn begin_epoch(&mut self, seq: u64) {
        if !self.initialized {
            return;
        }
        self.epoch = self.epoch.saturating_add(1);
        self.epoch_start_seq = seq;
        self.through_seq = seq;
        self.initial = self.current.clone();
    }

    pub fn rewind_to_initial(&mut self) {
        self.current = self.initial.clone();
        self.through_seq = self.epoch_start_seq;
    }

    pub fn replay_upsert(&mut self, key: &str, scope: &str, hash: &str, seq: u64) -> ContextMemoryResult<()> {
        let key = ContextKey::new(key)?;
        let scope = ContextScope::parse(scope)?;
        let hash = ContextHash::parse(hash)?;
        self.current.insert(key, ContextEntry { scope, hash });
        self.through_seq = seq;
        Ok(())
    }

    pub fn replay_remove(&mut self, key: &str, seq: u64) -> ContextMemoryResult<()> {
        let key = ContextKey::new(key)?;
        self.current.remove(&key);
        self.through_seq = seq;
        Ok(())
    }
}
