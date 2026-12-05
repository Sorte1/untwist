mod explain;
mod page;
mod params;
mod reader;
mod runner;
mod server;
mod tools;
mod workspace;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use rmcp::ServiceExt;

use crate::update::{self, release::Source, schedule};

pub const COMMAND: &str = "mcp";
pub const AUTO_UPDATE_ENV: &str = "UNTWIST_MCP_AUTO_UPDATE";
const CONFIG_FILE: &str = "mcp.json";

#[derive(Parser, Debug)]
#[command(
    name = "untwist mcp",
    about = "serve untwist's tools to an AI agent over the Model Context Protocol on stdio"
)]
struct Mcp {
    #[arg(
        long,
        value_name = "DIR",
        help = "the only directory the tools read and write (default: the current directory)"
    )]
    workspace: Option<PathBuf>,
    #[arg(
        long = "work-dir",
        value_name = "DIR",
        help = "where tool results are written, inside the workspace (default: .untwist-mcp)"
    )]
    work_dir: Option<PathBuf>,
    #[arg(
        long = "no-auto-update",
        help = "do not check GitHub for a newer release on start and every 24 hours (also \
                UNTWIST_MCP_AUTO_UPDATE=0, or {\"auto_update\": false} in the config file)"
    )]
    no_auto_update: bool,
}

fn is_off(value: &OsStr) -> bool {
    let value = value.to_string_lossy().trim().to_ascii_lowercase();
    matches!(value.as_str(), "0" | "false" | "off" | "no")
}

pub fn config_path(read: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| {
        read(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = set("XDG_CONFIG_HOME")
        .or_else(|| set("APPDATA"))
        .or_else(|| set("HOME").map(|home| home.join(".config")))?;
    Some(base.join("untwist").join(CONFIG_FILE))
}

fn config_turns_off(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(value) => value.get("auto_update") == Some(&serde_json::Value::Bool(false)),
        Err(error) => {
            eprintln!("untwist mcp: ignoring {}: {error}", path.display());
            false
        }
    }
}

pub fn auto_update(flag_off: bool, read: impl Fn(&str) -> Option<OsString>) -> bool {
    if flag_off {
        return false;
    }
    if read(AUTO_UPDATE_ENV).is_some_and(|value| is_off(&value)) {
        return false;
    }
    !config_path(read).is_some_and(|path| config_turns_off(&path))
}

fn start_updates(notices: &schedule::Notices) {
    let source = Source::github();
    if source.key.is_none() {
        eprintln!("untwist mcp: auto-update is off: {}", update::NO_KEY);
        return;
    }
    match update::installed_exe() {
        Ok(exe) => schedule::spawn(source, exe, notices.clone(), schedule::INTERVAL),
        Err(reason) => eprintln!("untwist mcp: auto-update is off: {reason}"),
    }
}

fn serve(options: &Mcp) -> Result<(), String> {
    let root = match &options.workspace {
        Some(root) => root.clone(),
        None => std::env::current_dir()
            .map_err(|error| format!("read the current directory: {error}"))?,
    };
    let workspace = workspace::Workspace::open(&root, options.work_dir.as_deref())?;
    let notices = schedule::Notices::default();
    if auto_update(options.no_auto_update, |name| std::env::var_os(name)) {
        start_updates(&notices);
    }
    let context = tools::Context {
        workspace,
        engine: runner::engine(),
        notices,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("start the runtime: {error}"))?;
    runtime.block_on(async move {
        let service = server::Server::new(context)
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|error| format!("start the MCP session: {error}"))?;
        service
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| format!("the MCP session ended: {error}"))
    })
}

pub fn dispatch() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != COMMAND {
        return None;
    }
    crate::shadowed_command_note(COMMAND);
    let name = OsString::from(format!("untwist {COMMAND}"));
    let parsed = Mcp::parse_from(std::iter::once(name).chain(args));
    Some(match serve(&parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("error: {}", untwist::printable(&reason));
            ExitCode::FAILURE
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn auto_update_is_on_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        assert!(auto_update(false, env(&[("XDG_CONFIG_HOME", home)])));
        assert!(!auto_update(true, env(&[("XDG_CONFIG_HOME", home)])));
        for off in ["0", "false", "OFF", "no"] {
            assert!(
                !auto_update(
                    false,
                    env(&[(AUTO_UPDATE_ENV, off), ("XDG_CONFIG_HOME", home)])
                ),
                "{off}"
            );
        }
        assert!(auto_update(
            false,
            env(&[(AUTO_UPDATE_ENV, "1"), ("XDG_CONFIG_HOME", home)])
        ));
    }

    #[test]
    fn the_config_file_can_turn_auto_update_off() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        let path = config_path(env(&[("XDG_CONFIG_HOME", home)])).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"auto_update": false}"#).unwrap();
        assert!(!auto_update(false, env(&[("XDG_CONFIG_HOME", home)])));
        std::fs::write(&path, r#"{"auto_update": true}"#).unwrap();
        assert!(auto_update(false, env(&[("XDG_CONFIG_HOME", home)])));
        std::fs::write(&path, "not json").unwrap();
        assert!(auto_update(false, env(&[("XDG_CONFIG_HOME", home)])));
    }

    #[test]
    fn the_config_file_sits_under_the_platform_config_directory() {
        assert_eq!(
            config_path(env(&[("HOME", "/home/u")])),
            Some(PathBuf::from("/home/u/.config/untwist/mcp.json"))
        );
        assert_eq!(
            config_path(env(&[
                ("APPDATA", "C:\\Users\\u\\AppData\\Roaming"),
                ("HOME", "/x")
            ])),
            Some(
                PathBuf::from("C:\\Users\\u\\AppData\\Roaming")
                    .join("untwist")
                    .join("mcp.json")
            )
        );
        assert_eq!(config_path(env(&[])), None);
    }
}
