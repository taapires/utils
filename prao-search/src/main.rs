use aho_corasick::{AhoCorasickBuilder, MatchKind};
use chrono::Local;
use std::collections::HashSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use walkdir::WalkDir;

fn main() {
    let wait_for_enter = io::stdin().is_terminal();
    let result = run();

    if let Err(err) = &result {
        eprintln!("\nError: {err}");
    }

    if wait_for_enter {
        eprintln!("\nPress Enter to close...");
        let mut input = String::new();
        let _ = io::stdin().lock().read_line(&mut input);
    }

    if result.is_err() {
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    eprintln!("prao-search v{}", env!("CARGO_PKG_VERSION"));

    let working_dir = env::current_dir()?;
    let references_path = working_dir.join("refs.txt");
    let input_dir = fs::canonicalize(working_dir.join("input"))?;
    let output_dir = working_dir.join("output");

    let references = load_references(&references_path)?;
    if references.is_empty() {
        return Err("refs.txt contains no non-empty references".into());
    }

    let patterns: Vec<&[u8]> = references.iter().map(|s| s.as_bytes()).collect();
    let matcher = AhoCorasickBuilder::new()
        .match_kind(MatchKind::Standard)
        .build(patterns)?;

    let (report_path, report_file) = create_report_file(&working_dir)?;
    fs::create_dir_all(&output_dir)?;
    let mut report = csv::WriterBuilder::new()
        .delimiter(b';')
        .from_writer(BufWriter::new(report_file));
    report.write_record(["reference", "file", "line", "line_number"])?;

    eprintln!("References loaded: {}", references.len());
    eprintln!("Searching: {}", input_dir.display());
    eprintln!("Report: {}", report_path.display());
    eprintln!("FIX output: {}", output_dir.display());

    let mut stats = SearchStats::default();
    let mut progress = ProgressReporter::new();
    for entry in WalkDir::new(&input_dir).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }

        let path = entry.path();
        if path == report_path {
            continue;
        }

        let file_stats = scan_file(
            path,
            &input_dir,
            &output_dir,
            stats.files_scanned,
            &matcher,
            &references,
            &mut progress,
            &mut report,
        )?;
        stats.files_scanned += 1;
        if file_stats.matching_lines > 0 {
            stats.files_with_matches += 1;
        }
        stats.bytes_scanned += file_stats.bytes_scanned;
        stats.lines_scanned += file_stats.lines_scanned;
        stats.matching_lines += file_stats.matching_lines;
        stats.reference_hits += file_stats.reference_hits;
    }

    report.flush()?;
    progress.finish_line()?;
    print_summary(&stats, started.elapsed(), &report_path, &output_dir);
    Ok(())
}

fn load_references(path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(path)?;
    let mut unique = HashSet::new();
    let mut references = Vec::new();

    for line in BufReader::new(file).lines() {
        let mut line = line?;
        if line.ends_with('\r') {
            line.pop();
        }
        if !line.is_empty() && unique.insert(line.clone()) {
            references.push(line);
        }
    }

    Ok(references)
}

fn scan_file(
    path: &Path,
    input_dir: &Path,
    output_dir: &Path,
    files_completed: u64,
    matcher: &aho_corasick::AhoCorasick,
    references: &[String],
    progress: &mut ProgressReporter,
    report: &mut csv::Writer<BufWriter<File>>,
) -> Result<FileStats, Box<dyn std::error::Error>> {
    let file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut input = BufReader::with_capacity(1024 * 1024, file);
    let mut line = Vec::with_capacity(64 * 1024);
    let mut line_number = 0_u64;
    let mut fix: Option<BufWriter<File>> = None;
    let mut stats = FileStats::default();

    progress.update(
        files_completed,
        path,
        input_dir,
        file_size,
        &stats,
        files_completed == 0,
    )?;

    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        line_number += 1;
        stats.bytes_scanned += line.len() as u64;
        stats.lines_scanned += 1;

        let mut matched: Vec<usize> = matcher
            .find_overlapping_iter(&line)
            .map(|found| found.pattern().as_usize())
            .collect();
        if matched.is_empty() {
            progress.update(files_completed, path, input_dir, file_size, &stats, false)?;
            continue;
        }
        matched.sort_unstable();
        matched.dedup();
        stats.matching_lines += 1;
        stats.reference_hits += matched.len() as u64;

        if fix.is_none() {
            let fix_path = fix_path_for(path, output_dir)?;
            fix = Some(BufWriter::new(File::create(fix_path)?));
        }
        fix.as_mut().expect("FIX criado acima").write_all(&line)?;

        let file_name = path.to_string_lossy();
        let line_text = String::from_utf8_lossy(&line);
        let line_number_text = line_number.to_string();
        for pattern_id in matched {
            report.write_record([
                references[pattern_id].as_str(),
                file_name.as_ref(),
                line_text.as_ref(),
                line_number_text.as_str(),
            ])?;
        }

        progress.update(files_completed, path, input_dir, file_size, &stats, false)?;
    }

    if let Some(mut output) = fix {
        output.flush()?;
    }
    progress.update(files_completed, path, input_dir, file_size, &stats, true)?;
    Ok(stats)
}

