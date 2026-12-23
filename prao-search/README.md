# prao-search

Searches text files line by line for references that occur as substrings. For each matching line, it writes the line once to the corresponding `<original-name>.FIX` file and adds one CSV record for each reference found.

## Usage

```sh
cargo run --release
```

The working directory must contain `refs.txt` and an `input` directory. The program searches all files under `input`, including files in subdirectories. It creates a CSV report in the working directory named `prao-search-YYYYMMDD_HHMMSS.csv`, for example `prao-search-20261223_161503.csv`. The report uses `;` as the delimiter and has the columns `reference`, `file`, `line`, and `line_number`. Matching `.FIX` files are created in the `output` directory. Each keeps the original filename with `.FIX` appended and preserves the matching line contents.

At startup, the program displays its version from `Cargo.toml`. While scanning, it updates a single status line with the current file's percentage, bytes read, line count, and matching-line count. The percentage is for the current file; the program does not make an extra pass to calculate total input size. At completion it prints elapsed time and totals for files, bytes, lines, and matches. When run in an interactive console, it waits for Enter before exiting so the final summary remains visible.

Searches are case-sensitive. References are read as UTF-8, one per line. Empty lines are ignored, and duplicate references are consolidated.

## Windows 11

After downloading and extracting `prao-search-windows-x64.zip`, place `refs.txt` and the `input` directory next to `prao-search.exe`. Open PowerShell in that directory and run:

```powershell
.\prao-search.exe
```

The `.FIX` files are written to `output`; the CSV report is created in the current directory. The timestamp uses a compact 24-hour format (`YYYYMMDD_HHMMSS`) that is valid in Windows filenames.

## Download a Windows release

Push a version tag matching the version in `Cargo.toml` (for example, `v0.2.0`) to trigger the GitHub Action. It builds the Windows x64 executable, creates a published GitHub Release with generated notes, and attaches `prao-search-windows-x64.zip`. Users can download the ZIP from the repository's **Releases** page. Running the workflow manually builds an artifact for review but does not publish a release.
