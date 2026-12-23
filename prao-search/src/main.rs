use aho_corasick::{AhoCorasickBuilder, MatchKind};
use chrono::Local;
use std::collections::HashSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

fn main() {
    if let Err(err) = run() {
        eprintln!("Erro: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let working_dir = env::current_dir()?;
    let references_path = working_dir.join("refs.txt");
    let input_dir = fs::canonicalize(working_dir.join("input"))?;
    let output_dir = working_dir.join("output");

    let references = load_references(references_path)?;
    if references.is_empty() {
        return Err("o ficheiro de referências não contém referências não vazias".into());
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
    report.write_record(["referencia", "ficheiro", "linha", "numero_linha"])?;

    for entry in WalkDir::new(input_dir).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }

        let path = entry.path();
        if path == report_path {
            continue;
        }

        scan_file(path, &output_dir, &matcher, &references, &mut report)?;
    }

    report.flush()?;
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
    output_dir: &Path,
    matcher: &aho_corasick::AhoCorasick,
    references: &[String],
    report: &mut csv::Writer<BufWriter<File>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let input = BufReader::with_capacity(1024 * 1024, File::open(path)?);
    let mut input = input;
    let mut line = Vec::with_capacity(64 * 1024);
    let mut line_number = 0_u64;
    let mut fix: Option<BufWriter<File>> = None;

    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        line_number += 1;

        let mut matched: Vec<usize> = matcher
            .find_overlapping_iter(&line)
            .map(|found| found.pattern().as_usize())
            .collect();
        if matched.is_empty() {
            continue;
        }
        matched.sort_unstable();
        matched.dedup();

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
    }

    if let Some(mut output) = fix {
        output.flush()?;
    }
    Ok(())
}

fn fix_path_for(original: &Path, output_dir: &Path) -> io::Result<PathBuf> {
    let name = original.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "nome de ficheiro inválido")
    })?;
    let mut result = name.to_os_string();
    result.push(".FIX");
    Ok(output_dir.join(result))
}

fn create_report_file(working_dir: &Path) -> io::Result<(PathBuf, File)> {
    let timestamp = Local::now().format("%Y%m%d_%H-%M-%S").to_string();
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
