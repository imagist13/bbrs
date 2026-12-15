use bbrs_types::presentation::{DiffLineKind, FileChangeKind};

use super::{MAX_PREVIEW_LINES, build_file_change};

#[test]
fn added_file_has_complete_line_numbers() {
    let change = build_file_change("new.rs", "", "one\ntwo\n", FileChangeKind::Added).unwrap();

    assert_eq!(change.additions, 2);
    assert_eq!(change.deletions, 0);
    assert_eq!(change.hunks[0].old_lines, 0);
    assert_eq!(change.hunks[0].new_start, 1);
    assert_eq!(change.hunks[0].new_lines, 2);
    assert_eq!(change.hunks[0].lines[1].new_line, Some(2));
    assert_eq!(change.hunks[0].lines[1].content, "two");
}

#[test]
fn modification_preserves_context_and_removes_line_endings() {
    let old = "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n";
    let new = "one\r\ntwo changed\r\nthree\r\nfour\r\nfive\r\n";
    let change = build_file_change("file.txt", old, new, FileChangeKind::Modified).unwrap();

    assert_eq!(change.additions, 1);
    assert_eq!(change.deletions, 1);
    let lines = &change.hunks[0].lines;
    assert!(lines.iter().all(|line| !line.content.ends_with('\r')));
    assert!(lines.iter().any(|line| line.kind == DiffLineKind::Context));
}

#[test]
fn distant_changes_are_split_into_annotated_hunks() {
    let old: String = (1..=30).map(|line| format!("line {line}\n")).collect();
    let new = old
        .replace("line 2\n", "changed 2\n")
        .replace("line 29\n", "changed 29\n");
    let change = build_file_change("file.txt", &old, &new, FileChangeKind::Modified).unwrap();

    assert_eq!(change.hunks.len(), 2);
    assert_eq!(change.hunks[0].lines[0].old_line, Some(1));
    assert!(change.hunks[1].lines[0].old_line.unwrap() > 20);
}

#[test]
fn unchanged_text_has_no_presentation() {
    assert!(build_file_change("same.txt", "same\n", "same\n", FileChangeKind::Modified).is_none());
}

#[test]
fn empty_added_file_is_still_a_change() {
    let change = build_file_change("empty.txt", "", "", FileChangeKind::Added).unwrap();

    assert_eq!(change.kind, FileChangeKind::Added);
    assert!(change.hunks.is_empty());
}

#[test]
fn large_changes_keep_full_counts_but_bound_the_preview() {
    let new: String = (0..MAX_PREVIEW_LINES + 10)
        .map(|line| format!("line {line}\n"))
        .collect();
    let change = build_file_change("large.txt", "", &new, FileChangeKind::Added).unwrap();

    assert_eq!(change.additions, MAX_PREVIEW_LINES as u32 + 10);
    assert!(change.truncated);
    assert_eq!(
        change.hunks.iter().map(|hunk| hunk.lines.len()).sum::<usize>(),
        MAX_PREVIEW_LINES
    );
}
