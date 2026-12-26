//! The working files of a test.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

thread_local! {
    static FOLDER: Folder = {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("owlmake_test_{}_{number}", std::process::id()));
        // What a process of the same number was stopped before it could remove.
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
        Folder(folder)
    };
}

/// The folder a test keeps its working files in, which no other test is given. A test
/// has a thread of its own, and the folder is removed with all it holds when that
/// thread ends, whether the test passed or failed.
pub fn dir() -> PathBuf {
    FOLDER.with(|folder| folder.0.clone())
}
