use std::collections::HashMap;

use bbrs_types::message::ContentBlock;

pub(super) struct InspectionTracker {
    seen: HashMap<(String, String), usize>,
    warnings: Vec<String>,
}

impl InspectionTracker {
    pub(super) fn new() -> Self {
        Self {
            seen: HashMap::new(),
            warnings: Vec::new(),
        }
    }

    pub(super) fn reset(&mut self) {
        self.seen.clear();
        self.warnings.clear();
    }

    pub(super) fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub(super) fn observe(&mut self, calls: &[ContentBlock], successful: &HashMap<&str, bool>) {
        for call in calls {
            let ContentBlock::ToolUse { id, name, input, .. } = call else {
                continue;
            };
            if !matches!(name.as_str(), "Read" | "Grep" | "Glob") || successful.get(id.as_str()) != Some(&false) {
                continue;
            }
            let signature = serde_json::to_string(input).unwrap_or_default();
            let count = self.seen.entry((name.clone(), signature)).or_default();
            *count += 1;
            if *count == 2 {
                let label = input
                    .get("file_path")
                    .or_else(|| input.get("path"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("<unspecified>");
                self.warnings.push(format!(
                    "{name} already completed successfully twice with identical arguments for `{label}`."
                ));
            }
        }
    }
}
