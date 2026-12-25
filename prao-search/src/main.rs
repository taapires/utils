use aho_corasick::{AhoCorasickBuilder, MatchKind};
use chrono::Local;
use std::collections::HashSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use walkdir::WalkDir;

const IO_BUFFER_CAPACITY: usize = 1024 * 1024;

fn main() {
    let wait_for_enter = io::stdin().is_terminal();
    let result = run();

    if let Err(err) = &result {
        // A failed run must not leave a report behind that looks like a valid
        // empty result.
        if let Some(report_path) = result
            .as_ref()
            .err()
            .and_then(|error| partial_report_path(error.as_ref()))
        {
            let _ = fs::remove_file(report_path);
        }
        let style = TerminalStyle::new();
        eprintln!("\n{} {err}", style.error("✗ Error:"));
    }

    if wait_for_enter {
        eprintln!("\nPress Enter to exit...");
        let mut input = String::new();
        let _ = io::stdin().lock().read_line(&mut input);
    }

    if result.is_err() {
        std::process::exit(1);
    }
}

/// Recovers the report path from an error raised after the report was created,
/// so `main` can delete the partial file.
fn partial_report_path<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a Path> {
    error
        .downcast_ref::<PartialReport>()
        .map(|partial| partial.report_path.as_path())
}

/// Wraps an error raised once the report file exists, so the caller can clean it up.
#[derive(Debug)]
struct PartialReport {
    report_path: PathBuf,
    source: Box<dyn std::error::Error>,
}

impl std::fmt::Display for PartialReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.source.fmt(f)
    }
}

impl std::error::Error for PartialReport {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}

/// Attaches the report path to any error raised once the report file exists,
/// so `main` can delete the partial file.
fn guard_with<T, E: Into<Box<dyn std::error::Error>>>(
    report_path: &Path,
    result: Result<T, E>,
) -> Result<T, Box<dyn std::error::Error>> {
    result.map_err(|error| {
        Box::new(PartialReport {
            report_path: report_path.to_path_buf(),
            source: error.into(),
        }) as Box<dyn std::error::Error>
    })
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    let style = TerminalStyle::new();
    eprintln!(
        "{}  {}\n",
        style.brand("prao-search"),
        style.muted(concat!("v", env!("CARGO_PKG_VERSION")))
    );

    let working_dir = env::current_dir()?;
    let references_path = working_dir.join("refs.txt");
    match fs::metadata(&references_path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "'refs.txt' exists but is not a file: {}. Replace it with a text file containing one reference per line.",
                    references_path.display()
                ),
            )
            .into());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "Required file 'refs.txt' was not found in the working folder: {}. Place refs.txt in the folder from which you run prao-search.exe.",
                    working_dir.display()
                ),
            )
            .into());
        }
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "Could not access 'refs.txt' at {}: {error}",
                    references_path.display()
                ),
            )
            .into());
        }
    }

    let references = load_references(&references_path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "Could not read references from {}: {error}",
                references_path.display()
            ),
        )
    })?;
    if references.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "No references were found in {}. Add at least one reference on its own line.",
                references_path.display()
            ),
        )
        .into());
    }

    let input_path = working_dir.join("input");
    match fs::metadata(&input_path) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "The input path exists but is not a folder: {}. Create a folder named 'input' next to refs.txt.",
                    input_path.display()
                ),
            )
            .into());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "Required folder 'input' was not found: {}. Create an 'input' folder next to refs.txt and place the text files to search inside it.",
                    input_path.display()
                ),
            )
            .into());
        }
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "Could not access input folder {}: {error}",
                    input_path.display()
                ),
            )
            .into());
        }
    }
    let input_dir = fs::canonicalize(&input_path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "Could not access input folder {}: {error}",
                input_path.display()
            ),
        )
    })?;
    let output_dir = working_dir.join("output");

    let mut entries = WalkDir::new(&input_dir).follow_links(false).into_iter();
    let first_file = loop {
        match entries.next() {
            Some(Ok(entry)) if entry.file_type().is_file() => break entry,
            Some(Ok(_)) => continue,
            Some(Err(error)) => {
                return Err(io::Error::other(format!(
                    "Could not inspect input folder {}: {error}",
                    input_dir.display()
                ))
                .into());
            }
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!(
                        "No files were found in {}. Add text files to the input folder (subfolders are searched too).",
                        input_dir.display()
                    ),
                )
                .into());
            }
        }
    };

    let patterns: Vec<&[u8]> = references.iter().map(|s| s.as_bytes()).collect();
    let matcher = AhoCorasickBuilder::new()
        .match_kind(MatchKind::Standard)
        .build(patterns)?;

    let (report_path, report_file) = create_report_file(&working_dir)?;
    guard_with(&report_path, fs::create_dir_all(&output_dir))?;
    let mut report = csv::WriterBuilder::new()
        .delimiter(b';')
        .from_writer(BufWriter::with_capacity(IO_BUFFER_CAPACITY, report_file));
    guard_with(
        &report_path,
        report.write_record(["reference", "file", "line", "line_number"]),
    )?;

    eprintln!(
        "  {} {}  ·  {} reference{} loaded",
        style.accent("Searching"),
        style.path("input/"),
        references.len(),
        if references.len() == 1 { "" } else { "s" }
    );

    let mut stats = SearchStats::default();
    let mut progress = ProgressReporter::new();
    for entry in std::iter::once(Ok(first_file)).chain(entries) {
        let entry = guard_with(
            &report_path,
            entry.map_err(|error| {
                io::Error::other(format!(
                    "Could not inspect input folder {}: {error}",
                    input_dir.display()
                ))
            }),
        )?;
        if !entry.file_type().is_file() {
            continue;
        }

        let path = entry.path();

        let file_stats = guard_with(
            &report_path,
            scan_file(
                path,
                &input_dir,
                &output_dir,
                &stats,
                &matcher,
                &references,
                &mut progress,
                &mut report,
            ),
        )?;
        let Some(file_stats) = file_stats else {
            continue; // Skipped as binary.
        };
        stats.files_scanned += 1;
        if file_stats.matching_lines > 0 {
            stats.files_with_matches += 1;
        }
        stats.bytes_scanned += file_stats.bytes_scanned;
        stats.lines_scanned += file_stats.lines_scanned;
        stats.matching_lines += file_stats.matching_lines;
        stats.reference_hits += file_stats.reference_hits;
    }

    guard_with(&report_path, report.flush())?;
    // Not guarded: the report is complete here, so a failed terminal write
    // must not delete it.
    progress.finish_line()?;
    print_summary(&stats, started.elapsed(), &report_path);
    Ok(())
}

