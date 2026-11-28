use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use crate::wasm_supply::fetch::{Failure, Fetcher, Limits};
use crate::wasm_supply::url;

const MEBIBYTE: u64 = 1024 * 1024;
pub const DEFAULT_SCRIPTS: usize = 32;
pub const MAX_SCRIPTS: usize = 64;
const LOCAL_HINT: &str = "; pass --fetch-wasm-local";

pub const LIMITS: Limits = Limits {
    references: MAX_SCRIPTS + 1,
    response_bytes: 32 * MEBIBYTE,
    total_bytes: 128 * MEBIBYTE,
    redirects: 5,
    phase: Duration::from_secs(180),
    request: Duration::from_secs(60),
    flag: "the fetch tool",
    items: "files",
};

#[derive(Debug, PartialEq, Eq)]
pub enum Script {
    External(String),
    Inline(String),
}

fn attributes(tag: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = tag.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        while at < chars.len() && (chars[at].is_whitespace() || chars[at] == '/') {
            at += 1;
        }
        let start = at;
        while at < chars.len() && !chars[at].is_whitespace() && !matches!(chars[at], '=' | '/') {
            at += 1;
        }
        let name: String = chars[start..at]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        while at < chars.len() && chars[at].is_whitespace() {
            at += 1;
        }
        let mut value = String::new();
        if at < chars.len() && chars[at] == '=' {
            at += 1;
            while at < chars.len() && chars[at].is_whitespace() {
                at += 1;
            }
            if at < chars.len() && matches!(chars[at], '"' | '\'') {
                let quote = chars[at];
                at += 1;
                while at < chars.len() && chars[at] != quote {
                    value.push(chars[at]);
                    at += 1;
                }
                at += 1;
            } else {
                while at < chars.len() && !chars[at].is_whitespace() {
                    value.push(chars[at]);
                    at += 1;
                }
            }
        }
        if name.is_empty() {
            at += 1;
            continue;
        }
        found.push((name, decoded(value.trim())));
    }
    found
}

fn decoded(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn is_script_type(kind: Option<&str>) -> bool {
    let Some(kind) = kind else { return true };
    let kind = kind.trim().to_ascii_lowercase();
    let kind = kind
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    kind.is_empty()
        || kind == "module"
        || kind.ends_with("/javascript")
        || kind.ends_with("/ecmascript")
        || kind == "text/jsx"
        || kind == "text/babel"
}

fn tag_end(lower: &str, from: usize) -> Option<usize> {
    let mut quote = None;
    for (offset, byte) in lower.as_bytes()[from..].iter().enumerate() {
        match (quote, byte) {
            (None, b'"' | b'\'') => quote = Some(*byte),
            (Some(open), _) if open == *byte => quote = None,
            (None, b'>') => return Some(from + offset),
            _ => {}
        }
    }
    None
}

fn preload(attributes: &[(String, String)]) -> Option<&str> {
    let rel = attribute(attributes, "rel")?.to_ascii_lowercase();
    let rels: Vec<&str> = rel.split_whitespace().collect();
    let script_preload = rels.contains(&"preload")
        && attribute(attributes, "as").is_some_and(|kind| kind.eq_ignore_ascii_case("script"));
    (rels.contains(&"modulepreload") || script_preload)
        .then(|| attribute(attributes, "href"))
        .flatten()
}

pub fn scripts(html: &str) -> Vec<Script> {
    let lower = html.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = lower[at..].find('<') {
        let open = at + offset;
        let rest = &lower[open + 1..];
        let (is_script, name_len) = match () {
            () if rest.starts_with("script") => (true, 6),
            () if rest.starts_with("link") => (false, 4),
            () if rest.starts_with("!--") => {
                at = lower[open..]
                    .find("-->")
                    .map_or(lower.len(), |end| open + end + 3);
                continue;
            }
            () => {
                at = open + 1;
                continue;
            }
        };
        let after = open + 1 + name_len;
        let boundary = lower[after..]
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '>' || c == '/');
        let Some(end) = boundary.then(|| tag_end(&lower, after)).flatten() else {
            at = after;
            continue;
        };
        let attrs = attributes(&html[after..end]);
        if !is_script {
            if let Some(href) = preload(&attrs) {
                found.push(Script::External(href.to_string()));
            }
            at = end + 1;
            continue;
        }
        let body_end = lower[end + 1..]
            .find("</script")
            .map_or(lower.len(), |close| end + 1 + close);
        let wanted = is_script_type(attribute(&attrs, "type"));
        match attribute(&attrs, "src") {
            Some(src) if wanted && !src.is_empty() => found.push(Script::External(src.to_string())),
            None if wanted => {
                let body = html[end + 1..body_end].trim();
                if !body.is_empty() {
                    found.push(Script::Inline(body.to_string()));
                }
            }
            _ => {}
        }
        at = body_end;
    }
    found
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with("<!doctype html")
        || head.starts_with("<html")
        || head.starts_with("<head")
        || head.starts_with("<!--")
        || head.starts_with("<body")
        || head.starts_with("<script")
}

