use std::fs;
use std::sync::{Arc, RwLock};

use bbrs_config::file_cache::FileCacheConfig;
use bbrs_tools::Tool;
use bbrs_tools::file_cache::FileStateCache;
use bbrs_tools::read::ReadTool;
use serde_json::json;
use tempfile::tempdir;

#[tokio::test]
async fn partial_and_overlapping_reads_emit_structured_line_observations() {
    let directory = tempdir().expect("workspace");
    let path = directory.path().join("sample.txt");
    fs::write(&path, (1..=10).map(|line| format!("line-{line}\n")).collect::<String>()).expect("write sample");
    let tool = ReadTool::new(Some(Arc::new(RwLock::new(FileStateCache::new(
        &FileCacheConfig::default(),
    )))));

    let first_input = json!({"file_path": path, "offset": 2, "limit": 4});
    let first = tool.execute(first_input.clone()).await;
    let first_observation = tool.read_observation(&first_input, &first).expect("first observation");
    assert_eq!(first_observation.path, path.to_string_lossy());
    assert_eq!((first_observation.start_line, first_observation.end_line), (3, 6));
    assert_eq!(first_observation.total_lines, 10);
    assert!(!first_observation.file_version.is_empty());

    let overlap_input = json!({"file_path": path, "offset": 4, "limit": 2});
    let overlap = tool.execute(overlap_input.clone()).await;
    let overlap_observation = tool
        .read_observation(&overlap_input, &overlap)
        .expect("overlap observation");
    assert_eq!((overlap_observation.start_line, overlap_observation.end_line), (5, 6));
    assert_eq!(overlap_observation.file_version, first_observation.file_version);
}
