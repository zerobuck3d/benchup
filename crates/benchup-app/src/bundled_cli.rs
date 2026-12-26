//! Locates the `benchup` command-line tool that desktop packages ship in the
//! same directory as the app executable.
//!
//! The returned path is only guaranteed for as long as the app runs. An
//! AppImage mounts at a different location on every launch, so do not write
//! the path to files that outlive the session unless the platform keeps it
//! stable.

use std::path::{Path, PathBuf};

/// File name of the command-line tool on this platform.
pub(crate) const FILE_NAME: &str = if cfg!(windows) {
    "benchup.exe"
} else {
    "benchup"
};

/// Path of the `benchup` tool shipped with the running app, when there is one.
pub(crate) fn path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    beside(&executable).or_else(|| beside(&executable.canonicalize().ok()?))
}

fn beside(app_executable: &Path) -> Option<PathBuf> {
    let candidate = app_executable.parent()?.join(FILE_NAME);
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_tool_beside_the_app_executable() {
        let directory = tempfile::tempdir().unwrap();
        let app = directory.path().join("benchup-app");
        std::fs::write(&app, b"").unwrap();
        assert_eq!(beside(&app), None);

        let tool = directory.path().join(FILE_NAME);
        std::fs::write(&tool, b"").unwrap();
        assert_eq!(beside(&app), Some(tool));
    }

    #[test]
    fn ignores_a_directory_named_like_the_tool() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join(FILE_NAME)).unwrap();
        assert_eq!(beside(&directory.path().join("benchup-app")), None);
    }
}
