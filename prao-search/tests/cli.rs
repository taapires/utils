use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after Unix epoch")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("prao-search-test-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn scans_input_writes_fix_files_and_csv_report() {
    let temp = TestDirectory::new();
    let input = temp.path().join("input");
    let nested = input.join("nested");
    fs::create_dir_all(&nested).expect("create input directory");
    fs::write(temp.path().join("refs.txt"), "ref-A\r\nref-B\n\nref-A\n").expect("write references");
    fs::write(
        input.join("records.txt"),
        "ordinary line\nref-A appears and ref-A repeats\nref-B plus ref-A\n",
    )
    .expect("write first input file");
    fs::write(nested.join("other.log"), "other ref-B line\nno match\n")
        .expect("write second input file");

    let output = Command::new(env!("CARGO_BIN_EXE_prao-search"))
        .current_dir(temp.path())
        .stdin(Stdio::null())
        .output()
        .expect("run prao-search");

    assert!(
        output.status.success(),
        "process failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    let version_line = format!("prao-search v{}", env!("CARGO_PKG_VERSION"));
    assert!(stderr.contains(&version_line));
    assert!(stderr.contains("Search complete in "));
    assert!(stderr.contains("Files scanned: 2"));
    assert!(stderr.contains("FIX files created: 2"));
    assert!(stderr.contains("Matching lines: 3"));
    assert!(stderr.contains("Reference hits: 4"));
    assert!(!stderr.contains("Press Enter to close"));

    let report_path = stderr
        .lines()
        .find_map(|line| line.strip_prefix("Report: "))
        .map(PathBuf::from)
        .expect("report path is shown");
    let expected_report_parent =
        fs::canonicalize(temp.path()).expect("canonicalize test directory");
    assert_eq!(report_path.parent(), Some(expected_report_parent.as_path()));
    assert_timestamp_filename(&report_path);

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .from_path(&report_path)
        .expect("open CSV report");
    assert_eq!(
        reader
            .headers()
            .expect("read CSV headers")
            .iter()
            .collect::<Vec<_>>(),
        vec!["reference", "file", "line", "line_number"]
    );

    let records = reader
        .records()
        .map(|record| record.expect("read CSV record"))
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 4);

    let mut hits_by_reference = HashMap::new();
    for record in &records {
        *hits_by_reference
            .entry(record.get(0).expect("reference field"))
            .or_insert(0_u32) += 1;
    }
    assert_eq!(hits_by_reference.get("ref-A"), Some(&2));
    assert_eq!(hits_by_reference.get("ref-B"), Some(&2));

    let first_fix = temp.path().join("output").join("records.txt.FIX");
    assert_eq!(
        fs::read_to_string(first_fix).expect("read first FIX file"),
        "ref-A appears and ref-A repeats\nref-B plus ref-A\n"
    );
    let second_fix = temp.path().join("output").join("other.log.FIX");
    assert_eq!(
        fs::read_to_string(second_fix).expect("read second FIX file"),
        "other ref-B line\n"
    );
}

fn assert_timestamp_filename(path: &Path) {
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("report filename is UTF-8");
    let timestamp = filename
        .strip_prefix("prao-search-")
        .and_then(|name| name.strip_suffix(".csv"))
        .expect("report filename has expected prefix and extension");
    let (date, time) = timestamp
        .split_once('_')
        .expect("timestamp separates date and time");

    assert_eq!(date.len(), 8);
    assert_eq!(time.len(), 6);
    assert!(date.chars().all(|character| character.is_ascii_digit()));
    assert!(time.chars().all(|character| character.is_ascii_digit()));
}