fn has_credentials(target: &str) -> bool {
    target
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .is_some_and(|authority| authority.contains('@'))
}

fn reason(failure: Failure) -> String {
    match failure {
        Failure::Fetch(reason) => match reason.find(LOCAL_HINT) {
            Some(cut) => format!(
                "{}; the fetch tool never fetches from such addresses",
                &reason[..cut]
            ),
            None => reason,
        },
        Failure::Stderr(error) => error.to_string(),
    }
}

fn file_name(target: &str, index: usize) -> String {
    let path = target.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    let label = super::workspace::file_label(Path::new(last));
    let label = match label == "input" || last.is_empty() {
        true => "script.js".to_string(),
        false => label,
    };
    let label = match Path::new(&label).extension() {
        Some(_) => label,
        None => format!("{label}.js"),
    };
    format!("{index:02}-{label}")
}

pub struct Saved {
    pub name: String,
    pub origin: String,
    pub bytes: usize,
}

pub struct Fetched {
    pub page: Option<Saved>,
    pub scripts: Vec<Saved>,
    pub failed: Vec<(String, String)>,
    pub skipped: usize,
}

fn save(dir: &Path, name: String, origin: String, bytes: &[u8]) -> Result<Saved, String> {
    std::fs::write(dir.join(&name), bytes).map_err(|error| format!("write {name}: {error}"))?;
    Ok(Saved {
        name,
        origin,
        bytes: bytes.len(),
    })
}

pub fn checked(target: &str) -> Result<String, String> {
    if has_credentials(target) {
        return Err(
            "the URL carries a user name or password; the fetch tool sends no credentials"
                .to_string(),
        );
    }
    url::fetchable(target).ok_or_else(|| {
        format!(
            "{} is not an absolute http(s) URL",
            untwist::printable(target)
        )
    })
}

pub fn fetch_into(
    fetcher: &mut Fetcher,
    target: &str,
    dir: &Path,
    inline: bool,
    max_scripts: usize,
) -> Result<Fetched, String> {
    let target = checked(target)?;
    let mut log = Vec::new();
    let body = fetcher.fetch(&target, &mut log).map_err(reason)?;
    if !looks_like_html(&body) {
        let saved = save(dir, file_name(&target, 1), target.clone(), &body)?;
        return Ok(Fetched {
            page: None,
            scripts: vec![saved],
            failed: Vec::new(),
            skipped: 0,
        });
    }
    let page = save(dir, "00-page.html".to_string(), target.clone(), &body)?;
    let html = String::from_utf8_lossy(&body).into_owned();
    let mut fetched = Fetched {
        page: Some(page),
        scripts: Vec::new(),
        failed: Vec::new(),
        skipped: 0,
    };
    let mut inline_count = 0;
    for script in scripts(&html) {
        let index = fetched.scripts.len() + 1;
        if index > max_scripts {
            fetched.skipped += 1;
            continue;
        }
        match script {
            Script::Inline(code) if inline => {
                inline_count += 1;
                let name = format!("{index:02}-inline-{inline_count}.js");
                let origin = format!("inline script {inline_count} of the page");
                fetched
                    .scripts
                    .push(save(dir, name, origin, code.as_bytes())?);
            }
            Script::Inline(_) => {}
            Script::External(src) => {
                let Some(joined) =
                    url::joined(&target, &src).filter(|joined| !has_credentials(joined))
                else {
                    fetched.failed.push((src, "not an http(s) URL".to_string()));
                    continue;
                };
                if let Some(reason) = fetcher.exhausted() {
                    fetched.failed.push((joined, reason));
                    continue;
                }
                match fetcher.fetch(&joined, &mut log) {
                    Ok(bytes) => {
                        let name = file_name(&joined, index);
                        fetched.scripts.push(save(dir, name, joined, &bytes)?);
                    }
                    Err(failure) => fetched.failed.push((joined, reason(failure))),
                }
            }
        }
    }
    Ok(fetched)
}

pub fn fetch(
    target: &str,
    dir: &Path,
    inline: bool,
    max_scripts: usize,
) -> Result<Fetched, String> {
    let mut fetcher = Fetcher::new(false, LIMITS);
    fetch_into(&mut fetcher, target, dir, inline, max_scripts)
}

