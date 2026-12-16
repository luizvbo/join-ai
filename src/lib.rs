// Public modules that make up the library's functionality.
pub mod cli;
pub mod processor;
pub mod walker;

use cli::{Commands, JoinArgs};

/// The primary entry point for the library's logic.
/// It takes a parsed `Commands` enum and dispatches to the appropriate handler.
pub fn run(command: Commands) -> anyhow::Result<()> {
    match command {
        Commands::Join(args) => run_join(args),
        Commands::Update(_args) => {
            // Placeholder for future update functionality.
            println!("Update functionality is not yet implemented.");
            println!("Please check for new releases at the GitHub repository:");
            println!("https://github.com/luizvbo/join-ai/releases");
            Ok(())
        }
    }
}

/// Handles the logic for the 'join' command.
/// This function orchestrates the file finding and processing steps.
fn run_join(args: JoinArgs) -> anyhow::Result<()> {
    if args.sort == Some(cli::SortBy::Tokens) && !args.tokens {
        anyhow::bail!("--sort tokens requires --tokens");
    }

    // --- 1. Log the configuration for user feedback ---
    println!(
        "Processing files in folder: {}",
        args.input_folder.display()
    );
    if let Some(patterns) = &args.patterns {
        println!("Using patterns: {}", patterns.join(", "));
    } else {
        println!("Using patterns: all files");
    }
    if let Some(exclude_patterns) = &args.exclude {
        println!("Excluding patterns: {}", exclude_patterns.join(", "));
    }

    // --- 2. Find all relevant files using the walker module ---
    let files = walker::find_files(&args)?;

    // --- 3. Process the files found by the walker ---
    // The processor reads each file and atomically publishes the output file.
    let collect_stats = args.stats || args.tokens;
    let stats = processor::process_files(
        files,
        &args.output_file,
        args.clear_file,
        collect_stats,
        args.tokens,
    )?;

    println!(
        "Files have been processed and written to {}",
        args.output_file.display()
    );

    if collect_stats {
        stats.print(args.tokens, args.sort);
    }

    Ok(())
}

