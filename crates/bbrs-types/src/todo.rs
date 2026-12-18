use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_TODO_ITEMS: usize = 50;
const MAX_TODO_CONTENT_CHARS: usize = 500;
const MAX_ACTIVE_FORM_CHARS: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
    Blocked,
}

impl TodoStatus {
    pub fn checkbox(self) -> &'static str {
        match self {
            Self::Pending => "[ ]",
            Self::InProgress => "[>]",
            Self::Completed => "[x]",
            Self::Blocked => "[!]",
        }
    }

    pub fn is_unfinished(self) -> bool {
        matches!(self, Self::Pending | Self::InProgress)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub content: String,
    pub status: TodoStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}

/// Explicit work plan maintained by the model.
///
/// An empty list means no committed work items. The runtime never invents
/// items: final-answer validation only activates after the model has chosen
/// to publish unfinished work here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TodoList {
    items: Vec<TodoItem>,
}

impl TodoList {
    pub fn parse_input(input: &Value) -> Result<Self, String> {
        let values = input
            .get("todos")
            .and_then(Value::as_array)
            .ok_or_else(|| "Missing required parameter: todos (array)".to_string())?;
        if values.len() > MAX_TODO_ITEMS {
            return Err(format!("Todo list may contain at most {MAX_TODO_ITEMS} items"));
        }

        let mut items = Vec::with_capacity(values.len());
        let mut in_progress = 0usize;
        for (index, value) in values.iter().enumerate() {
            let content = value
                .get("content")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|content| !content.is_empty())
                .ok_or_else(|| format!("todos[{index}].content must be a non-empty string"))?;
            if content.chars().count() > MAX_TODO_CONTENT_CHARS {
                return Err(format!(
                    "todos[{index}].content exceeds {MAX_TODO_CONTENT_CHARS} characters"
                ));
            }
            let status = value
                .get("status")
                .cloned()
                .ok_or_else(|| format!("todos[{index}].status is required"))
                .and_then(|status| {
                    serde_json::from_value::<TodoStatus>(status).map_err(|_| {
                        format!("todos[{index}].status must be pending, in_progress, completed, or blocked")
                    })
                })?;
            if status == TodoStatus::InProgress {
                in_progress += 1;
            }
            let active_form = value
                .get("active_form")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            if active_form
                .as_ref()
                .is_some_and(|form| form.chars().count() > MAX_ACTIVE_FORM_CHARS)
            {
                return Err(format!(
                    "todos[{index}].active_form exceeds {MAX_ACTIVE_FORM_CHARS} characters"
                ));
            }
            items.push(TodoItem {
                content: content.to_string(),
                status,
                active_form,
            });
        }
        if in_progress > 1 {
            return Err("At most one todo item may be in_progress".to_string());
        }
        Ok(Self { items })
    }

    pub fn items(&self) -> &[TodoItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn unfinished(&self) -> impl Iterator<Item = &TodoItem> {
        self.items.iter().filter(|item| item.status.is_unfinished())
    }

    pub fn has_unfinished(&self) -> bool {
        self.unfinished().next().is_some()
    }

    pub fn render(&self) -> String {
        if self.items.is_empty() {
            return "Todo list cleared.".to_string();
        }
        self.render_lines().join("\n")
    }

    pub fn render_context(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        let mut lines = vec!["# Active todo list".to_string()];
        lines.extend(self.render_lines());
        lines.join("\n")
    }

    fn render_lines(&self) -> Vec<String> {
        let mut lines = Vec::with_capacity(self.items.len() + 1);
        let unfinished = self.unfinished().count();
        lines.push(format!("Todo list updated ({} unfinished).", unfinished));
        for item in &self.items {
            let label = if item.status == TodoStatus::InProgress {
                item.active_form.as_deref().unwrap_or(&item.content)
            } else {
                &item.content
            };
            lines.push(format!("{} {}", item.status.checkbox(), label));
        }
        lines
    }
}
