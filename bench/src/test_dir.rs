// Copyright 2026 Joseph Anthony Abbott III
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A temporary folder for one test, removed when the test ends.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// An empty folder in the system's temporary folder, removed on drop.
pub(crate) struct TestDir(PathBuf);

impl TestDir {
    /// Creates an empty folder whose name holds `name`, the process ID, and a counter, so tests
    /// that run at the same time never share one.
    pub(crate) fn new(name: &str) -> TestDir {
        // Only uniqueness matters, so no ordering with other memory is needed.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hardshell-bench-test-{}-{number}-{name}",
            std::process::id()
        ));
        if path.exists() {
            fs::remove_dir_all(&path).unwrap();
        }
        fs::create_dir_all(&path).unwrap();
        TestDir(path)
    }

    /// The folder's path.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        // Best-effort cleanup: a folder left behind in the temporary folder doesn't change any
        // test's result, and a panic here would hide the test's own failure.
        let _ = fs::remove_dir_all(&self.0);
    }
}
