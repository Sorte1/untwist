use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const DEFAULT_WORK_DIR: &str = ".untwist-mcp";

#[derive(Debug)]
pub struct Workspace {
    root: PathBuf,
    work: PathBuf,
    runs: AtomicU64,
}

fn canonical(path: &Path, what: &str) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|error| format!("{what} {}: {error}", path.display()))
}

fn climbs(text: &str) -> bool {
    Path::new(text).components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn is_home_or_top(root: &Path) -> bool {
    root.parent().is_none()
        || crate::homes(|name| std::env::var_os(name))
            .into_iter()
            .filter_map(|home| home.canonicalize().ok())
            .any(|home| home == root)
}

fn is_hidden(relative: &Path) -> bool {
    relative.components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => false,
    })
}

fn label(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                true => c,
                false => '_',
            },
        )
        .take(48)
        .collect();
    match cleaned.trim_matches('.').is_empty() {
        true => "input".to_string(),
        false => cleaned.trim_start_matches('.').to_string(),
    }
}

impl Workspace {
    pub fn open(root: &Path, work: Option<&Path>) -> Result<Self, String> {
        let root = canonical(root, "the workspace root")?;
        if !root.is_dir() {
            return Err(format!(
                "the workspace root {} is not a directory",
                root.display()
            ));
        }
        if is_home_or_top(&root) {
            return Err(format!(
                "refusing {} as the workspace: it is the home directory or a filesystem root; \
                 pass --workspace with the project directory to analyse",
                root.display()
            ));
        }
        let wanted = match work {
            Some(work) if work.is_absolute() => work.to_path_buf(),
            Some(work) => root.join(work),
            None => root.join(DEFAULT_WORK_DIR),
        };
        let lexical = wanted
            .components()
            .any(|part| matches!(part, Component::ParentDir));
        if lexical || !wanted.starts_with(&root) {
            return Err(format!(
                "the work directory {} must be a directory inside the workspace root {}",
                wanted.display(),
                root.display()
            ));
        }
        fs::create_dir_all(&wanted)
            .map_err(|error| format!("create the work directory {}: {error}", wanted.display()))?;
        let work = canonical(&wanted, "the work directory")?;
        if !work.starts_with(&root) || work == root {
            return Err(format!(
                "the work directory {} must be a directory inside the workspace root {}",
                work.display(),
                root.display()
            ));
        }
        Ok(Self {
            root,
            work,
            runs: AtomicU64::new(0),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn work(&self) -> &Path {
        &self.work
    }

    pub fn resolve(&self, given: &str) -> Result<PathBuf, String> {
        if given.is_empty() {
            return Err("the path is empty".to_string());
        }
        if given.contains('\0') {
            return Err("the path holds a NUL character".to_string());
        }
        let outside = || {
            format!(
                "{} is not inside the workspace {}; only paths inside it can be used",
                untwist::printable(given),
                self.root.display()
            )
        };
        let joined = match Path::new(given).is_absolute() {
            true if Path::new(given).starts_with(&self.root) => PathBuf::from(given),
            true => return Err(outside()),
            false if climbs(given) => {
                return Err(format!(
                    "{} climbs out with .. or names a root; give a path inside the workspace {}",
                    untwist::printable(given),
                    self.root.display()
                ))
            }
            false => self.root.join(given),
        };
        let resolved = canonical(&joined, "cannot open")?;
        let Ok(relative) = resolved.strip_prefix(&self.root) else {
            return Err(outside());
        };
        if !resolved.starts_with(&self.work) && is_hidden(relative) {
            return Err(format!(
                "{} is a hidden file or directory (a name starting with a dot); those are not \
                 available outside the work directory",
                untwist::printable(given)
            ));
        }
        Ok(resolved)
    }

    pub fn existing_file(&self, given: &str) -> Result<PathBuf, String> {
        let path = self.resolve(given)?;
        match path.is_file() {
            true => Ok(path),
            false => Err(format!("{} is not a file", untwist::printable(given))),
        }
    }

    pub fn fresh_dir(&self, kind: &str, name: &str) -> Result<PathBuf, String> {
        loop {
            let number = self.runs.fetch_add(1, Ordering::Relaxed) + 1;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs());
            let dir = self
                .work
                .join(format!("{kind}-{stamp}-{number}-{}", label(name)));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("create {}: {error}", dir.display()));
                }
            }
        }
    }

    pub fn shown(&self, path: &Path) -> String {
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        let text = relative.display().to_string();
        match text.is_empty() {
            true => ".".to_string(),
            false => untwist::printable(&text).into_owned(),
        }
    }
}

