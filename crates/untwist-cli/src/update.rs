pub(crate) mod install;
pub(crate) mod release;
pub(crate) mod schedule;
pub(crate) mod signature;

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;

use crate::wasm_supply::fetch::{Fetcher, Limits};
use release::{Release, Source, Verdict, Version};

pub const COMMAND: &str = "update";
const MEBIBYTE: u64 = 1024 * 1024;

pub const LIMITS: Limits = Limits {
    references: 8,
    response_bytes: 256 * MEBIBYTE,
    total_bytes: 600 * MEBIBYTE,
    redirects: 5,
    phase: Duration::from_secs(900),
    request: Duration::from_secs(600),
    flag: "untwist update",
    items: "files",
};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Current(Version),
    Ahead { running: Version, latest: Version },
    Available(Version),
    Installed { version: Version, path: PathBuf },
}

impl Outcome {
    pub fn describe(&self) -> String {
        match self {
            Outcome::Current(version) => format!("untwist {version} is the latest release"),
            Outcome::Ahead { running, latest } => format!(
                "untwist {running} is newer than the latest release {latest}; nothing to do"
            ),
            Outcome::Available(version) => {
                format!("untwist {version} is available; run `untwist update` to install it")
            }
            Outcome::Installed { version, path } => {
                format!("installed untwist {version} at {}", path.display())
            }
        }
    }
}

#[derive(Debug)]
pub struct Failed {
    pub reason: String,
    pub skip: Option<Version>,
}

impl From<String> for Failed {
    fn from(reason: String) -> Self {
        Failed { reason, skip: None }
    }
}

pub const NO_KEY: &str = "this build carries no release signing key, so it cannot check a \
                          release; install the new version by hand";

fn fetcher(source: &Source) -> Fetcher {
    Fetcher::new(source.is_loopback(), LIMITS)
}

fn latest(fetcher: &mut Fetcher, source: &Source, log: &mut dyn Write) -> Result<Release, String> {
    let body = install::fetch(fetcher, &source.latest, log)?;
    release::parse_latest(&body)
}

pub fn check(source: &Source, running: Version, log: &mut dyn Write) -> Result<Outcome, String> {
    let latest = latest(&mut fetcher(source), source, log)?;
    Ok(match release::verdict(running, latest.version) {
        Verdict::Newer => Outcome::Available(latest.version),
        Verdict::Current => Outcome::Current(running),
        Verdict::Older => Outcome::Ahead {
            running,
            latest: latest.version,
        },
    })
}

pub fn apply(
    source: &Source,
    running: Version,
    exe: &Path,
    log: &mut dyn Write,
) -> Result<Outcome, Failed> {
    let mut fetcher = fetcher(source);
    let latest = latest(&mut fetcher, source, log)?;
    match release::verdict(running, latest.version) {
        Verdict::Current => return Ok(Outcome::Current(running)),
        Verdict::Older => {
            return Ok(Outcome::Ahead {
                running,
                latest: latest.version,
            })
        }
        Verdict::Newer => {}
    }
    let refused = |reason: String| Failed {
        reason,
        skip: Some(latest.version),
    };
    let target = release::target()
        .ok_or_else(|| refused("the releases have no build for this platform".to_string()))?;
    let key = source.key.ok_or_else(|| refused(NO_KEY.to_string()))?;
    install::can_stage(exe).map_err(refused)?;
    let binary =
        install::download(&mut fetcher, source, &key, &latest, target, log).map_err(|refusal| {
            match refusal {
                install::Refusal::Retry(reason) => Failed::from(reason),
                install::Refusal::Final(reason) => refused(reason),
            }
        })?;
    install::replace(exe, &binary, latest.version).map_err(refused)?;
    Ok(Outcome::Installed {
        version: latest.version,
        path: exe.to_path_buf(),
    })
}

fn in_cargo_target(path: &Path) -> bool {
    path.ancestors()
        .any(|dir| dir.join("CACHEDIR.TAG").is_file() && dir.join(".rustc_info.json").is_file())
}

pub fn installed_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .map_err(|error| format!("cannot locate the running binary: {error}"))?;
    match in_cargo_target(&exe) {
        true => Err(format!(
            "{} is a cargo build; rebuild it or install a release instead of updating it in place",
            exe.display()
        )),
        false => Ok(exe),
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "untwist update",
    about = "replace this binary with the latest untwist release from GitHub, checked against \
             the release's SHA-256 file and its Ed25519 signature by the key built into this \
             binary; never installs a pre-release or an older version"
)]
struct Update {
    #[arg(long, help = "only say whether a newer release exists")]
    check: bool,
}