fn load_references(path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(path)?;
    let mut unique = HashSet::new();
    let mut references = Vec::new();

    for (index, line) in BufReader::new(file).lines().enumerate() {
        let mut line = line?;
        if index == 0 {
            // Windows editors save UTF-8 with a byte-order mark; it is not part
            // of the first reference.
            if let Some(stripped) = line.strip_prefix('\u{feff}') {
                line = stripped.to_owned();
            }
        }
        if line.ends_with('\r') {
            line.pop();
        }
        if !line.is_empty() && unique.insert(line.clone()) {
            references.push(line);
        }
    }

    Ok(references)
}

/// Returns `None` when the file is skipped as binary, so the caller counts
/// and reports only the files actually scanned.
fn scan_file(
    path: &Path,
    input_dir: &Path,
    output_dir: &Path,
    completed: &SearchStats,
    matcher: &aho_corasick::AhoCorasick,
    references: &[String],
    progress: &mut ProgressReporter,
    report: &mut csv::Writer<BufWriter<File>>,
) -> Result<Option<FileStats>, Box<dyn std::error::Error>> {
    let read_failed = |error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("Could not read {}: {error}", path.display()),
        )
    };
    let mut file = File::open(path).map_err(read_failed)?;
    let file_size = file.metadata()?.len();

    // A NUL byte in the first 8 KB is the cheapest reliable "not text" signal,
    // and sniffing before any output keeps stray images out of the report.
    const SNIFF_LIMIT: usize = 8 * 1024;
    let mut head = [0_u8; SNIFF_LIMIT];
    let sniffed = (&mut file)
        .take(SNIFF_LIMIT as u64)
        .read(&mut head)
        .map_err(read_failed)?;
    if head[..sniffed].contains(&0) {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(0))?;

    let mut input = BufReader::with_capacity(IO_BUFFER_CAPACITY, file);
    // Relative to the input folder, so the report stays valid when the
    // folder is moved or shared.
    let file_name = path.strip_prefix(input_dir).unwrap_or(path).display().to_string();
    let mut line = Vec::with_capacity(64 * 1024);
    let mut line_number = 0_u64;
    let mut matched = Vec::new();
    let mut fix: Option<BufWriter<File>> = None;
    let mut stats = FileStats::default();

    progress.update(path, input_dir, file_size, &stats, completed, false, true)?;

    loop {
        line.clear();
        matched.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        line_number += 1;
        stats.bytes_scanned += line.len() as u64;
        stats.lines_scanned += 1;

        matched.extend(
            matcher
                .find_overlapping_iter(&line)
                .map(|found| found.pattern().as_usize()),
        );
        if matched.is_empty() {
            progress.update(path, input_dir, file_size, &stats, completed, false, false)?;
            continue;
        }
        matched.sort_unstable();
        matched.dedup();
        stats.matching_lines += 1;
        stats.reference_hits += matched.len() as u64;

        if fix.is_none() {
            let fix_path = fix_path_for(path, output_dir)?;
            fix = Some(BufWriter::with_capacity(
                IO_BUFFER_CAPACITY,
                File::create(&fix_path).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!("Could not write {}: {error}", fix_path.display()),
                    )
                })?,
            ));
        }
        fix.as_mut().expect("FIX file is created above").write_all(&line)?;

        let line_without_lf = line.strip_suffix(b"\n").unwrap_or(&line);
        let line_for_report = line_without_lf
            .strip_suffix(b"\r")
            .unwrap_or(line_without_lf);
        let line_text = String::from_utf8_lossy(line_for_report);
        let line_number_text = line_number.to_string();
        for &pattern_id in &matched {
            report.write_record([
                references[pattern_id].as_str(),
                file_name.as_ref(),
                line_text.as_ref(),
                line_number_text.as_str(),
            ])?;
        }

        progress.update(path, input_dir, file_size, &stats, completed, false, false)?;
    }

    if let Some(mut output) = fix {
        output.flush()?;
    }
    progress.update(path, input_dir, file_size, &stats, completed, true, true)?;
    Ok(Some(stats))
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
    style: TerminalStyle,
}