pub fn file_label(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| "input".to_string(), label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("a.js"), "a").unwrap();
        fs::write(dir.path().join("secret.js"), "s").unwrap();
        let workspace = Workspace::open(&root, None).unwrap();
        (dir, workspace)
    }

    #[test]
    fn a_relative_path_inside_the_root_resolves() {
        let (_dir, workspace) = workspace();
        let path = workspace.existing_file("a.js").unwrap();
        assert!(path.starts_with(workspace.root()));
        assert_eq!(workspace.shown(&path), "a.js");
    }

    #[test]
    fn a_path_that_climbs_out_is_refused_before_it_is_opened() {
        let (_dir, workspace) = workspace();
        for given in ["../secret.js", "sub/../../secret.js", "./../secret.js"] {
            let refused = workspace.resolve(given).unwrap_err();
            assert!(refused.contains("climbs out"), "{given}: {refused}");
        }
    }

    #[test]
    fn an_absolute_path_outside_the_root_is_refused() {
        let (dir, workspace) = workspace();
        let outside = dir.path().join("secret.js");
        let refused = workspace.resolve(outside.to_str().unwrap()).unwrap_err();
        assert!(refused.contains("not inside the workspace"), "{refused}");
        let inside = workspace.root().join("a.js");
        assert!(workspace.resolve(inside.to_str().unwrap()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_that_leads_out_of_the_root_is_refused() {
        let (dir, workspace) = workspace();
        let link = workspace.root().join("link.js");
        std::os::unix::fs::symlink(dir.path().join("secret.js"), &link).unwrap();
        let dir_link = workspace.root().join("up");
        std::os::unix::fs::symlink(dir.path(), &dir_link).unwrap();
        for given in ["link.js", "up/secret.js"] {
            let refused = workspace.resolve(given).unwrap_err();
            assert!(
                refused.contains("not inside the workspace"),
                "{given}: {refused}"
            );
        }
    }

    #[test]
    fn the_work_directory_must_sit_inside_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        let outside = dir.path().join("work");
        let refused = Workspace::open(&root, Some(&outside)).unwrap_err();
        assert!(refused.contains("inside the workspace"), "{refused}");
        let refused = Workspace::open(&root, Some(Path::new("."))).unwrap_err();
        assert!(refused.contains("inside the workspace"), "{refused}");
        let opened = Workspace::open(&root, Some(Path::new("out"))).unwrap();
        assert!(opened.work().ends_with("out"));
    }

    #[test]
    fn fresh_directories_are_distinct_and_named_safely() {
        let (_dir, workspace) = workspace();
        let first = workspace.fresh_dir("run", "../../evil name.js").unwrap();
        let second = workspace.fresh_dir("run", "../../evil name.js").unwrap();
        assert_ne!(first, second);
        assert!(first.starts_with(workspace.work()));
        let name = first.file_name().unwrap().to_str().unwrap();
        assert!(!name.contains('/') && !name.contains(' '), "{name}");
    }

    #[test]
    fn hidden_names_are_refused_outside_the_work_directory() {
        let (_dir, workspace) = workspace();
        fs::create_dir(workspace.root().join(".ssh")).unwrap();
        fs::write(workspace.root().join(".ssh/id"), "key").unwrap();
        fs::write(workspace.root().join(".env"), "TOKEN=1").unwrap();
        for given in [".ssh/id", ".env", ".ssh"] {
            let refused = workspace.resolve(given).unwrap_err();
            assert!(refused.contains("hidden"), "{given}: {refused}");
        }
        let run = workspace.fresh_dir("run", "a.js").unwrap();
        assert!(workspace.resolve(&workspace.shown(&run)).is_ok());
    }

    #[test]
    fn the_home_directory_and_a_root_are_not_workspaces() {
        let refused = Workspace::open(Path::new("/"), None).unwrap_err();
        assert!(refused.contains("filesystem root"), "{refused}");
    }

    #[test]
    fn a_missing_or_empty_path_is_refused() {
        let (_dir, workspace) = workspace();
        assert!(workspace.resolve("").is_err());
        assert!(workspace.resolve("missing.js").is_err());
        assert!(workspace.existing_file(".").is_err());
    }
}
