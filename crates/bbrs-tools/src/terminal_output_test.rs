use super::*;

#[test]
fn collapses_carriage_return_progress_frames() {
    let mut filter = TerminalOutputFilter::new();
    let mut output = filter.feed(b"frame 1\rframe 2\rfinal frame\n");
    output.push_str(&filter.finish());

    assert_eq!(output, "final frame\n");
}

#[test]
fn preserves_windows_line_endings_and_strips_ansi_controls() {
    let mut filter = TerminalOutputFilter::new();
    let mut output = filter.feed(b"\x1b[32mgreen\x1b[0m\r\nsecond line\r\n");
    output.push_str(&filter.finish());

    assert_eq!(output, "green\nsecond line\n");
}

#[test]
fn keeps_control_sequences_split_across_stream_chunks() {
    let mut filter = TerminalOutputFilter::new();
    let mut output = filter.feed(b"before\x1b[3");
    output.push_str(&filter.feed(b"1mafter\n"));
    output.push_str(&filter.finish());

    assert_eq!(output, "beforeafter\n");
}

#[test]
fn collapses_cursor_position_and_erase_progress_redraws() {
    let mut filter = TerminalOutputFilter::new();
    let output = filter.feed(
        b"\x1b[?25l|\no  Discovering skills...\x1b[1G\x1b[JO  Discovering skills...\x1b[1G\x1b[Jo  No skills found\n\x1b[?25h|\n",
    );
    let output = format!("{output}{}\n", filter.finish());

    assert!(output.contains("o  No skills found"));
    assert!(!output.contains("Discovering skills"));
}
