use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MEBIBYTE: u64 = 1024 * 1024;
const MAX_STDOUT: u64 = 64 * MEBIBYTE;
const MAX_STDERR: u64 = MEBIBYTE;
const GRACE: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(25);
const SPAWN_ATTEMPTS: usize = 40;

pub struct Finished {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub killed: bool,
}

pub fn engine() -> PathBuf {
    std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .unwrap_or_else(|_| PathBuf::from("untwist"))
}

fn reader(
    stream: Option<impl Read + Send + 'static>,
    limit: u64,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stream) = stream {
            let mut stream = stream;
            let _ = stream.by_ref().take(limit).read_to_end(&mut bytes);
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
        bytes
    })
}

#[cfg(unix)]
fn own_group(command: &mut Command) {
    std::os::unix::process::CommandExt::process_group(command, 0);
}

#[cfg(not(unix))]
fn own_group(_: &mut Command) {}

#[cfg(unix)]
fn kill_group(child: &Child) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill_group(_: &Child) {}

fn kill(child: &mut Child) {
    kill_group(child);
    let _ = child.kill();
}

fn spawned(command: &mut Command) -> std::io::Result<Child> {
    let mut attempts = 1;
    loop {
        match command.spawn() {
            Err(error)
                if attempts < SPAWN_ATTEMPTS
                    && matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::ExecutableFileBusy
                    ) =>
            {
                attempts += 1;
                std::thread::sleep(POLL);
            }
            other => return other,
        }
    }
}

pub fn run(
    engine: &Path,
    args: &[OsString],
    cwd: &Path,
    limit: Duration,
) -> Result<Finished, String> {
    let mut command = Command::new(engine);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    own_group(&mut command);
    let mut child =
        spawned(&mut command).map_err(|error| format!("start {}: {error}", engine.display()))?;
    let stdout = reader(child.stdout.take(), MAX_STDOUT);
    let stderr = reader(child.stderr.take(), MAX_STDERR);
    let started = Instant::now();
    let deadline = limit + GRACE;
    let mut killed = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() > deadline => {
                kill(&mut child);
                killed = true;
                break child.wait().ok();
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(error) => {
                kill(&mut child);
                let _ = child.wait();
                return Err(format!("wait for the engine: {error}"));
            }
        }
    };
    kill_group(&child);
    let stdout = stdout.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();
    Ok(Finished {
        code: status.and_then(|status| status.code()),
        stdout,
        stderr,
        killed,
    })
}
