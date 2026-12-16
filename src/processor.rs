use crate::cli::SortBy;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use tiktoken_rs::o200k_base_singleton;

/// Statistics for a single included file.
#[derive(Debug, Clone)]
pub struct FileStats {
    pub path: PathBuf,
    pub lines: usize,
    pub bytes: usize,
    pub tokens: Option<usize>,
}

/// Statistics collected during file processing.
#[derive(Debug, Default)]
pub struct ProcessingStats {
    pub files: Vec<FileStats>,
    pub output_tokens: Option<usize>,
}

impl ProcessingStats {
    /// Returns the files ordered for the report. Without an explicit `sort`, files are
    /// ordered by tokens when `show_tokens` is set, otherwise by size.
    fn sorted_files(&self, show_tokens: bool, sort: Option<SortBy>) -> Vec<&FileStats> {
        let mut files: Vec<&FileStats> = self.files.iter().collect();
        let sort_by = sort.unwrap_or(if show_tokens {
            SortBy::Tokens
        } else {
            SortBy::Size
        });

        match sort_by {
            SortBy::Path => files.sort_by(|a, b| a.path.cmp(&b.path)),
            SortBy::Size => {
                files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)))
            }
            SortBy::Tokens => files.sort_by(|a, b| {
                b.tokens
                    .unwrap_or(0)
                    .cmp(&a.tokens.unwrap_or(0))
                    .then_with(|| a.path.cmp(&b.path))
            }),
        }
        files
    }

    /// Sorts the statistics report.
    pub fn print(&self, show_tokens: bool, sort: Option<SortBy>) {
        let files = self.sorted_files(show_tokens, sort);

        let total_lines: usize = files.iter().map(|f| f.lines).sum();
        let total_bytes: usize = files.iter().map(|f| f.bytes).sum();
        let total_tokens: usize = files.iter().map(|f| f.tokens.unwrap_or(0)).sum();

        let path_width = files
            .iter()
            .map(|f| f.path.display().to_string().chars().count())
            .max()
            .unwrap_or(0)
            .max("File".len())
            .max("TOTAL".len());
        // Column widths after the path: Lines, Tokens/Size, Size/Tokens %, separated by single spaces.
        let table_width = if show_tokens {
            path_width + 42
        } else {
            path_width + 31
        };

        println!();
        println!("Context statistics");
        println!("{}", "-".repeat(table_width));
        if show_tokens {
            println!(
                "{:<path_width$} {:>8} {:>10} {:>10} {:>10}",
                "File", "Lines", "Tokens", "Size", "Tokens %"
            );
        } else {
            println!(
                "{:<path_width$} {:>8} {:>10} {:>10}",
                "File", "Lines", "Size", "Size %"
            );
        }
        println!("{}", "-".repeat(table_width));

        for file in &files {
            let path = file.path.display();
            let size = format_size(file.bytes);
            if show_tokens {
                let tokens = file.tokens.unwrap_or(0);
                let percentage = percentage(tokens, total_tokens);
                println!(
                    "{:<path_width$} {:>8} {:>10} {:>10} {:>9.1}%",
                    path, file.lines, tokens, size, percentage
                );
            } else {
                let percentage = percentage(file.bytes, total_bytes);
                println!(
                    "{:<path_width$} {:>8} {:>10} {:>9.1}%",
                    path, file.lines, size, percentage
                );
            }
        }

        println!("{}", "-".repeat(table_width));
        if show_tokens {
            println!(
                "{:<path_width$} {:>8} {:>10} {:>10} {:>9}",
                "TOTAL",
                total_lines,
                total_tokens,
                format_size(total_bytes),
                "100%"
            );
        } else {
            println!(
                "{:<path_width$} {:>8} {:>10} {:>9}",
                "TOTAL",
                total_lines,
                format_size(total_bytes),
                "100%"
            );
        }
        println!();
        println!("Files included: {}", files.len());
        if show_tokens {
            println!("Tokenizer: o200k_base");
            if let Some(output_tokens) = self.output_tokens {
                println!("Complete output tokens: {output_tokens}");
            }
        }
        if let Some(largest) = files.first() {
            println!("Largest contributor: {}", largest.path.display());
        }
    }
}

fn percentage(value: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        value as f64 / total as f64 * 100.0
    }
}

fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Count logical lines, including a final unterminated line.
fn count_lines(contents: &[u8]) -> usize {
    if contents.is_empty() {
        return 0;
    }
    let newlines = contents.iter().filter(|&&b| b == b'\n').count();
    newlines + usize::from(contents.last() != Some(&b'\n'))
}

fn count_tokens_in(text: &str) -> usize {
    o200k_base_singleton()
        .encode_with_special_tokens(text)
        .len()
}

/// This module handles the processing of files. It receives file paths from the
/// walker, reads their content, and writes it to the final output file.
///
/// # Arguments
/// * `rx` - The receiver end of a channel, which provides `PathBuf`s from the walker.
/// * `output_file_path` - The path to the file where content should be written.
/// * `collect_stats` - Whether to collect per-file statistics while processing.
/// * `count_tokens` - Whether to count tokens (implies statistics are useful).
pub fn process_files(
    rx: mpsc::Receiver<PathBuf>,
    output_file_path: &PathBuf,
    collect_stats: bool,
    count_tokens: bool,
) -> anyhow::Result<ProcessingStats> {
    // Create or truncate the output file, making it ready for writing.
    let mut output_file = File::create(output_file_path)?;
    let mut stats = ProcessingStats::default();

    // Iterate over every file path sent by the walker.
    // This loop will block until the channel is empty and the sender is dropped.
    for path in rx {
        match fs::read(&path) {
            Ok(contents) => {
                // A simple and robust way to detect binary files is to check for the NUL byte,
                // which is common in compiled files but rare in text files.
                if contents.contains(&0) {
                    println!("Skipping binary file: {}", path.display());
                    continue; // Skip to the next file.
                }

                // Write a header comment to delineate files in the concatenated output.
                writeln!(output_file, "// FILE: {}", path.display())?;
                // Write the actual content of the file.
                output_file.write_all(&contents)?;
                // Add a newline for spacing between files.
                writeln!(output_file)?;

                if collect_stats {
                    // Non-UTF-8 files are still counted by lines and bytes, but not tokenized.
                    let tokens = if count_tokens {
                        match std::str::from_utf8(&contents) {
                            Ok(text) => Some(count_tokens_in(text)),
                            Err(_) => {
                                eprintln!("Cannot tokenize non-UTF-8 file: {}", path.display());
                                None
                            }
                        }
                    } else {
                        None
                    };

                    stats.files.push(FileStats {
                        path,
                        lines: count_lines(&contents),
                        bytes: contents.len(),
                        tokens,
                    });
                }
            }
            Err(e) => {
                // It's possible to encounter files that can't be read (e.g., system pipes,
                // broken symlinks). We log these errors but don't stop the process.
                if e.kind() != io::ErrorKind::InvalidData {
                    eprintln!("Failed to read file {}: {}", path.display(), e);
                }
            }
        }
    }

    output_file.flush()?;

    // Tokenize the complete generated document as well, including file headers and separators.
    if count_tokens {
        let output = fs::read(output_file_path)?;
        if let Ok(text) = std::str::from_utf8(&output) {
            stats.output_tokens = Some(count_tokens_in(text));
        }
    }

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, bytes: usize, tokens: usize) -> FileStats {
        FileStats {
            path: PathBuf::from(path),
            lines: 1,
            bytes,
            tokens: Some(tokens),
        }
    }

    /// Verifies each sort order, and that the default follows `show_tokens`.
    #[test]
    fn test_sorted_files_orders() {
        let stats = ProcessingStats {
            files: vec![
                file("src/z.rs", 10, 5),
                file("README.md", 30, 1),
                file("src/a.rs", 20, 9),
            ],
            output_tokens: None,
        };
        let paths = |files: Vec<&FileStats>| -> Vec<String> {
            files.iter().map(|f| f.path.display().to_string()).collect()
        };

        assert_eq!(
            paths(stats.sorted_files(false, None)),
            ["README.md", "src/a.rs", "src/z.rs"]
        );
        assert_eq!(
            paths(stats.sorted_files(false, Some(SortBy::Path))),
            ["README.md", "src/a.rs", "src/z.rs"]
        );
        assert_eq!(
            paths(stats.sorted_files(true, None)),
            ["src/a.rs", "src/z.rs", "README.md"]
        );
        assert_eq!(
            paths(stats.sorted_files(true, Some(SortBy::Size))),
            ["README.md", "src/a.rs", "src/z.rs"]
        );
    }
}
