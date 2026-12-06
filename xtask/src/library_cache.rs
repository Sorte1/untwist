use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use untwist_rename::library::collection::sha256_hex;
use untwist_rename::library::table::{Role, RowData as Row};
use untwist_rename::library::SHAPE_EPOCH;

use crate::library_table::Observed;

pub(crate) const SCHEMA: &str = "untwist.library-cache/1";
const ENTRIES: &str = "entries";
const ENTRY_EXTENSION: &str = "gz";
const NODE_SOURCES: [&str; 5] = [
    "install.mjs",
    "build.mjs",
    "common.mjs",
    "browser.mjs",
    "sources.mjs",
];
const RUST_SOURCES: [&str; 4] = [
    include_str!("library_build.rs"),
    include_str!("library_table.rs"),
    include_str!("library_whole.rs"),
    include_str!("library_order.rs"),
];
const MATRIX: &str = "matrix.json";
const LOCK: &str = "package-lock.json";
const ROLES: [Role; 6] = [
    Role::Module,
    Role::Wrapper,
    Role::Export,
    Role::Function,
    Role::Order,
    Role::Complete,
];

pub(crate) struct Settings {
    generator: String,
    lock: String,
    matrix: String,
}

fn read_tool(tools: &Path, file: &str) -> Result<Vec<u8>> {
    let path = tools.join(file);
    std::fs::read(&path).with_context(|| format!("read {}", path.display()))
}

