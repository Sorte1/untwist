use std::cmp::Ordering;
use std::fmt;

use serde::Deserialize;

pub const LATEST_URL: &str = "https://api.github.com/repos/Sorte1/untwist/releases/latest";
pub const DOWNLOAD_URL: &str = "https://github.com/Sorte1/untwist/releases/download";
pub const CHECKSUM_SUFFIX: &str = ".sha256";

#[derive(Clone, Debug)]
pub struct Source {
    pub latest: String,
    pub download: String,
    pub key: Option<super::signature::Key>,
}

impl Source {
    pub fn github() -> Self {
        Self {
            latest: LATEST_URL.to_string(),
            download: DOWNLOAD_URL.to_string(),
            key: super::signature::release_key(),
        }
    }

    pub fn is_loopback(&self) -> bool {
        crate::library_cache::is_loopback(&self.latest)
            && crate::library_cache::is_loopback(&self.download)
    }

    pub fn asset_url(&self, tag: &str, name: &str) -> String {
        format!("{}/{tag}/{name}", self.download.trim_end_matches('/'))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre_release: bool,
}

fn number(text: &str) -> Option<u64> {
    let plain = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let canonical = text == "0" || !text.starts_with('0');
    (plain && canonical).then(|| text.parse().ok()).flatten()
}

impl Version {
    fn parts(core: &str) -> Option<(u64, u64, u64)> {
        let mut parts = core.split('.');
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = number(parts.next()?)?;
        parts.next().is_none().then_some((major, minor, patch))
    }

    pub fn release(text: &str) -> Option<Self> {
        let (major, minor, patch) = Self::parts(text.strip_prefix('v').unwrap_or(text))?;
        Some(Self {
            major,
            minor,
            patch,
            pre_release: false,
        })
    }

    pub fn running(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let core = text.split('+').next().unwrap_or(text);
        let (core, pre_release) = match core.split_once('-') {
            Some((core, _)) => (core, true),
            None => (core, false),
        };
        let (major, minor, patch) = Self::parts(core)?;
        Some(Self {
            major,
            minor,
            patch,
            pre_release,
        })
    }

    pub fn current() -> Self {
        Self::running(env!("CARGO_PKG_VERSION")).unwrap_or(Self {
            major: 0,
            minor: 0,
            patch: 0,
            pre_release: true,
        })
    }

