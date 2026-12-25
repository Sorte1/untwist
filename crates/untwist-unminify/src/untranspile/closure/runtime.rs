use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Global,
    Polyfill,
    MakeIterator,
    ArrayFromIterable,
    IteratorClose,
    Inherits,
    Construct,
    ArrayFromIterator,
    RestArguments,
    TemplateFirst,
    TemplateRaw,
    Assign,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Path(String),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Unknown,
    Pending,
    Ready(usize),
    Refused,
}

#[derive(Debug)]
pub struct Definition {
    pub key: Key,
    pub at: usize,
    pub span: Span,
    pub eager: bool,
    pub hoisted: bool,
    pub known: bool,
    pub recognised: bool,
    pub deps: Vec<Key>,
    pub role: Option<Role>,
    pub trust: Trust,
    pub hash: u128,
}

impl Definition {
    pub fn position(&self) -> usize {
        if self.hoisted {
            0
        } else {
            self.at + 1
        }
    }
}

#[derive(Debug, Default)]
pub struct Runtime {
    pub namespace: Option<SymbolId>,
    pub definitions: Vec<Definition>,
    pub opaque_at: usize,
    pub known_end: usize,
    pub partly_known: rustc_hash::FxHashSet<usize>,
    pub user: rustc_hash::FxHashSet<Span>,
}

const TRUST_DEPTH: u32 = 32;

pub fn extends(longer: &str, prefix: &str) -> bool {
    longer.len() > prefix.len()
        && longer.starts_with(prefix)
        && longer.as_bytes().get(prefix.len()) == Some(&b'.')
}

impl Runtime {
    pub fn find(&self, key: &Key) -> Option<usize> {
        self.definitions
            .iter()
            .position(|definition| definition.key == *key)
    }

    pub fn resolve_path(&self, read: &str) -> Key {
        self.definitions
            .iter()
            .filter_map(|definition| match &definition.key {
                Key::Path(path) if path == read || extends(read, path) => Some(path),
                _ => None,
            })
            .max_by_key(|path| path.len())
            .map_or_else(
                || Key::Path(read.to_string()),
                |path| Key::Path(path.clone()),
            )
    }

    pub fn hashes_match(&self, deps: &[Key], expected: &[u128]) -> bool {
        deps.len() == expected.len()
            && deps.iter().zip(expected).all(|(dep, hash)| {
                self.find(dep)
                    .is_some_and(|at| self.definitions[at].hash == *hash)
            })
    }

    pub fn settle(&mut self) {
        for index in 0..self.definitions.len() {
            self.ready_of(index, TRUST_DEPTH);
        }
        for definition in &mut self.definitions {
            if definition.trust == Trust::Pending {
                definition.trust = Trust::Refused;
            }
        }
    }

    fn ready_of(&mut self, index: usize, depth: u32) -> Option<usize> {
        let definition = self.definitions.get(index)?;
        match definition.trust {
            Trust::Ready(ready) => return Some(ready),
            Trust::Pending | Trust::Refused => return None,
            Trust::Unknown => {}
        }
        if !definition.known || depth == 0 {
            self.definitions[index].trust = Trust::Refused;
            return None;
        }
        self.definitions[index].trust = Trust::Pending;
        let own_key = self.definitions[index].key.clone();
        let deps: Vec<Key> = self.definitions[index]
            .deps
            .iter()
            .filter(|dep| **dep != own_key)
            .cloned()
            .collect();
        let own = self.definitions[index].position();
        let eager = self.definitions[index].eager;
        let mut ready = own;
        for dep in &deps {
            let Some(at) = self.find(dep) else {
                self.definitions[index].trust = Trust::Refused;
                return None;
            };
            let Some(dep_ready) = self.ready_of(at, depth - 1) else {
                self.definitions[index].trust = Trust::Refused;
                return None;
            };
            if eager && dep_ready >= own {
                self.definitions[index].trust = Trust::Refused;
                return None;
            }
            ready = ready.max(dep_ready);
        }
        self.definitions[index].trust = Trust::Ready(ready);
        Some(ready)
    }

    pub fn ready(&self, key: &Key) -> Option<usize> {
        let definition = self.definitions.get(self.find(key)?)?;
        match definition.trust {
            Trust::Ready(ready) => Some(ready),
            _ => None,
        }
    }

    pub fn deps_ready(&self, deps: &[Key]) -> Option<usize> {
        deps.iter()
            .try_fold(0, |most, dep| Some(most.max(self.ready(dep)?)))
    }

    pub fn role(&self, role: Role) -> Option<(&Key, usize)> {
        self.definitions
            .iter()
            .filter(|definition| definition.role == Some(role))
            .find_map(|definition| match definition.trust {
                Trust::Ready(ready) => Some((&definition.key, ready)),
                _ => None,
            })
    }

    pub fn usable(&self, role: Role) -> Option<&Key> {
        let (key, ready) = self.role(role)?;
        (ready <= self.opaque_at).then_some(key)
    }

    pub fn is_definition_at(&self, at: usize) -> bool {
        self.definitions
            .iter()
            .any(|definition| definition.at == at)
    }

    pub fn is_runtime_at(&self, at: usize) -> bool {
        self.definitions
            .iter()
            .any(|definition| definition.at == at && definition.recognised)
    }

    pub fn trusted(&self, definition: &Definition) -> bool {
        matches!(definition.trust, Trust::Ready(_))
    }

    pub fn trusted_spans(&self) -> Vec<Span> {
        self.definitions
            .iter()
            .filter(|definition| !self.partly_known.contains(&definition.at))
            .filter(|definition| {
                self.definitions
                    .iter()
                    .filter(|other| other.at == definition.at)
                    .all(|other| self.trusted(other))
            })
            .map(|definition| definition.span)
            .collect()
    }
}