impl Settings {
    pub(crate) fn read(tools: &Path) -> Result<Self> {
        let mut generator = Vec::new();
        for file in NODE_SOURCES {
            generator.extend(sha256_hex(&read_tool(tools, file)?).into_bytes());
        }
        for source in RUST_SOURCES {
            generator.extend(sha256_hex(source.as_bytes()).into_bytes());
        }
        generator.extend(
            crate::library_collection::PINNED_LIBRARIES
                .join(" ")
                .into_bytes(),
        );
        Ok(Self {
            generator: sha256_hex(&generator),
            lock: sha256_hex(&read_tool(tools, LOCK)?),
            matrix: sha256_hex(&read_tool(tools, MATRIX)?),
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Pin<'a> {
    pub(crate) name: &'a str,
    pub(crate) version: &'a str,
    pub(crate) integrity: &'a str,
    pub(crate) cutoff: Option<&'a str>,
}

pub(crate) fn inputs(pin: &Pin<'_>, settings: &Settings) -> Value {
    json!({
        "schema": SCHEMA,
        "package": pin.name,
        "version": pin.version,
        "integrity": pin.integrity,
        "cutoff": pin.cutoff,
        "shape_epoch": SHAPE_EPOCH,
        "bundler_lock": settings.lock,
        "generator": settings.generator,
        "matrix": settings.matrix,
    })
}

pub(crate) fn key(inputs: &Value) -> String {
    sha256_hex(inputs.to_string().as_bytes())
}

#[derive(Default)]
pub(crate) struct Entry {
    pub(crate) rows: Vec<Observed>,
    pub(crate) keys: Vec<(String, String)>,
}

fn names(list: &[Option<String>]) -> Value {
    Value::Array(list.iter().map(|name| json!(name)).collect())
}

fn row_value(item: &Observed) -> Value {
    let row = &item.row;
    json!([
        row.loose,
        row.exact,
        row.label,
        row.versions,
        row.module,
        row.role.as_str(),
        row.own,
        names(&row.inner),
        names(&row.outer),
        row.specific,
        item.known,
    ])
}

fn text(value: &Value) -> Result<String> {
    value.as_str().map(str::to_string).context("a string")
}

fn name_list(value: &Value) -> Result<Vec<Option<String>>> {
    value
        .as_array()
        .context("a name list")?
        .iter()
        .map(|name| match name {
            Value::Null => Ok(None),
            other => text(other).map(Some),
        })
        .collect()
}

fn number(value: &Value) -> Result<u64> {
    value.as_u64().context("a number")
}

fn role(value: &Value) -> Result<Role> {
    let name = text(value)?;
    ROLES
        .into_iter()
        .find(|role| role.as_str() == name)
        .with_context(|| format!("unknown role {name}"))
}

fn row_from(value: &Value) -> Result<Observed> {
    let fields = value.as_array().context("a row")?;
    let [loose, exact, label, versions, module, role_name, own, inner, outer, specific, known] =
        fields.as_slice()
    else {
        bail!("a row has {} fields", fields.len());
    };
    Ok(Observed {
        row: Row {
            loose: u32::try_from(number(loose)?)?,
            exact: number(exact)?,
            label: text(label)?,
            versions: text(versions)?,
            module: text(module)?,
            role: role(role_name)?,
            own: match own {
                Value::Null => None,
                other => Some(text(other)?),
            },
            inner: name_list(inner)?,
            outer: name_list(outer)?,
            specific: u32::try_from(number(specific)?)?,
        },
        known: known.as_bool().context("a known flag")?,
    })
}

pub(crate) fn encode(inputs: &Value, entry: &Entry) -> String {
    let rows: BTreeSet<String> = entry
        .rows
        .iter()
        .map(|item| row_value(item).to_string())
        .collect();
    let keys: BTreeSet<&(String, String)> = entry.keys.iter().collect();
    let mut text = format!("{inputs}\n");
    for row in rows {
        text.push_str("r\t");
        text.push_str(&row);
        text.push('\n');
    }
    for (key, module) in keys {
        text.push_str(&format!("k\t{}\n", json!([key, module])));
    }
    text
}

pub(crate) fn decode(expected: &str, body: &str) -> Result<Entry> {
    let mut lines = body.lines();
    let inputs: Value = serde_json::from_str(lines.next().context("an empty cache entry")?)?;
    if inputs["schema"].as_str() != Some(SCHEMA) {
        bail!("a cache entry with another schema");
    }
    if key(&inputs) != expected {
        bail!("a cache entry whose inputs do not hash to its key");
    }
    let mut entry = Entry::default();
    for line in lines {
        match line.split_once('\t') {
            Some(("r", row)) => entry.rows.push(row_from(&serde_json::from_str(row)?)?),
            Some(("k", pair)) => {
                let pair: Value = serde_json::from_str(pair)?;
                entry.keys.push((text(&pair[0])?, text(&pair[1])?));
            }
            _ => bail!("a cache entry line that is neither a row nor a key"),
        }
    }
    Ok(entry)
}

pub(crate) struct Store {
    dir: PathBuf,
}

impl Store {
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            dir: dir.join(ENTRIES),
        }
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.{ENTRY_EXTENSION}"))
    }

    pub(crate) fn has(&self, key: &str) -> bool {
        self.path(key).is_file()
    }

    pub(crate) fn read(&self, key: &str) -> Result<Entry> {
        let path = self.path(key);
        decode(key, &crate::library_gz::read(&path)?)
            .with_context(|| format!("cache entry {}", path.display()))
    }

    pub(crate) fn write(&self, inputs: &Value, entry: &Entry) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path(&key(inputs));
        let partial = path.with_extension("partial");
        crate::library_gz::write(&partial, &encode(inputs, entry))?;
        std::fs::rename(&partial, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(exact: u64, own: Option<&str>, known: bool) -> Observed {
        Observed {
            row: Row {
                loose: 70,
                exact,
                label: "pkg".to_string(),
                versions: "1.0.0".to_string(),
                module: "index".to_string(),
                role: Role::Function,
                own: own.map(str::to_string),
                inner: vec![Some("a\tb".to_string()), None],
                outer: vec![None],
                specific: 4,
            },
            known,
        }
    }

    fn sample_inputs() -> Value {
        json!({ "schema": SCHEMA, "package": "pkg", "version": "1.0.0" })
    }

    #[test]
    fn an_entry_reads_back_what_was_written() {
        let entry = Entry {
            rows: vec![
                observed(u64::MAX, Some("name"), true),
                observed(7, None, false),
            ],
            keys: vec![("key".to_string(), "npm:pkg@1.0.0:index.js".to_string())],
        };
        let inputs = sample_inputs();
        let back = decode(&key(&inputs), &encode(&inputs, &entry)).expect("decodes");
        let again = encode(&inputs, &back);
        assert_eq!(again, encode(&inputs, &entry));
        assert_eq!(back.rows.len(), 2);
        assert_eq!(back.keys, entry.keys);
    }

    #[test]
    fn duplicate_rows_are_stored_once() {
        let entry = Entry {
            rows: vec![observed(1, None, true), observed(1, None, true)],
            keys: Vec::new(),
        };
        let inputs = sample_inputs();
        let back = decode(&key(&inputs), &encode(&inputs, &entry)).expect("decodes");
        assert_eq!(back.rows.len(), 1);
    }

    #[test]
    fn an_entry_under_another_key_is_refused() {
        let inputs = sample_inputs();
        let text = encode(&inputs, &Entry::default());
        assert!(decode(&"0".repeat(64), &text).is_err());
    }

    #[test]
    fn every_key_input_changes_the_key() {
        let settings = Settings {
            generator: "g".to_string(),
            lock: "l".to_string(),
            matrix: "m".to_string(),
        };
        let pin = Pin {
            name: "pkg",
            version: "1.0.0",
            integrity: "sha512-a",
            cutoff: Some("2026-11-26"),
        };
        let base = key(&inputs(&pin, &settings));
        let variants = [
            Pin {
                name: "other",
                ..pin
            },
            Pin {
                version: "1.0.1",
                ..pin
            },
            Pin {
                integrity: "sha512-b",
                ..pin
            },
            Pin {
                cutoff: None,
                ..pin
            },
        ];
        for variant in &variants {
            assert_ne!(key(&inputs(variant, &settings)), base);
        }
        for changed in [
            Settings {
                generator: "h".to_string(),
                lock: "l".to_string(),
                matrix: "m".to_string(),
            },
            Settings {
                generator: "g".to_string(),
                lock: "k".to_string(),
                matrix: "m".to_string(),
            },
            Settings {
                generator: "g".to_string(),
                lock: "l".to_string(),
                matrix: "n".to_string(),
            },
        ] {
            assert_ne!(key(&inputs(&pin, &changed)), base);
        }
    }
}
