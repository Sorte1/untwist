use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use untwist::libraries::sha256_hex;

use super::release::{self, Release, Version, CHECKSUM_SUFFIX};
use super::signature::{self, Key, SIGNATURE_SUFFIX};
use crate::wasm_supply::fetch::{Failure, Fetcher};

const MEBIBYTE: u64 = 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 512 * MEBIBYTE;
const MAX_CHECKSUM_BYTES: usize = 4096;
const MAX_SIGNATURE_BYTES: usize = 1024;
const VERSION_CHECK: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);

pub fn fetch(fetcher: &mut Fetcher, url: &str, log: &mut dyn Write) -> Result<Vec<u8>, String> {
    if let Some(reason) = fetcher.exhausted() {
        return Err(reason);
    }
    fetcher.fetch(url, log).map_err(|failure| match failure {
        Failure::Fetch(reason) => format!("{}: {reason}", untwist::printable(url)),
        Failure::Stderr(error) => error.to_string(),
    })
}

pub fn expected_checksum(text: &[u8], name: &str) -> Result<String, String> {
    let refused = || format!("{name}{CHECKSUM_SUFFIX} is not a SHA-256 checksum line for {name}");
    if text.len() > MAX_CHECKSUM_BYTES {
        return Err(refused());
    }
    let text = std::str::from_utf8(text).map_err(|_| refused())?;
    let line = text.lines().next().ok_or_else(refused)?;
    let mut fields = line.split_whitespace();
    let hash = fields.next().ok_or_else(refused)?.to_ascii_lowercase();
    let named = fields.next().map(|field| {
        let field = field.strip_prefix('*').unwrap_or(field);
        field.strip_prefix("./").unwrap_or(field).to_string()
    });
    let is_hex = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    let names_the_archive = named.as_deref() == Some(name);
    match is_hex && names_the_archive && fields.next().is_none() {
        true => Ok(hash),
        false => Err(refused()),
    }
}

pub fn verified(archive: &[u8], expected: &str, name: &str) -> Result<(), String> {
    let actual = sha256_hex(archive);
    match actual == expected {
        true => Ok(()),
        false => Err(format!(
            "the SHA-256 of {name} is {actual}, but its checksum file says {expected}; nothing was installed"
        )),
    }
}

fn limited(reader: impl Read, member: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BINARY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read {member} from the archive: {error}"))?;
    match bytes.len() as u64 > MAX_BINARY_BYTES {
        true => Err(format!(
            "{member} is larger than {} MiB",
            MAX_BINARY_BYTES / MEBIBYTE
        )),
        false => Ok(bytes),
    }
}

fn from_tar_gz(archive: &[u8], member: &str) -> Result<Vec<u8>, String> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let entries = tar
        .entries()
        .map_err(|error| format!("read the archive: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read the archive: {error}"))?;
        let path = entry
            .path()
            .map_err(|error| format!("read the archive: {error}"))?;
        if path.to_str() != Some(member) {
            continue;
        }
        if !entry.header().entry_type().is_file() {
            return Err(format!("{member} in the archive is not a regular file"));
        }
        return limited(entry, member);
    }
    Err(format!("the archive holds no {member}"))
}

fn from_zip(archive: &[u8], member: &str) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(archive))
        .map_err(|error| format!("read the archive: {error}"))?;
    let file = zip
        .by_name(member)
        .map_err(|_| format!("the archive holds no {member}"))?;
    if !file.is_file() {
        return Err(format!("{member} in the archive is not a regular file"));
    }
    limited(file, member)
}

pub fn extract(archive: &[u8], name: &str, member: &str) -> Result<Vec<u8>, String> {
    match name.ends_with(".zip") {
        true => from_zip(archive, member),
        false => from_tar_gz(archive, member),
    }
}

#[derive(Debug)]
pub enum Refusal {
    Retry(String),
    Final(String),
}

pub fn download(
    fetcher: &mut Fetcher,
    source: &release::Source,
    key: &Key,
    latest: &Release,
    target: &str,
    log: &mut dyn Write,
) -> Result<Vec<u8>, Refusal> {
    let name = release::archive_name(&latest.tag, target);
    let checksum = format!("{name}{CHECKSUM_SUFFIX}");
    let signed = format!("{name}{SIGNATURE_SUFFIX}");
    for wanted in [&name, &checksum, &signed] {
        if !latest.assets.iter().any(|asset| asset == wanted) {
            return Err(Refusal::Retry(format!(
                "release {} has no asset {wanted}",
                latest.tag
            )));
        }
    }
    let line =
        fetch(fetcher, &source.asset_url(&latest.tag, &checksum), log).map_err(Refusal::Retry)?;
    let sig =
        fetch(fetcher, &source.asset_url(&latest.tag, &signed), log).map_err(Refusal::Retry)?;
    if sig.len() > MAX_SIGNATURE_BYTES {
        return Err(Refusal::Final(format!("{signed} is not a signature")));
    }
    signature::verify(key, &line, &sig, &checksum).map_err(Refusal::Final)?;
    let expected = expected_checksum(&line, &name).map_err(Refusal::Final)?;
    let archive =
        fetch(fetcher, &source.asset_url(&latest.tag, &name), log).map_err(Refusal::Retry)?;
    verified(&archive, &expected, &name).map_err(Refusal::Final)?;
    extract(
        &archive,
        &name,
        &release::binary_member(&latest.tag, target),
    )
    .map_err(Refusal::Final)
}