impl ProgressReporter {
    fn new() -> Self {
        Self {
            enabled: io::stderr().is_terminal(),
            last_update: Instant::now(),
            active_line: false,
            style: TerminalStyle::new(),
        }
    }

    fn update(
        &mut self,
        path: &Path,
        input_dir: &Path,
        file_size: u64,
        stats: &FileStats,
        completed: &SearchStats,
        file_complete: bool,
        force: bool,
    ) -> io::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if !force && self.last_update.elapsed() < Duration::from_secs(1) {
            return Ok(());
        }

        let percent = if file_size == 0 {
            100
        } else {
            ((stats.bytes_scanned as f64 / file_size as f64) * 100.0).clamp(0.0, 100.0) as u64
        };
        let relative_path = path.strip_prefix(input_dir).unwrap_or(path);
        let bar_width = 20;
        let filled = (percent as usize * bar_width / 100).min(bar_width);
        let bar = format!("{}{}", "━".repeat(filled), "·".repeat(bar_width - filled));
        let add = |done: u64, current: u64| {
            done + if file_complete { current } else { 0 }
        };
        let files_done = add(completed.files_scanned, 0) + u64::from(file_complete);
        let bytes_done = add(completed.bytes_scanned, stats.bytes_scanned);
        let lines_done = add(completed.lines_scanned, stats.lines_scanned);
        let hits_done = add(completed.reference_hits, stats.reference_hits);
        let message = format!(
            "  {} file{} done · {} · {} lines · {} hits  │  {} {:>3}% {}",
            files_done,
            if files_done == 1 { "" } else { "s" },
            format_bytes(bytes_done),
            lines_done,
            hits_done,
            relative_path.display(),
            percent,
            self.style.accent(&bar),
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

fn print_summary(stats: &SearchStats, elapsed: Duration, report_path: &Path) {
    let style = TerminalStyle::new();
    eprintln!(
        "\n  {} Search complete in {}\n",
        style.success("✓"),
        style.path(&format_duration(elapsed))
    );
    eprintln!("  {:<20} {}", "Files scanned", stats.files_scanned);
    eprintln!(
        "  {:<20} {}",
        "Data scanned",
        format_bytes(stats.bytes_scanned)
    );
    eprintln!("  {:<20} {}", "Lines scanned", stats.lines_scanned);
    eprintln!("  {:<20} {}", "Matching lines", stats.matching_lines);
    eprintln!("  {:<20} {}", "Reference hits", stats.reference_hits);
    eprintln!("  {:<20} {}", "FIX files created", stats.files_with_matches);
    eprintln!(
        "\n  {} {}\n  {} output/",
        style.muted("Report"),
        report_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        style.muted("Output")
    );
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
    if seconds < 60 {
        format!("{:.1}s", duration.as_secs_f64())
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!(
            "{}h {:02}m {:02}s",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    }
}

struct TerminalStyle {
    color: bool,
}

impl TerminalStyle {
    fn new() -> Self {
        Self {
            color: io::stderr().is_terminal() && env::var_os("NO_COLOR").is_none(),
        }
    }

    fn paint(&self, value: &str, code: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{value}\x1b[0m")
        } else {
            value.to_owned()
        }
    }

    fn brand(&self, value: &str) -> String {
        self.paint(value, "1;36")
    }

    fn accent(&self, value: &str) -> String {
        self.paint(value, "36")
    }

    fn muted(&self, value: &str) -> String {
        self.paint(value, "2")
    }

    fn path(&self, value: &str) -> String {
        self.paint(value, "1")
    }

    fn success(&self, value: &str) -> String {
        self.paint(value, "32")
    }

    fn error(&self, value: &str) -> String {
        self.paint(value, "1;31")
    }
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
