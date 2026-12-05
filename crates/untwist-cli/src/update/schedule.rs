use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::release::{Source, Version};
use super::{apply, Outcome};

pub const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
pub const STALE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Default)]
pub struct Notices {
    pending: Arc<Mutex<Vec<String>>>,
}

impl Notices {
    pub fn push(&self, notice: String) {
        if let Ok(mut pending) = self.pending.lock() {
            pending.push(notice);
        }
    }

    pub fn take(&self) -> Vec<String> {
        self.pending
            .lock()
            .map(|mut pending| std::mem::take(&mut *pending))
            .unwrap_or_default()
    }
}

pub fn installed_notice(running: Version, version: Version, path: &std::path::Path) -> String {
    format!(
        "untwist {version} was installed at {}; tool runs use it from now on, and restarting the \
         MCP server moves the server itself from {running} to {version}",
        path.display()
    )
}

pub fn once(
    source: &Source,
    running: Version,
    baseline: Version,
    exe: &std::path::Path,
    notices: &Notices,
) -> Version {
    let mut log = std::io::stderr();
    match apply(source, baseline, exe, &mut log) {
        Ok(Outcome::Installed { version, path }) => {
            notices.push(installed_notice(running, version, &path));
            version
        }
        Ok(_) => baseline,
        Err(failed) => {
            eprintln!(
                "untwist mcp: the update check failed: {}",
                untwist::printable(&failed.reason)
            );
            match failed.skip {
                Some(version) => {
                    eprintln!("untwist mcp: untwist {version} is not tried again until a restart");
                    version
                }
                None => baseline,
            }
        }
    }
}

pub fn spawn(source: Source, exe: PathBuf, notices: Notices, interval: Duration) {
    let running = Version::current();
    let spawned = std::thread::Builder::new()
        .name("untwist-update".to_string())
        .spawn(move || {
            super::install::clean_stale(&exe, STALE);
            let mut baseline = running;
            loop {
                baseline = once(&source, running, baseline, &exe, &notices);
                std::thread::sleep(interval);
            }
        });
    if let Err(error) = spawned {
        eprintln!("untwist mcp: the update check did not start: {error}");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::update::tests::{routes, serve};

    #[test]
    fn an_installed_update_is_announced_once_and_not_installed_again() {
        let script = b"#!/bin/sh\necho 'untwist 9.0.0'\n";
        let mock = serve(routes("v9.0.0", script, None));
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        std::fs::write(&exe, b"old").unwrap();
        let notices = Notices::default();
        let running = Version::release("v1.0.0").unwrap();

        let first = once(&mock.source, running, running, &exe, &notices);
        let second = once(&mock.source, running, first, &exe, &notices);

        assert_eq!(first, Version::release("v9.0.0").unwrap());
        assert_eq!(second, first);
        let taken = notices.take();
        assert_eq!(taken.len(), 1, "{taken:?}");
        assert!(
            taken[0].contains("untwist 9.0.0 was installed"),
            "{taken:?}"
        );
        assert!(taken[0].contains("from 1.0.0 to 9.0.0"), "{taken:?}");
        assert!(notices.take().is_empty());
        let fetched = mock.hits.lock().unwrap().clone();
        assert_eq!(
            fetched
                .iter()
                .filter(|path| path.as_str() == "/latest")
                .count(),
            2
        );
        assert_eq!(fetched.len(), 5, "{fetched:?}");
    }

    #[test]
    fn a_release_that_fails_its_checks_is_not_downloaded_again() {
        let script = b"#!/bin/sh\necho 'untwist 9.0.1'\n";
        let mock = serve(routes("v9.0.0", script, None));
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        std::fs::write(&exe, b"old").unwrap();
        let notices = Notices::default();
        let running = Version::release("v1.0.0").unwrap();

        let first = once(&mock.source, running, running, &exe, &notices);
        let second = once(&mock.source, running, first, &exe, &notices);

        assert_eq!(first, Version::release("v9.0.0").unwrap());
        assert_eq!(second, first);
        assert!(notices.take().is_empty());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        let fetched = mock.hits.lock().unwrap().clone();
        let archives = fetched
            .iter()
            .filter(|path| path.ends_with(".tar.gz"))
            .count();
        assert_eq!(archives, 1, "{fetched:?}");
    }
}
