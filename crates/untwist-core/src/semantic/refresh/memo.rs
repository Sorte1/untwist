use oxc_syntax::symbol::SymbolId;

const SLOTS: usize = 4096;

#[derive(Clone, Copy)]
struct Entry {
    symbol: u32,
    home: u32,
    context: u32,
    resolves: bool,
}

const EMPTY: Entry = Entry {
    symbol: u32::MAX,
    home: u32::MAX,
    context: u32::MAX,
    resolves: false,
};

#[derive(Clone, Copy)]
pub(super) struct Key {
    symbol: u32,
    home: u32,
    context: u32,
}

impl Key {
    pub(super) fn new(symbol: SymbolId, home: usize, context: u32) -> Option<Self> {
        Some(Self {
            symbol: u32::try_from(symbol.index()).ok()?,
            home: u32::try_from(home).ok()?,
            context,
        })
    }

    fn slot(self) -> usize {
        (self.symbol ^ self.context.wrapping_mul(0x9E37_79B1)) as usize % SLOTS
    }

    fn matches(self, entry: &Entry) -> bool {
        entry.symbol == self.symbol && entry.home == self.home && entry.context == self.context
    }
}

#[derive(Default)]
pub(super) struct Memo {
    entries: Vec<Entry>,
}

impl Memo {
    pub(super) fn get(&self, key: Key) -> Option<bool> {
        let entry = self.entries.get(key.slot())?;
        key.matches(entry).then_some(entry.resolves)
    }

    pub(super) fn put(&mut self, key: Key, resolves: bool) {
        if self.entries.is_empty() {
            self.entries = vec![EMPTY; SLOTS];
        }
        if let Some(entry) = self.entries.get_mut(key.slot()) {
            *entry = Entry {
                symbol: key.symbol,
                home: key.home,
                context: key.context,
                resolves,
            };
        }
    }
}