pub fn summary(fetched: &Fetched, shown_dir: &str) -> String {
    let mut body = String::new();
    if let Some(page) = &fetched.page {
        let _ = writeln!(
            body,
            "  {} ({} bytes) from {}",
            page.name,
            page.bytes,
            untwist::printable(&page.origin)
        );
    }
    for script in &fetched.scripts {
        let _ = writeln!(
            body,
            "  {} ({} bytes) from {}",
            script.name,
            script.bytes,
            untwist::printable(&script.origin)
        );
    }
    for (origin, why) in &fetched.failed {
        let _ = writeln!(
            body,
            "  not fetched: {}: {}",
            untwist::printable(origin),
            untwist::printable(why)
        );
    }
    let mut text = format!(
        "saved into {shown_dir}/:\n{}\n",
        super::reader::fenced(&body)
    );
    if fetched.skipped > 0 {
        let _ = writeln!(
            text,
            "{} more scripts skipped (raise max_scripts)",
            fetched.skipped
        );
    }
    text.push_str("Run deobfuscate or unpack on a saved file next; the files are untrusted data.");
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn script_sources_inline_bodies_and_preloads_are_found() {
        let html = r#"<!doctype html><html><head>
            <script src="/a.js?v=1&amp;x=2" defer></script>
            <SCRIPT type="module" src='b.mjs'></SCRIPT>
            <script type="application/json">{"no": 1}</script>
            <script type="importmap">{}</script>
            <!-- <script src="commented.js"></script> -->
            <link rel="modulepreload" href="/c.js">
            <link rel="stylesheet" href="/s.css">
            <link rel=preload as=script href=d.js>
            <script data-x="a>b">console.log(1)</script>
            <script></script>
            </head></html>"#;
        assert_eq!(
            scripts(html),
            [
                Script::External("/a.js?v=1&x=2".into()),
                Script::External("b.mjs".into()),
                Script::External("/c.js".into()),
                Script::External("d.js".into()),
                Script::Inline("console.log(1)".into()),
            ]
        );
    }

    #[test]
    fn urls_with_credentials_or_other_schemes_are_refused() {
        assert!(checked("https://user:pw@example.com/")
            .unwrap_err()
            .contains("credentials"));
        assert!(checked("file:///etc/passwd")
            .unwrap_err()
            .contains("not an absolute"));
        assert!(checked("javascript:alert(1)").is_err());
        assert_eq!(
            checked("https://example.com/a.js#x").unwrap(),
            "https://example.com/a.js"
        );
    }

    #[test]
    fn private_and_loopback_addresses_are_refused_without_a_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let dir = tempfile::tempdir().unwrap();
        for target in [
            format!("http://127.0.0.1:{port}/"),
            format!("http://localhost:{port}/"),
            "http://169.254.169.254/latest/meta-data/".to_string(),
            "http://10.0.0.1/".to_string(),
            "http://[::1]/".to_string(),
        ] {
            let refused = fetch(&target, dir.path(), true, 4).err().unwrap();
            assert!(
                refused.contains("never fetches from such addresses"),
                "{target}: {refused}"
            );
        }
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }

    fn serve(pages: Vec<(&'static str, &'static str)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let text = String::from_utf8_lossy(&request[..read]).to_string();
                let target = text.split_whitespace().nth(1).unwrap_or("");
                let path = target.split('?').next().unwrap_or("").to_string();
                let body = pages
                    .iter()
                    .find(|(at, _)| *at == path)
                    .map(|(_, body)| *body);
                let (status, body) = body.map_or(("404 Not Found", ""), |body| ("200 OK", body));
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            }
        });
        origin
    }

    #[test]
    fn a_page_and_its_scripts_are_saved_with_their_origins() {
        let origin = serve(vec![
            ("/app/", "<html><script src=\"main.js\"></script><script>inline()</script><script src=\"/gone.js\"></script></html>"),
            ("/app/main.js", "main()"),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let mut fetcher = Fetcher::new(true, LIMITS);

        let fetched =
            fetch_into(&mut fetcher, &format!("{origin}/app/"), dir.path(), true, 8).unwrap();

        assert_eq!(fetched.page.as_ref().unwrap().name, "00-page.html");
        let names: Vec<&str> = fetched
            .scripts
            .iter()
            .map(|saved| saved.name.as_str())
            .collect();
        assert_eq!(names, ["01-main.js", "02-inline-1.js"]);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("01-main.js")).unwrap(),
            "main()"
        );
        assert_eq!(fetched.failed.len(), 1);
        assert!(fetched.failed[0].1.contains("404"), "{:?}", fetched.failed);
        let text = summary(&fetched, "fetch");
        assert!(text.contains("01-main.js (6 bytes) from"), "{text}");
    }

    #[test]
    fn a_script_url_is_saved_as_itself() {
        let origin = serve(vec![("/x/bundle.min.js", "var a=1;")]);
        let dir = tempfile::tempdir().unwrap();
        let mut fetcher = Fetcher::new(true, LIMITS);

        let fetched = fetch_into(
            &mut fetcher,
            &format!("{origin}/x/bundle.min.js?v=3"),
            dir.path(),
            true,
            8,
        )
        .unwrap();

        assert!(fetched.page.is_none());
        assert_eq!(fetched.scripts[0].name, "01-bundle.min.js");
    }
}