fn run(update: &Update) -> Result<String, String> {
    let source = Source::github();
    let mut log = std::io::stderr();
    let running = Version::current();
    if update.check {
        return check(&source, running, &mut log).map(|outcome| outcome.describe());
    }
    let exe = installed_exe()?;
    install::clean_stale(&exe, schedule::STALE);
    apply(&source, running, &exe, &mut log)
        .map(|outcome| outcome.describe())
        .map_err(|failed| failed.reason)
}

pub fn dispatch() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != COMMAND {
        return None;
    }
    crate::shadowed_command_note(COMMAND);
    let name = OsString::from(format!("untwist {COMMAND}"));
    let parsed = Update::parse_from(std::iter::once(name).chain(args));
    Some(match run(&parsed) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("error: {}", untwist::printable(&reason));
            ExitCode::FAILURE
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    pub struct Mock {
        pub source: Source,
        pub hits: Arc<Mutex<Vec<String>>>,
    }

    pub fn serve(routes: HashMap<String, Vec<u8>>) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(Mutex::new(Vec::new()));
        let seen = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let text = String::from_utf8_lossy(&request[..read]).to_string();
                let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
                seen.lock().unwrap().push(path.clone());
                let (status, body) = match routes.get(&path) {
                    Some(body) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Mock {
            source: Source {
                latest: format!("{origin}/latest"),
                download: format!("{origin}/download"),
                key: Some(signature::tests::public(&signature::tests::pair(SIGNER))),
            },
            hits,
        }
    }

    pub fn release_json(tag: &str, prerelease: bool, assets: &[String]) -> Vec<u8> {
        let assets: Vec<_> = assets
            .iter()
            .map(|name| serde_json::json!({ "name": name }))
            .collect();
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": prerelease, "assets": assets })
            .to_string()
            .into_bytes()
    }

    pub const SIGNER: u8 = 3;

    pub fn routes(tag: &str, binary: &[u8], checksum: Option<String>) -> HashMap<String, Vec<u8>> {
        let target = release::target().unwrap();
        let name = release::archive_name(tag, target);
        let archive = match release::is_windows(target) {
            true => Vec::new(),
            false => install::tests::tar_gz(&release::binary_member(tag, target), binary),
        };
        let line = checksum.unwrap_or_else(|| untwist::libraries::sha256_hex(&archive));
        let checksum_name = format!("{name}{}", release::CHECKSUM_SUFFIX);
        let signature_name = format!("{name}{}", signature::SIGNATURE_SUFFIX);
        let checksum_file = format!("{line}  {name}\n").into_bytes();
        let signed = signature::tests::pair(SIGNER).sign(&checksum_file);
        HashMap::from([
            (
                "/latest".to_string(),
                release_json(
                    tag,
                    false,
                    &[name.clone(), checksum_name.clone(), signature_name.clone()],
                ),
            ),
            (format!("/download/{tag}/{checksum_name}"), checksum_file),
            (
                format!("/download/{tag}/{signature_name}"),
                signed.as_ref().to_vec(),
            ),
            (format!("/download/{tag}/{name}"), archive),
        ])
    }

    fn version(text: &str) -> Version {
        Version::release(text).unwrap()
    }

    fn script(version: &str) -> Vec<u8> {
        format!("#!/bin/sh\necho 'untwist {version}'\n").into_bytes()
    }

    fn installed() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        std::fs::write(&exe, b"old").unwrap();
        (dir, exe)
    }

    #[cfg(unix)]
    #[test]
    fn a_newer_release_is_downloaded_checked_and_placed() {
        let mock = serve(routes("v9.0.0", &script("9.0.0"), None));
        let (_dir, exe) = installed();

        let outcome = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new()).unwrap();

        assert_eq!(
            outcome,
            Outcome::Installed {
                version: version("v9.0.0"),
                path: exe.clone()
            }
        );
        assert_eq!(std::fs::read(&exe).unwrap(), script("9.0.0"));
    }

    #[test]
    fn an_older_or_equal_release_is_never_installed() {
        let mock = serve(routes("v1.0.0", &script("1.0.0"), None));
        let (_dir, exe) = installed();

        let same = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new()).unwrap();
        let older = apply(&mock.source, version("v2.0.0"), &exe, &mut Vec::new()).unwrap();

        assert_eq!(same, Outcome::Current(version("v1.0.0")));
        assert_eq!(
            older,
            Outcome::Ahead {
                running: version("v2.0.0"),
                latest: version("v1.0.0")
            }
        );
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(*mock.hits.lock().unwrap(), ["/latest", "/latest"]);
    }

    #[test]
    fn a_pre_release_is_never_installed() {
        let mut routes = routes("v9.0.0", &script("9.0.0"), None);
        let assets = vec!["x".to_string()];
        routes.insert("/latest".into(), release_json("v9.0.0", true, &assets));
        let mock = serve(routes);
        let (_dir, exe) = installed();

        let refused = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new())
            .unwrap_err()
            .reason;

        assert!(refused.contains("pre-release"), "{refused}");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(*mock.hits.lock().unwrap(), ["/latest"]);
    }

    #[test]
    fn a_suffixed_tag_is_never_installed() {
        let mut routes = routes("v9.0.0", &script("9.0.0"), None);
        routes.insert("/latest".into(), release_json("v9.0.0-rc.1", false, &[]));
        let mock = serve(routes);
        let (_dir, exe) = installed();

        let refused = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new())
            .unwrap_err()
            .reason;

        assert!(refused.contains("not a plain"), "{refused}");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn an_archive_that_does_not_match_its_checksum_is_not_installed() {
        let mock = serve(routes("v9.0.0", &script("9.0.0"), Some("0".repeat(64))));
        let (dir, exe) = installed();

        let refused = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new())
            .unwrap_err()
            .reason;

        assert!(refused.contains("checksum file says"), "{refused}");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    fn signature_route(tag: &str) -> String {
        let name = release::archive_name(tag, release::target().unwrap());
        format!("/download/{tag}/{name}{}", signature::SIGNATURE_SUFFIX)
    }

    #[test]
    fn a_checksum_file_signed_by_another_key_is_refused_before_the_archive_is_fetched() {
        let mut routes = routes("v9.0.0", &script("9.0.0"), None);
        let checksum = routes
            .iter()
            .find(|(path, _)| path.ends_with(release::CHECKSUM_SUFFIX))
            .map(|(_, body)| body.clone())
            .unwrap();
        let forged = signature::tests::pair(SIGNER + 1).sign(&checksum);
        routes.insert(signature_route("v9.0.0"), forged.as_ref().to_vec());
        let mock = serve(routes);
        let (dir, exe) = installed();

        let failed = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new()).unwrap_err();

        assert!(failed.reason.contains("signature"), "{}", failed.reason);
        assert_eq!(failed.skip, Some(version("v9.0.0")));
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        let hits = mock.hits.lock().unwrap().clone();
        assert!(
            hits.iter()
                .all(|path| !path.ends_with(".tar.gz") && !path.ends_with(".zip")),
            "{hits:?}"
        );
    }

    #[test]
    fn a_release_without_a_signature_is_not_installed() {
        let mut routes = routes("v9.0.0", &script("9.0.0"), None);
        let name = release::archive_name("v9.0.0", release::target().unwrap());
        let checksum = format!("{name}{}", release::CHECKSUM_SUFFIX);
        routes.insert(
            "/latest".into(),
            release_json("v9.0.0", false, &[name.clone(), checksum]),
        );
        let mock = serve(routes);
        let (_dir, exe) = installed();

        let failed = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new()).unwrap_err();

        assert!(failed.reason.contains("has no asset"), "{}", failed.reason);
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn a_build_without_a_release_key_installs_nothing() {
        let mut mock = serve(routes("v9.0.0", &script("9.0.0"), None));
        mock.source.key = None;
        let (_dir, exe) = installed();

        let failed = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new()).unwrap_err();

        assert_eq!(failed.reason, NO_KEY);
        assert_eq!(*mock.hits.lock().unwrap(), ["/latest"]);
    }

    #[test]
    fn a_release_without_this_platform_is_reported() {
        let mut routes = routes("v9.0.0", &script("9.0.0"), None);
        routes.insert("/latest".into(), release_json("v9.0.0", false, &[]));
        let mock = serve(routes);
        let (_dir, exe) = installed();

        let refused = apply(&mock.source, version("v1.0.0"), &exe, &mut Vec::new())
            .unwrap_err()
            .reason;

        assert!(refused.contains("has no asset"), "{refused}");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn check_only_reads_the_latest_release() {
        let mock = serve(routes("v9.0.0", &script("9.0.0"), None));

        let outcome = check(&mock.source, version("v1.0.0"), &mut Vec::new()).unwrap();

        assert_eq!(outcome, Outcome::Available(version("v9.0.0")));
        assert_eq!(*mock.hits.lock().unwrap(), ["/latest"]);
    }

    #[test]
    fn a_cargo_target_directory_is_not_updated_in_place() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("CACHEDIR.TAG"), b"").unwrap();
        std::fs::write(dir.path().join(".rustc_info.json"), b"{}").unwrap();
        let exe = dir.path().join("release").join("untwist");
        assert!(in_cargo_target(&exe));
        assert!(!in_cargo_target(Path::new("/nonexistent/bin/untwist")));
    }
}
