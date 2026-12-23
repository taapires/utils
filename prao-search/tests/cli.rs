use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after Unix epoch")
            .as_nanos();
        let sequence = TEMP_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "prao-search-test-{}-{nonce}-{sequence}",
            std::process::id()
        ));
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

    let output = run_search(temp.path());

    assert!(
        output.status.success(),
        "process failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8_lossy(&output.stderr);
    let version_line = format!("prao-search  v{}", env!("CARGO_PKG_VERSION"));
    assert!(stderr.contains(&version_line));
    assert!(stderr.contains("Search complete in "));
    assert_eq!(summary_value(&stderr, "Files scanned"), Some("2"));
    assert_eq!(summary_value(&stderr, "FIX files created"), Some("2"));
    assert_eq!(summary_value(&stderr, "Matching lines"), Some("3"));
    assert_eq!(summary_value(&stderr, "Reference hits"), Some("4"));
    assert!(!stderr.contains("Press Enter to exit"));

    let report_path = stderr
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("Report "))
        .map(|name| {
            fs::canonicalize(temp.path())
                .expect("canonicalize test directory")
                .join(name.trim())
        })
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
    assert!(records.iter().all(|record| {
        let line = record.get(2).expect("line field");
        !line.contains('\r') && !line.contains('\n')
    }));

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

#[test]
fn reports_when_refs_file_is_missing() {
    let temp = TestDirectory::new();
    fs::create_dir(temp.path().join("input")).expect("create input directory");

    let output = run_search(temp.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("Required file 'refs.txt' was not found"));
    assert!(stderr.contains("Place refs.txt in the folder from which you run prao-search.exe"));
}

#[test]
fn reports_when_input_folder_is_missing() {
    let temp = TestDirectory::new();
    fs::write(temp.path().join("refs.txt"), "ref-A\n").expect("write references");

    let output = run_search(temp.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("Required folder 'input' was not found"));
    assert!(stderr.contains("Create an 'input' folder next to refs.txt"));
}

#[test]
fn reports_when_input_folder_has_no_files() {
    let temp = TestDirectory::new();
    fs::write(temp.path().join("refs.txt"), "ref-A\n").expect("write references");
    fs::create_dir(temp.path().join("input")).expect("create input directory");

    let output = run_search(temp.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("No files were found in"));
    assert!(stderr.contains("Add text files to the input folder (subfolders are searched too)"));
}

fn run_search(working_dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_prao-search"))
        .current_dir(working_dir)
        .stdin(Stdio::null())
        .output()
        .expect("run prao-search")
}

fn summary_value<'a>(output: &'a str, label: &str) -> Option<&'a str> {
    output
        .lines()
        .find_map(|line| line.trim_start().strip_prefix(label).map(str::trim))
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