pub fn can_stage(exe: &Path) -> Result<(), String> {
    let staged = staging_path(exe)?;
    write_staged(&staged, b"").map_err(|error| {
        format!(
            "cannot write next to {} ({error}); update it the way it was installed",
            exe.display()
        )
    })?;
    fs::remove_file(&staged).map_err(|error| format!("remove {}: {error}", staged.display()))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_staged_name(file: &str, name: &str) -> bool {
    name.strip_prefix(&format!(".{file}.update-"))
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(pid, stamp)| digits(pid) && digits(stamp))
}

fn is_old_name(file: &str, name: &str) -> bool {
    cfg!(windows)
        && name
            .strip_prefix(&format!("{file}.old"))
            .is_some_and(|rest| rest.is_empty() || rest.strip_prefix('-').is_some_and(digits))
}

fn is_generated(file: &str, name: &str) -> bool {
    is_staged_name(file, name) || is_old_name(file, name)
}

pub fn clean_stale(exe: &Path, age: Duration) {
    let (Some(dir), Some(file)) = (exe.parent(), exe.file_name().and_then(|name| name.to_str()))
    else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(|name| is_generated(file, name)) {
            continue;
        }
        let stale = entry
            .metadata()
            .ok()
            .filter(|meta| meta.is_file())
            .and_then(|meta| {
                meta.modified()
                    .ok()
                    .and_then(|modified| modified.elapsed().ok())
            });
        if stale.is_some_and(|elapsed| elapsed >= age) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn staging_path(exe: &Path) -> Result<PathBuf, String> {
    let dir = exe
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", exe.display()))?;
    let file = exe
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no file name", exe.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    Ok(dir.join(format!(".{file}.update-{}-{stamp}", std::process::id())))
}

fn write_staged(path: &Path, binary: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
    let mut file = options.open(path)?;
    file.write_all(binary)?;
    file.sync_all()
}

fn wait_bounded(child: &mut std::process::Child) -> Result<std::process::ExitStatus, String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Ok(status);
        }
        if started.elapsed() > VERSION_CHECK {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "it did not answer --version within {VERSION_CHECK:?}"
            ));
        }
        std::thread::sleep(POLL);
    }
}

fn started(path: &Path) -> io::Result<std::process::Child> {
    let mut attempts = 0;
    loop {
        let spawned = Command::new(path)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(POLL);
            }
            other => return other,
        }
    }
}

fn reports_version(path: &Path, expected: Version) -> Result<(), String> {
    let mut child =
        started(path).map_err(|error| format!("the downloaded binary does not start: {error}"))?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(stdout) = stdout.as_mut() {
            let _ = stdout.take(4096).read_to_string(&mut text);
        }
        text
    });
    let status = wait_bounded(&mut child)?;
    let printed = reader.join().unwrap_or_default();
    let wanted = format!("untwist {expected}");
    match status.success() && printed.trim() == wanted {
        true => Ok(()),
        false => Err(format!(
            "the downloaded binary printed {:?} for --version, not {wanted:?}",
            untwist::printable(printed.trim())
        )),
    }
}

#[cfg(not(windows))]
fn swap(staged: &Path, exe: &Path) -> io::Result<()> {
    fs::rename(staged, exe)
}

#[cfg(windows)]
fn swap(staged: &Path, exe: &Path) -> io::Result<()> {
    let mut old = exe.as_os_str().to_owned();
    old.push(".old");
    let old = PathBuf::from(old);
    let old = match fs::remove_file(&old) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            let mut busy = old.into_os_string();
            busy.push(format!("-{}", std::process::id()));
            PathBuf::from(busy)
        }
        _ => old,
    };
    fs::rename(exe, &old)?;
    if let Err(error) = fs::rename(staged, exe) {
        let _ = fs::rename(&old, exe);
        return Err(error);
    }
    Ok(())
}

