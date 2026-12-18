use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn grep_tool_finds_pattern_in_own_source() {
        let tool = GrepTool::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        let input = json!({
            "pattern": "GrepTool",
            "path": env!("CARGO_MANIFEST_DIR")
        });
        let result = tool.execute(input).await;
        assert!(!result.is_error, "grep failed: {}", result.content);
        assert!(result.content.contains("GrepTool"));
    }

    #[tokio::test]
    async fn execute_uses_cwd_for_relative_path() {
        use std::fs;
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("searchable.txt"), "unique_grep_marker_xyz").unwrap();

        let tool = GrepTool::new(tmp.path().to_path_buf());
        let input = json!({"pattern": "unique_grep_marker_xyz", "path": "."});
        let result = tool.execute(input).await;
        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(
            result.content.contains("unique_grep_marker_xyz"),
            "should find pattern, got: {}",
            result.content
        );
    }

    #[tokio::test]
    async fn broad_grep_keeps_full_output_outside_the_model_view() {
        let tmp = tempfile::tempdir().unwrap();
        let mut source = String::new();
        for line in 0..300 {
            source.push_str(&format!("needle {line} {}\n", "x".repeat(120)));
        }
        std::fs::write(tmp.path().join("large.txt"), source).unwrap();

        let tool = GrepTool::new(tmp.path().to_path_buf());
        let output = tool.execute_with_follow_up(json!({"pattern": "needle"})).await;
        let retained = output.artifact_content.expect("full grep output");
        assert!(!output.result.is_error);
        assert!(output.result.content.len() <= GREP_MODEL_RESULT_LIMIT);
        assert!(retained.len() > output.result.content.len());
        assert_eq!(retained.matches("needle ").count(), 250);
        assert_eq!(retained.lines().count(), 250);
    }

    #[test]
    fn compact_view_bounds_broad_grep_without_losing_match_counts() {
        let mut full = String::new();
        for file in 0..12 {
            for line in 0..50 {
                full.push_str(&format!(
                    "D:\\repo\\src\\file-{file}.rs:{}:needle {} {}\n",
                    line + 1,
                    line,
                    "x".repeat(160)
                ));
            }
        }

        let view = compact_grep_output(&full, Path::new("D:\\repo"));
        assert!(full.len() > GREP_MODEL_RESULT_LIMIT);
        assert!(view.len() <= GREP_MODEL_RESULT_LIMIT);
        assert!(view.contains("600 matches in 12 files"));
        assert!(view.contains("src/file-0.rs (50 matches)"));
        assert!(view.contains("representative matches from 8 of 12 files"));
        assert!(view.contains("src/file-11.rs (50 matches)"));
        let representative = view
            .split("Representative matches:\n")
            .nth(1)
            .expect("representative section");
        assert!(!representative.contains("src/file-11.rs"));
    }

    #[test]
    fn compact_view_preserves_small_results_and_normalizes_windows_paths() {
        let small = "src/lib.rs:4:needle";
        assert_eq!(compact_grep_output(small, Path::new("D:\\repo")), small);

        let mut full = String::new();
        for line in 0..500 {
            full.push_str(&format!(
                "D:\\repo\\src\\lib.rs:{}:needle {}\n",
                line + 1,
                "x".repeat(80)
            ));
        }
        let view = compact_grep_output(&full, Path::new("D:\\repo"));
        assert!(view.contains("src/lib.rs (500 matches)"));
        assert!(!view.contains("D:\\repo\\src\\lib.rs"));
    }

    #[test]
    fn compact_view_prioritizes_source_files_over_tests() {
        let mut full = String::new();
        for line in 0..120 {
            full.push_str(&format!(
                "D:\\repo\\tests\\server.unit.test.ts:{}:needle {}\n",
                line + 1,
                "x".repeat(180)
            ));
        }
        for line in 0..2 {
            full.push_str(&format!(
                "D:\\repo\\src\\server.ts:{}:needle {}\n",
                line + 1,
                "x".repeat(180)
            ));
        }

        let view = compact_grep_output(&full, Path::new("D:\\repo"));
        let source_position = view.find("  src/server.ts (2 matches)").expect("source file");
        let test_position = view
            .find("  tests/server.unit.test.ts (120 matches)")
            .expect("test file");
        assert!(source_position < test_position);
        assert!(view.contains("Representative matches:\nsrc/server.ts\n"));
    }
}