    pub fn tag(&self) -> String {
        format!("v{self}")
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| other.pre_release.cmp(&self.pre_release))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if self.pre_release {
            f.write_str("-pre")?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct ReleaseJson {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<AssetJson>,
}

#[derive(Deserialize)]
struct AssetJson {
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    pub assets: Vec<String>,
}

pub fn parse_latest(body: &[u8]) -> Result<Release, String> {
    let json: ReleaseJson = serde_json::from_slice(body)
        .map_err(|error| format!("the release answer is not the expected JSON: {error}"))?;
    if json.draft || json.prerelease {
        return Err(format!(
            "the latest release {} is a draft or a pre-release",
            untwist::printable(&json.tag_name)
        ));
    }
    let version = Version::release(&json.tag_name).ok_or_else(|| {
        format!(
            "the latest release tag {} is not a plain vX.Y.Z release",
            untwist::printable(&json.tag_name)
        )
    })?;
    Ok(Release {
        tag: version.tag(),
        version,
        assets: json.assets.into_iter().map(|asset| asset.name).collect(),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Current,
    Older,
    Newer,
}

pub fn verdict(running: Version, latest: Version) -> Verdict {
    match latest.cmp(&running) {
        Ordering::Greater => Verdict::Newer,
        Ordering::Equal => Verdict::Current,
        Ordering::Less => Verdict::Older,
    }
}

pub fn target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") if cfg!(target_env = "gnu") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") if cfg!(target_env = "gnu") => Some("aarch64-unknown-linux-gnu"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("windows", "x86_64") if cfg!(target_env = "msvc") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

pub fn is_windows(target: &str) -> bool {
    target.contains("-windows-")
}

pub fn archive_name(tag: &str, target: &str) -> String {
    let extension = match is_windows(target) {
        true => "zip",
        false => "tar.gz",
    };
    format!("untwist-{tag}-{target}.{extension}")
}

pub fn binary_member(tag: &str, target: &str) -> String {
    let file = match is_windows(target) {
        true => "untwist.exe",
        false => "untwist",
    };
    format!("untwist-{tag}-{target}/{file}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(text: &str) -> Version {
        Version::release(text).unwrap()
    }

    #[test]
    fn a_release_tag_is_a_plain_three_part_version() {
        assert_eq!(release("v0.7.0").to_string(), "0.7.0");
        assert_eq!(release("1.20.3").tag(), "v1.20.3");
        for refused in [
            "v0.7.0-rc.1",
            "v0.7",
            "v0.7.0.1",
            "v01.2.3",
            "v1.2.x",
            "",
            "v",
            "latest",
            "v1.2.3+build",
        ] {
            assert_eq!(Version::release(refused), None, "{refused}");
        }
    }

    #[test]
    fn versions_order_by_number_and_a_pre_release_sorts_before_its_release() {
        assert!(release("v0.10.0") > release("v0.9.9"));
        assert!(release("v1.0.0") > release("v0.99.99"));
        let candidate = Version::running("0.7.0-rc.1").unwrap();
        assert!(release("v0.7.0") > candidate);
        assert!(release("v0.6.9") < candidate);
        assert_eq!(Version::running("0.7.0+abc"), Some(release("v0.7.0")));
    }

    #[test]
    fn the_verdict_never_offers_an_older_or_equal_release() {
        assert_eq!(
            verdict(release("v0.6.0"), release("v0.7.0")),
            Verdict::Newer
        );
        assert_eq!(
            verdict(release("v0.7.0"), release("v0.7.0")),
            Verdict::Current
        );
        assert_eq!(
            verdict(release("v0.8.0"), release("v0.7.0")),
            Verdict::Older
        );
    }

    #[test]
    fn the_latest_release_must_not_be_a_draft_or_a_pre_release() {
        let parsed = parse_latest(
            br#"{"tag_name":"v0.7.0","draft":false,"prerelease":false,"assets":[{"name":"a"}]}"#,
        )
        .unwrap();
        assert_eq!(parsed.tag, "v0.7.0");
        assert_eq!(parsed.assets, ["a"]);
        let flagged = parse_latest(br#"{"tag_name":"v0.8.0","prerelease":true}"#).unwrap_err();
        assert!(flagged.contains("pre-release"), "{flagged}");
        let draft = parse_latest(br#"{"tag_name":"v0.8.0","draft":true}"#).unwrap_err();
        assert!(draft.contains("draft"), "{draft}");
        let suffixed = parse_latest(br#"{"tag_name":"v0.8.0-beta"}"#).unwrap_err();
        assert!(suffixed.contains("not a plain"), "{suffixed}");
        assert!(parse_latest(b"<html>").is_err());
    }

    #[test]
    fn archive_names_follow_the_release_workflow() {
        assert_eq!(
            archive_name("v0.7.0", "x86_64-unknown-linux-gnu"),
            "untwist-v0.7.0-x86_64-unknown-linux-gnu.tar.gz"
        );
        assert_eq!(
            archive_name("v0.7.0", "x86_64-pc-windows-msvc"),
            "untwist-v0.7.0-x86_64-pc-windows-msvc.zip"
        );
        assert_eq!(
            binary_member("v0.7.0", "x86_64-pc-windows-msvc"),
            "untwist-v0.7.0-x86_64-pc-windows-msvc/untwist.exe"
        );
        assert_eq!(
            binary_member("v0.7.0", "aarch64-apple-darwin"),
            "untwist-v0.7.0-aarch64-apple-darwin/untwist"
        );
    }

    #[test]
    fn asset_urls_sit_under_the_tag() {
        let source = Source {
            latest: "http://127.0.0.1:1/latest".into(),
            download: "http://127.0.0.1:1/download/".into(),
            key: None,
        };
        assert!(source.is_loopback());
        assert!(!Source::github().is_loopback());
        assert_eq!(
            source.asset_url("v1.0.0", "a.tar.gz"),
            "http://127.0.0.1:1/download/v1.0.0/a.tar.gz"
        );
    }
}
