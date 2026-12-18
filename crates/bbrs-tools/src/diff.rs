use bbrs_types::presentation::{DiffHunk, DiffLine, DiffLineKind, FileChange, FileChangeKind};
use similar::{ChangeTag, TextDiff};

const CONTEXT_LINES: usize = 3;
const MAX_PREVIEW_LINES: usize = 4_000;
const MAX_PREVIEW_BYTES: usize = 256 * 1024;
const MAX_LINE_BYTES: usize = 4 * 1024;
const MAX_MODEL_DIFF_CHARS: usize = 6000;

#[derive(Debug)]
struct FlatLine<'a> {
    kind: DiffLineKind,
    old_line: Option<u32>,
    new_line: Option<u32>,
    content: &'a str,
}

/// Build a bounded, renderer-ready change from the exact before/after text.
pub(crate) fn build_file_change(
    path: &str,
    old_text: &str,
    new_text: &str,
    kind: FileChangeKind,
) -> Option<FileChange> {
    if old_text == new_text && kind != FileChangeKind::Added {
        return None;
    }

    let diff = TextDiff::from_lines(old_text, new_text);
    let flat: Vec<FlatLine<'_>> = diff
        .iter_all_changes()
        .map(|change| FlatLine {
            kind: match change.tag() {
                ChangeTag::Equal => DiffLineKind::Context,
                ChangeTag::Insert => DiffLineKind::Addition,
                ChangeTag::Delete => DiffLineKind::Deletion,
            },
            old_line: change.old_index().map(|index| index as u32 + 1),
            new_line: change.new_index().map(|index| index as u32 + 1),
            content: strip_line_ending(change.value()),
        })
        .collect();

    let additions = flat.iter().filter(|line| line.kind == DiffLineKind::Addition).count() as u32;
    let deletions = flat.iter().filter(|line| line.kind == DiffLineKind::Deletion).count() as u32;
    let ranges = hunk_ranges(&flat);
    let mut hunks = Vec::new();
    let mut preview_lines = 0;
    let mut preview_bytes = 0;
    let mut truncated = false;

    for (mut start, end) in ranges {
        let mut hunk_lines = Vec::new();

        while start < end {
            if preview_lines == MAX_PREVIEW_LINES {
                truncated = true;
                break;
            }

            let line = &flat[start];
            let (content, content_truncated) = truncate_line(line.content);
            let line_bytes = content.len();
            if preview_bytes > 0 && preview_bytes + line_bytes > MAX_PREVIEW_BYTES {
                truncated = true;
                break;
            }

            hunk_lines.push(DiffLine {
                kind: line.kind,
                old_line: line.old_line,
                new_line: line.new_line,
                content: content.to_string(),
                content_truncated,
            });
            preview_lines += 1;
            preview_bytes += line_bytes;
            start += 1;
        }

        if hunk_lines.is_empty() {
            break;
        }

        let old_lines = hunk_lines.iter().filter(|line| line.old_line.is_some()).count() as u32;
        let new_lines = hunk_lines.iter().filter(|line| line.new_line.is_some()).count() as u32;
        let hunk_start = start - hunk_lines.len();
        let old_before = flat[..hunk_start].iter().filter(|line| line.old_line.is_some()).count() as u32;
        let new_before = flat[..hunk_start].iter().filter(|line| line.new_line.is_some()).count() as u32;

        hunks.push(DiffHunk {
            old_start: range_start(old_before, old_lines),
            old_lines,
            new_start: range_start(new_before, new_lines),
            new_lines,
            lines: hunk_lines,
        });

        if start < end {
            truncated = true;
            break;
        }
    }

    Some(FileChange {
        path: path.to_string(),
        kind,
        additions,
        deletions,
        hunks,
        truncated,
    })
}

/// Render a bounded model-facing diff after a successful file edit.
pub(crate) fn render_model_diff(change: &FileChange) -> String {
    let header = format!("Diff for {} (+{} -{})", change.path, change.additions, change.deletions);
    let mut output = header;
    let mut used = output.chars().count();
    let mut truncated = change.truncated;

    'hunks: for hunk in &change.hunks {
        let hunk_header = format!(
            "\n@@ -{},{} +{},{} @@",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        );
        if used + hunk_header.chars().count() > MAX_MODEL_DIFF_CHARS {
            truncated = true;
            break;
        }
        output.push_str(&hunk_header);
        used += hunk_header.chars().count();
        for line in &hunk.lines {
            let prefix = match line.kind {
                DiffLineKind::Addition => '+',
                DiffLineKind::Deletion => '-',
                DiffLineKind::Context => ' ',
            };
            let remaining = MAX_MODEL_DIFF_CHARS.saturating_sub(used);
            if remaining < 3 {
                truncated = true;
                break 'hunks;
            }
            output.push('\n');
            output.push(prefix);
            used += 2;
            let available = remaining.saturating_sub(2);
            let content_chars = line.content.chars().count();
            if content_chars > available {
                output.extend(line.content.chars().take(available.saturating_sub(1)));
                output.push('…');
                truncated = true;
                break 'hunks;
            }
            output.push_str(&line.content);
            used += content_chars;
            if line.content_truncated {
                truncated = true;
            }
        }
    }

    if truncated {
        output.push_str("\n[diff truncated]");
    }
    output
}

fn hunk_ranges(lines: &[FlatLine<'_>]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        if line.kind == DiffLineKind::Context {
            continue;
        }

        let start = index.saturating_sub(CONTEXT_LINES);
        let end = (index + CONTEXT_LINES + 1).min(lines.len());
        match ranges.last_mut() {
            Some((_, last_end)) if start <= *last_end => *last_end = (*last_end).max(end),
            _ => ranges.push((start, end)),
        }
    }

    ranges
}

fn strip_line_ending(value: &str) -> &str {
    let value = value.strip_suffix('\n').unwrap_or(value);
    value.strip_suffix('\r').unwrap_or(value)
}

fn truncate_line(content: &str) -> (&str, bool) {
    if content.len() <= MAX_LINE_BYTES {
        return (content, false);
    }

    let mut end = MAX_LINE_BYTES;
    while !content.is_char_boundary(end) {
        end -= 1;
    }
    (&content[..end], true)
}

fn range_start(lines_before: u32, lines_in_range: u32) -> u32 {
    if lines_in_range == 0 {
        lines_before
    } else {
        lines_before + 1
    }
}

#[cfg(test)]
#[path = "diff_test.rs"]
mod diff_test;
