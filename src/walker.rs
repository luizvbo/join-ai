use crate::cli::JoinArgs;
use ignore::WalkBuilder;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::io;
use std::path::{Component, Path, PathBuf};

/// Returns an absolute path with `.` and `..` components resolved, without touching the
/// filesystem. This lets `./out.txt` and `out.txt` compare equal even if `out.txt` does not
/// exist yet.
pub(crate) fn normalize_path(path: &Path) -> io::Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };

    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    Ok(normalized)
}

fn build_matcher(root: &Path, patterns: &[String]) -> anyhow::Result<Gitignore> {
    let mut builder = GitignoreBuilder::new(root);
    for pattern in patterns {
        builder.add_line(None, pattern)?;
    }
    Ok(builder.build()?)
}

fn matches(matcher: &Gitignore, path: &Path, is_dir: bool) -> bool {
    matcher.matched(path, is_dir).is_ignore()
}

/// This module is responsible for finding all files that match the user's criteria using the
/// `ignore` crate, which respects rules like `.gitignore`.
///
/// # Arguments
/// * `args` - A reference to the parsed `JoinArgs` containing all CLI options.
///
/// # Returns
/// A `Result` containing an iterator of file paths or walk errors.
pub fn find_files(
    args: &JoinArgs,
) -> anyhow::Result<impl Iterator<Item = anyhow::Result<PathBuf>>> {
    if !args.input_folder.is_dir() {
        anyhow::bail!(
            "input folder '{}' does not exist or is not a directory",
            args.input_folder.display()
        );
    }

    let input_folder = args.input_folder.clone();
    let mut walker_builder = WalkBuilder::new(&input_folder);
    walker_builder
        .follow_links(args.follow_links)
        .max_depth(args.max_depth)
        .hidden(!args.hidden);

    let include_matcher = args
        .patterns
        .as_deref()
        .map(|patterns| build_matcher(&input_folder, patterns))
        .transpose()?;
    let exclude_matcher = args
        .exclude
        .as_deref()
        .map(|patterns| build_matcher(&input_folder, patterns))
        .transpose()?;

    // Include and exclude filters run only after the walker has applied its ignore rules.
    // Excluding a directory also stops the walker from descending into it.
    walker_builder.filter_entry(move |entry| {
        let path = entry.path();
        let is_dir = entry
            .file_type()
            .is_some_and(|file_type| file_type.is_dir());

        if exclude_matcher
            .as_ref()
            .is_some_and(|matcher| matches(matcher, path, is_dir))
        {
            return false;
        }
        if is_dir {
            return true;
        }
        include_matcher
            .as_ref()
            .is_none_or(|matcher| matches(matcher, path, false))
    });

    let output_file_path = normalize_path(&args.output_file)?;
    let walker = walker_builder.build();

    Ok(walker.filter_map(move |result| match result {
        Err(err) => Some(Err(anyhow::Error::new(err))),
        Ok(entry) => {
            if let Some(err) = entry.error() {
                return Some(Err(anyhow::Error::new(err.clone())));
            }

            let path = entry.path().to_path_buf();
            match normalize_path(&path) {
                Ok(normalized_path) if normalized_path == output_file_path => return None,
                Ok(_) => {}
                Err(err) => return Some(Err(anyhow::Error::new(err))),
            }

            match entry.metadata() {
                Ok(metadata) if metadata.is_file() => Some(Ok(entry.into_path())),
                Ok(_) => None,
                Err(err) => Some(Err(anyhow::Error::new(err))),
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that `./out.txt` and `out.txt` resolve to the same path, so the output file
    /// is excluded regardless of how the walker spelled it.
    #[test]
    fn test_normalize_path_matches_dot_prefixed_and_parent_paths() -> io::Result<()> {
        let plain = normalize_path(Path::new("out.txt"))?;
        assert_eq!(normalize_path(Path::new("./out.txt"))?, plain);
        assert_eq!(normalize_path(Path::new("src/../out.txt"))?, plain);
        Ok(())
    }
}
