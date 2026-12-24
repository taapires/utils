# prao-search

Searches text files line by line for references that occur as substrings. For each matching line, it writes the line once to the corresponding `<original-name>.FIX` file and adds one CSV record for each reference found.

## Usage

```sh
cargo run --release
```

The working directory must contain `refs.txt` and an `input` directory. The program searches every text file under `input`, including files in subdirectories. Files that look binary are skipped: a file whose first 8 KB contains a NUL byte is treated as binary and ignored. It creates a CSV report in the working directory named `prao-search-YYYYMMDD_HHMMSS.csv`, for example `prao-search-20261223_161503.csv`. The report uses `;` as the delimiter and has the columns `reference`, `file`, `line`, and `line_number`. The `file` column holds the path relative to `input`, so the report stays valid when the folder is moved. Matching `.FIX` files are created in the `output` directory. Each keeps the original filename with `.FIX` appended and preserves the matching line contents.

At startup, the program displays its version from `Cargo.toml`. In an interactive terminal, it shows cumulative counts for completed files, data, lines, and matches alongside a progress bar for the current file. At completion it prints the totals and output paths. It does not make an extra pass to calculate total input size. When run in an interactive console, it waits for Enter before exiting so the final summary remains visible.

Searches are case-sensitive. References are read as UTF-8, one per line. Empty lines are ignored, and duplicate references are consolidated. A byte-order mark at the start of `refs.txt` is ignored, so a file saved as UTF-8 by a Windows editor still works. When a file cannot be read, the error names it. A run that fails before the report is finished removes that report, so no partial report is left behind. A report that was already written in full is kept, even if printing the summary fails afterwards.

## Windows 11

After downloading and extracting `prao-search-windows-x64.zip`, place `refs.txt` and the `input` directory next to `prao-search.exe`. Open PowerShell in that directory and run:

```powershell
.\prao-search.exe
```

The `.FIX` files are written to `output`; the CSV report is created in the current directory. The timestamp uses a compact 24-hour format (`YYYYMMDD_HHMMSS`) that is valid in Windows filenames.

## Download a Windows release

Push a version tag matching the version in `Cargo.toml` (for example, `v0.4.0`) to trigger the GitHub Action. It builds the Windows x64 executable, creates a published GitHub Release with generated notes, and attaches `prao-search-windows-x64.zip`. Users can download the ZIP from the repository's **Releases** page. Running the workflow manually builds an artifact for review but does not publish a release.