pub fn replace(exe: &Path, binary: &[u8], expected: Version) -> Result<(), String> {
    let staged = staging_path(exe)?;
    write_staged(&staged, binary)
        .map_err(|error| format!("write {}: {error}", staged.display()))?;
    let placed = reports_version(&staged, expected).and_then(|()| {
        swap(&staged, exe).map_err(|error| format!("replace {}: {error}", exe.display()))
    });
    if placed.is_err() {
        let _ = fs::remove_file(&staged);
    }
    placed
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn tar_gz(member: &str, contents: &[u8]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder.append_data(&mut header, member, contents).unwrap();
        builder.into_inner().unwrap().finish().unwrap()
    }

    fn zipped(member: &str, contents: &[u8]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file(member, options).unwrap();
        writer.write_all(contents).unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn a_checksum_line_names_the_archive_it_checks() {
        let hash = "a".repeat(64);
        let name = "untwist-v1.0.0-x.tar.gz";
        for line in [
            format!("{hash}  {name}\n"),
            format!("{hash} *{name}"),
            format!("{hash}  ./{name}"),
            format!("{}  {name}", hash.to_uppercase()),
        ] {
            assert_eq!(
                expected_checksum(line.as_bytes(), name),
                Ok(hash.clone()),
                "{line}"
            );
        }
        for line in [
            format!("{hash}  other.tar.gz"),
            format!("{hash}  {name} extra"),
            hash.clone(),
            format!("\u{feff}{hash}  {name}"),
            "abc  x".to_string(),
            String::new(),
            format!("{}  {name}", "g".repeat(64)),
        ] {
            assert!(expected_checksum(line.as_bytes(), name).is_err(), "{line}");
        }
    }

    #[test]
    fn a_mismatched_archive_is_refused() {
        let archive = b"archive";
        assert!(verified(archive, &sha256_hex(archive), "a").is_ok());
        let refused = verified(archive, &"0".repeat(64), "a").unwrap_err();
        assert!(refused.contains("nothing was installed"), "{refused}");
    }

    #[test]
    fn the_binary_is_taken_from_its_exact_path_in_either_archive_format() {
        let member = "untwist-v1.0.0-t/untwist";
        let archive = tar_gz(member, b"binary");
        assert_eq!(extract(&archive, "a.tar.gz", member).unwrap(), b"binary");
        let missing = extract(&archive, "a.tar.gz", "untwist-v1.0.0-t/other").unwrap_err();
        assert!(missing.contains("holds no"), "{missing}");
        let member = "untwist-v1.0.0-t/untwist.exe";
        let archive = zipped(member, b"windows");
        assert_eq!(extract(&archive, "a.zip", member).unwrap(), b"windows");
        assert!(extract(b"not an archive", "a.zip", member).is_err());
        assert!(extract(b"not an archive", "a.tar.gz", member).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn only_stale_files_the_updater_made_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        fs::write(&exe, b"bin").unwrap();
        for name in [
            ".untwist.update-1-2",
            ".untwist.update-41-1764590000000000000",
            ".untwist.update-notes",
            ".untwist.update-1-2.bak",
            "untwist.old",
            "untwist.old-7",
            "untwist.older",
            "untwist.old-notes.txt",
            "other",
        ] {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        fs::create_dir(dir.path().join(".untwist.update-3-4")).unwrap();

        clean_stale(&exe, Duration::from_secs(3600));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 11);
        clean_stale(&exe, Duration::ZERO);

        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                ".untwist.update-1-2.bak",
                ".untwist.update-3-4",
                ".untwist.update-notes",
                "other",
                "untwist",
                "untwist.old",
                "untwist.old-7",
                "untwist.old-notes.txt",
                "untwist.older",
            ]
        );
    }

    #[test]
    fn the_windows_backup_names_are_matched_exactly() {
        let file = "untwist.exe";
        for name in ["untwist.exe.old", "untwist.exe.old-123"] {
            assert_eq!(is_generated(file, name), cfg!(windows), "{name}");
        }
        for name in [
            "untwist.exe.older",
            "untwist.exe.old-notes.txt",
            "untwist.exe.old-",
            "untwist.exe.old-1-2",
        ] {
            assert!(!is_generated(file, name), "{name}");
        }
        assert!(is_generated(file, ".untwist.exe.update-9-10"));
        assert!(!is_generated(file, ".untwist.exe.update-9-"));
        assert!(!is_generated(file, ".untwist.exe.update--10"));
    }

    #[cfg(unix)]
    #[test]
    fn staging_is_tried_before_anything_is_downloaded() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        fs::write(&exe, b"bin").unwrap();
        assert!(can_stage(&exe).is_ok());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let refused = can_stage(&exe);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert!(refused.unwrap_err().contains("cannot write next to"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_binary_that_reports_the_wrong_version_is_not_placed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        fs::write(&exe, b"old").unwrap();
        let wrong = b"#!/bin/sh\necho 'untwist 9.9.8'\n";

        let refused = replace(&exe, wrong, Version::release("v9.9.9").unwrap()).unwrap_err();

        assert!(refused.contains("9.9.8"), "{refused}");
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_binary_that_reports_the_expected_version_replaces_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("untwist");
        fs::write(&exe, b"old").unwrap();
        let right = b"#!/bin/sh\necho 'untwist 9.9.9'\n";

        replace(&exe, right, Version::release("v9.9.9").unwrap()).unwrap();

        assert_eq!(fs::read(&exe).unwrap(), right);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