#[derive(Default)]
struct FileStats {
    bytes_scanned: u64,
    lines_scanned: u64,
    matching_lines: u64,
    reference_hits: u64,
}

#[derive(Default)]
struct SearchStats {
    files_scanned: u64,
    files_with_matches: u64,
    bytes_scanned: u64,
    lines_scanned: u64,
    matching_lines: u64,
    reference_hits: u64,
}

struct ProgressReporter {
    enabled: bool,
    last_update: Instant,
    active_line: bool,
}

impl ProgressReporter {
    fn new() -> Self {
        Self {
            enabled: io::stderr().is_terminal(),
            last_update: Instant::now(),
            active_line: false,
        }
    }

    fn update(
        &mut self,
        files_completed: u64,
        path: &Path,
        input_dir: &Path,
        file_size: u64,
        stats: &FileStats,
        force: bool,
    ) -> io::Result<()> {
        if !self.enabled || (!force && self.last_update.elapsed() < Duration::from_secs(1)) {
            return Ok(());
        }

        let percent = if file_size == 0 {
            100
        } else {
            ((stats.bytes_scanned as f64 / file_size as f64) * 100.0).clamp(0.0, 100.0) as u64
        };
        let relative_path = path.strip_prefix(input_dir).unwrap_or(path);
        let message = format!(
            "[{files_completed} files done] {percent:>3}% | {} / {} | {} lines | {} matching | {}",
            format_bytes(stats.bytes_scanned),
            format_bytes(file_size),
            stats.lines_scanned,
            stats.matching_lines,
            relative_path.display(),
        );

        let mut stderr = io::stderr().lock();
        write!(stderr, "\r\x1b[2K{message}")?;
        stderr.flush()?;
        self.last_update = Instant::now();
        self.active_line = true;
        Ok(())
    }

    fn finish_line(&mut self) -> io::Result<()> {
        if self.enabled && self.active_line {
            writeln!(io::stderr().lock())?;
            self.active_line = false;
        }
        Ok(())
    }
}

fn print_summary(stats: &SearchStats, elapsed: Duration, report_path: &Path, output_dir: &Path) {
    eprintln!("Search complete in {}", format_duration(elapsed));
    eprintln!("Files scanned: {}", stats.files_scanned);
    eprintln!("FIX files created: {}", stats.files_with_matches);
    eprintln!("Data scanned: {}", format_bytes(stats.bytes_scanned));
    eprintln!("Lines scanned: {}", stats.lines_scanned);
    eprintln!("Matching lines: {}", stats.matching_lines);
    eprintln!("Reference hits: {}", stats.reference_hits);
    eprintln!("CSV report: {}", report_path.display());
    eprintln!("FIX files: {}", output_dir.display());
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn fix_path_for(original: &Path, output_dir: &Path) -> io::Result<PathBuf> {
    let name = original
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid file name"))?;
    let mut result = name.to_os_string();
    result.push(".FIX");
    Ok(output_dir.join(result))
}

fn create_report_file(working_dir: &Path) -> io::Result<(PathBuf, File)> {
    let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let base_name = format!("prao-search-{timestamp}");

    for suffix in 0_u32.. {
        let file_name = if suffix == 0 {
            format!("{base_name}.csv")
        } else {
            format!("{base_name}_{suffix:02}.csv")
        };
        let path = working_dir.join(file_name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }

    unreachable!("a report filename should always be available")
}