// --- Integration-style Tests for Core Logic ---
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Commands, JoinArgs};
    use assert_fs::TempDir;
    use assert_fs::prelude::*;
    use std::fs::{self};
    use std::path::{Path, PathBuf};

    /// Test helper to create a standard `JoinArgs` struct with common defaults.
    fn get_test_args(input_folder: &Path, output_file: &Path) -> JoinArgs {
        JoinArgs {
            input_folder: input_folder.to_path_buf(),
            output_file: output_file.to_path_buf(),
            patterns: None,
            exclude: None,
            clear_file: false,
            max_depth: None,
            hidden: false,
            follow_links: false,
            stats: false,
            tokens: false,
            sort: None,
        }
    }

    /// Test helper to execute the `run_join` command and return the content of the output file.
    fn run_join_and_read_output(args: JoinArgs) -> anyhow::Result<String> {
        let output_path = args.output_file.clone();
        run(Commands::Join(args))?;
        Ok(fs::read_to_string(output_path)?)
    }

    fn find_paths(args: &JoinArgs) -> anyhow::Result<Vec<PathBuf>> {
        walker::find_files(args)?.collect()
    }

    /// Verifies that only files matching the include patterns are processed.
    #[test]
    fn test_filter_by_multiple_patterns() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("Cargo.toml").write_str("[package]")?;
        dir.child("README.md").write_str("# Project")?;
        dir.child("src/main.rs").write_str("fn main(){}")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.patterns = Some(vec!["*.rs".to_string(), "*.toml".to_string()]);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("// FILE:"));
        assert!(result.contains("main.rs"));
        assert!(result.contains("Cargo.toml"));
        assert!(!result.contains("README.md"));

        Ok(())
    }

    /// Verifies that binary files (containing NUL bytes) are automatically skipped.
    #[test]
    fn test_skip_binary_files() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("text.txt").write_str("some text")?;
        dir.child("binary.bin")
            .write_binary(&[b'b', b'i', b'n', 0, b'a', b'r', b'y'])?;

        let output_file = dir.path().join("output.txt");
        let args = get_test_args(dir.path(), &output_file);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("text.txt"));
        assert!(!result.contains("binary.bin"));

        Ok(())
    }

    /// Verifies that the `--max-depth` argument correctly limits traversal.
    #[test]
    fn test_max_depth() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("level1.txt").write_str("1")?;
        dir.child("a/level2.txt").write_str("2")?;
        dir.child("a/b/level3.txt").write_str("3")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.max_depth = Some(2);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("level1.txt"));
        assert!(result.contains("level2.txt"));
        assert!(!result.contains("level3.txt"));

        Ok(())
    }

    /// Verifies that hidden files are ignored by default.
    #[test]
    fn test_hidden_files_are_skipped_by_default() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child(".env").write_str("secret")?;
        dir.child("visible.txt").write_str("visible")?;

        let output_file = dir.path().join("output.txt");
        let args = get_test_args(dir.path(), &output_file);

        let result = run_join_and_read_output(args)?;

        assert!(!result.contains(".env"));
        assert!(result.contains("visible.txt"));

        Ok(())
    }

    /// Verifies that the `--hidden` flag includes hidden files in the output.
    #[test]
    fn test_hidden_files_are_included_with_flag() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child(".env").write_str("secret")?;
        dir.child("visible.txt").write_str("visible")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.hidden = true;

        let result = run_join_and_read_output(args)?;

        assert!(result.contains(".env"));
        assert!(result.contains("visible.txt"));

        Ok(())
    }

    /// Verifies that the application does not read and include its own output file.
    #[test]
    fn test_output_file_is_skipped() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let output_file = dir.path().join("output.txt");
        fs::write(&output_file, "initial content")?;
        dir.child("input.txt").write_str("input")?;

        let mut args = get_test_args(dir.path(), &output_file);
        args.clear_file = true;
        let result = run_join_and_read_output(args)?;

        assert!(!result.contains("initial content"));
        assert!(result.contains("input.txt"));
        assert!(!result.contains("output.txt"));
        assert_eq!(result.matches("// FILE:").count(), 1);

        Ok(())
    }

    /// Verifies that the `--clear-file` flag permits replacing existing content.
    #[test]
    fn test_clear_file_option() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let output_file = dir.path().join("output.txt");
        fs::write(&output_file, "this should be cleared")?;
        dir.child("input.txt").write_str("new content")?;

        let mut args = get_test_args(dir.path(), &output_file);
        args.clear_file = true;

        let result = run_join_and_read_output(args)?;

        assert!(!result.contains("this should be cleared"));
        assert!(result.contains("new content"));

        Ok(())
    }

    /// Verifies that running on an empty directory produces an empty output file.
    #[test]
    fn test_empty_directory_produces_empty_file() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let output_file = dir.path().join("output.txt");
        let args = get_test_args(dir.path(), &output_file);

        let result = run_join_and_read_output(args)?;

        assert!(result.is_empty());

        Ok(())
    }

    /// Verifies that the `update` command can be called without error.
    #[test]
    fn test_update_command_placeholder() -> anyhow::Result<()> {
        let update_args = cli::UpdateArgs {};
        run(Commands::Update(update_args))?;
        Ok(())
    }

    /// Verifies that `--sort tokens` is rejected when token counting is not enabled.
    #[test]
    fn test_sort_tokens_requires_tokens_flag() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.sort = Some(cli::SortBy::Tokens);

        assert!(run(Commands::Join(args)).is_err());
        assert!(!output_file.exists());

        Ok(())
    }

    // --- New Tests for Exclude Functionality ---

    /// Verifies that a folder pattern (e.g., "target/") excludes all its contents.
    #[test]
    fn test_exclude_by_folder_pattern() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("src/main.rs").write_str("main")?;
        dir.child("target/debug/app").write_str("binary")?;
        dir.child("docs/guide.md").write_str("guide")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.exclude = Some(vec!["target/".to_string(), "docs/".to_string()]);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("main.rs"));
        assert!(!result.contains("app"));
        assert!(!result.contains("guide.md"));

        Ok(())
    }

    /// Verifies that a file extension pattern (e.g., "*.log") excludes matching files.
    #[test]
    fn test_exclude_by_extension_pattern() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("code.rs").write_str("main")?;
        dir.child("notes.md").write_str("notes")?;
        dir.child("log.log").write_str("log")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.exclude = Some(vec!["*.log".to_string(), "*.md".to_string()]);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("code.rs"));
        assert!(!result.contains("notes.md"));
        assert!(!result.contains("log.log"));

        Ok(())
    }

    /// Verifies that multiple, different exclusion patterns work together.
    #[test]
    fn test_exclude_by_multiple_patterns() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("src/main.rs").write_str("main")?;
        dir.child("src/error.log").write_str("log")?;
        dir.child("target/app").write_str("binary")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.exclude = Some(vec!["target/".to_string(), "*.log".to_string()]);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("main.rs"));
        assert!(!result.contains("error.log"));
        assert!(!result.contains("app"));

        Ok(())
    }

    /// Verifies that an exclude pattern will override an include pattern.
    #[test]
    fn test_exclude_takes_precedence_over_include() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("src/main.rs").write_str("main")?;
        dir.child("src/lib.rs").write_str("lib")?;
        dir.child("tests/integration_test.rs").write_str("test")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.patterns = Some(vec!["*.rs".to_string()]); // Include all .rs files
        args.exclude = Some(vec!["tests/".to_string()]); // But exclude the tests folder

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("main.rs"));
        assert!(result.contains("lib.rs"));
        assert!(!result.contains("integration_test.rs"));

        Ok(())
    }

    /// Verifies that a specific file can be excluded by its full path relative to the input.
    #[test]
    fn test_exclude_specific_file() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("src/main.rs").write_str("main")?;
        dir.child("src/config.rs").write_str("config")?;
        dir.child("README.md").write_str("readme")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.exclude = Some(vec!["src/config.rs".to_string()]);

        let result = run_join_and_read_output(args)?;

        assert!(result.contains("main.rs"));
        assert!(result.contains("README.md"));
        assert!(!result.contains("config.rs"));

        Ok(())
    }

    /// Verifies that per-file line and byte statistics are collected without tokens.
    #[test]
    fn test_file_statistics() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("first.txt").write_str("line one\nline two\n")?;
        dir.child("second.txt").write_str("single line")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.stats = true;

        let files = walker::find_files(&args)?;
        let stats = processor::process_files(files, &output_file, false, true, false)?;

        assert_eq!(stats.files.len(), 2);
        let total_lines: usize = stats.files.iter().map(|f| f.lines).sum();
        assert_eq!(total_lines, 3);
        assert!(stats.files.iter().all(|f| f.tokens.is_none()));
        assert!(stats.output_tokens.is_none());

        Ok(())
    }

    /// Verifies that token counts are collected for files and for the complete output.
    #[test]
    fn test_token_statistics() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("example.txt").write_str("Hello world\n")?;

        let output_file = dir.path().join("output.txt");
        let mut args = get_test_args(dir.path(), &output_file);
        args.tokens = true;

        let files = walker::find_files(&args)?;
        let stats = processor::process_files(files, &output_file, false, true, true)?;

        assert_eq!(stats.files.len(), 1);
        let file = &stats.files[0];
        assert_eq!(file.lines, 1);
        assert!(file.tokens.unwrap() > 0);
        assert!(stats.output_tokens.unwrap() > file.tokens.unwrap());

        Ok(())
    }

    /// Verifies that binary files are excluded from the statistics report.
    #[test]
    fn test_statistics_exclude_binary_files() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("valid.txt").write_str("hello\n")?;
        dir.child("binary.bin").write_binary(&[65, 0, 66])?;

        let output_file = dir.path().join("output.txt");
        let args = get_test_args(dir.path(), &output_file);

        let files = walker::find_files(&args)?;
        let stats = processor::process_files(files, &output_file, false, true, false)?;

        assert_eq!(stats.files.len(), 1);
        assert!(stats.files[0].path.ends_with("valid.txt"));

        Ok(())
    }

    /// Verifies that neither the default scan nor an include pattern can override `.gitignore`.
    #[test]
    fn test_gitignore_is_not_overridden_by_include_patterns() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        fs::create_dir(dir.path().join(".git"))?;
        dir.child(".gitignore").write_str("credentials.json\n")?;
        dir.child("credentials.json").write_str("secret")?;
        dir.child("normal.json").write_str("{}")?;
        dir.child("normal.txt").write_str("text")?;

        let default_output = dir.path().join("default-output.txt");
        let args = get_test_args(dir.path(), &default_output);
        let result = run_join_and_read_output(args)?;
        assert!(result.contains("normal.txt"));
        assert!(!result.contains("credentials.json"));

        let pattern_output = dir.path().join("pattern-output.txt");
        let mut args = get_test_args(dir.path(), &pattern_output);
        args.patterns = Some(vec!["*.json".to_string()]);
        let result = run_join_and_read_output(args)?;
        assert!(result.contains("normal.json"));
        assert!(!result.contains("normal.txt"));
        assert!(!result.contains("credentials.json"));

        Ok(())
    }

    /// Verifies that an existing destination is not truncated unless replacement was requested.
    #[test]
    fn test_existing_output_requires_clear_file() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let output_file = dir.path().join("output.txt");
        fs::write(&output_file, "keep me")?;
        dir.child("input.txt").write_str("input")?;

        let args = get_test_args(dir.path(), &output_file);
        let error = run(Commands::Join(args)).unwrap_err();

        assert!(error.to_string().contains("already exists"));
        assert_eq!(fs::read_to_string(&output_file)?, "keep me");

        Ok(())
    }

    /// Verifies that a pattern error cannot destroy the last good output file.
    #[test]
    fn test_invalid_pattern_leaves_existing_output_unchanged() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let output_file = dir.path().join("output.txt");
        fs::write(&output_file, "previous good output")?;
        dir.child("input.txt").write_str("input")?;

        let mut args = get_test_args(dir.path(), &output_file);
        args.clear_file = true;
        args.patterns = Some(vec!["[".to_string()]);

        assert!(run(Commands::Join(args)).is_err());
        assert_eq!(fs::read_to_string(&output_file)?, "previous good output");

        Ok(())
    }

    /// Verifies that a symbolic link cannot be used as the output destination.
    #[cfg(unix)]
    #[test]
    fn test_symlink_output_is_rejected() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let precious = dir.path().join("precious.txt");
        let output_file = dir.path().join("output.txt");
        fs::write(&precious, "precious")?;
        dir.child("input.txt").write_str("input")?;
        std::os::unix::fs::symlink(&precious, &output_file)?;

        let mut args = get_test_args(dir.path(), &output_file);
        args.clear_file = true;

        assert!(run(Commands::Join(args)).is_err());
        assert_eq!(fs::read_to_string(&precious)?, "precious");

        Ok(())
    }

    /// Verifies that a missing input folder fails instead of producing empty output.
    #[test]
    fn test_missing_input_folder_fails() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let missing_input = dir.path().join("missing");
        let output_file = dir.path().join("output.txt");
        let args = get_test_args(&missing_input, &output_file);

        assert!(run(Commands::Join(args)).is_err());
        assert!(!output_file.exists());

        Ok(())
    }

    /// Verifies that a selected file which cannot be read fails without publishing output.
    #[test]
    fn test_missing_selected_file_fails_without_publishing_output() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let missing_file = dir.path().join("missing.txt");
        let output_file = dir.path().join("output.txt");
        let files: Vec<anyhow::Result<PathBuf>> = vec![Ok(missing_file)];

        assert!(processor::process_files(files, &output_file, false, false, false).is_err());
        assert!(!output_file.exists());

        Ok(())
    }

    /// Verifies that a failed run does not replace the previous good output file.
    #[test]
    fn test_read_failure_preserves_previous_output() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let valid_file = dir.path().join("valid.txt");
        let missing_file = dir.path().join("missing.txt");
        let output_file = dir.path().join("output.txt");
        fs::write(&valid_file, "valid")?;
        fs::write(&output_file, "previous good output")?;
        let files: Vec<anyhow::Result<PathBuf>> = vec![Ok(valid_file), Ok(missing_file)];

        assert!(processor::process_files(files, &output_file, true, false, false).is_err());
        assert_eq!(fs::read_to_string(&output_file)?, "previous good output");

        Ok(())
    }

    /// Verifies that one non-UTF-8 input does not spoil the generated text bundle.
    #[test]
    fn test_non_utf8_file_is_skipped() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("valid.txt").write_str("valid\n")?;
        dir.child("latin1.txt")
            .write_binary(&[b'c', b'a', b'f', 0xe9])?;

        let output_file = dir.path().join("output.txt");
        let args = get_test_args(dir.path(), &output_file);
        let files = walker::find_files(&args)?;
        let stats = processor::process_files(files, &output_file, false, true, true)?;
        let result = fs::read_to_string(&output_file)?;

        assert_eq!(stats.files.len(), 1);
        assert!(stats.output_tokens.is_some());
        assert!(result.contains("valid.txt"));
        assert!(!result.contains("latin1.txt"));

        Ok(())
    }

    /// Verifies that links are skipped by default and traversed only with `--follow-links`.
    #[cfg(unix)]
    #[test]
    fn test_symbolic_links_require_follow_links() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let input = dir.path().join("input");
        let linked_directory = dir.path().join("linked-directory");
        fs::create_dir(&input)?;
        fs::create_dir(&linked_directory)?;
        fs::write(dir.path().join("outside.txt"), "outside file")?;
        fs::write(
            linked_directory.join("inside-linked-dir.txt"),
            "inside linked dir",
        )?;
        std::os::unix::fs::symlink("../outside.txt", input.join("file-link.txt"))?;
        std::os::unix::fs::symlink("../linked-directory", input.join("directory-link"))?;

        let default_output = dir.path().join("default-output.txt");
        let args = get_test_args(&input, &default_output);
        let result = run_join_and_read_output(args)?;
        assert!(!result.contains("outside file"));
        assert!(!result.contains("inside linked dir"));

        let follow_output = dir.path().join("follow-output.txt");
        let mut args = get_test_args(&input, &follow_output);
        args.follow_links = true;
        let result = run_join_and_read_output(args)?;
        assert!(result.contains("outside file"));
        assert!(result.contains("inside linked dir"));

        Ok(())
    }

    /// Verifies that a named pipe is not treated as an input file.
    #[cfg(unix)]
    #[test]
    fn test_named_pipe_is_not_selected() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        dir.child("real.txt").write_str("real")?;
        let pipe = dir.path().join("pipe.txt");
        let status = std::process::Command::new("mkfifo").arg(&pipe).status()?;
        assert!(status.success());

        let output_file = dir.path().join("output.txt");
        let args = get_test_args(dir.path(), &output_file);
        let paths = find_paths(&args)?;

        assert_eq!(paths.len(), 1);
        assert!(paths[0].ends_with("real.txt"));

        Ok(())
    }
}
