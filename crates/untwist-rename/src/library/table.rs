use rustc_hash::FxHashMap;

use super::hash::mix;
use super::lists::{number, Lists};

pub const HEADER: &str = "#untwist-library-table";
pub const FORMAT: &str = "v2";
pub const COMPLETE_CHECKED: &str = "complete-checked";
const UNKNOWN: &str = "-";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Module,
    Complete,
    Wrapper,
    Export,
    Function,
    Order,
}

impl Role {
    pub fn is_module(self) -> bool {
        matches!(self, Role::Module | Role::Complete)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Module => "module",
            Role::Wrapper => "wrapper",
            Role::Export => "export",
            Role::Function => "function",
            Role::Order => "order",
            Role::Complete => "complete",
        }
    }

    fn code(self) -> char {
        match self {
            Role::Module => 'm',
            Role::Wrapper => 'w',
            Role::Export => 'e',
            Role::Function => 'f',
            Role::Order => 'o',
            Role::Complete => 'c',
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        match code {
            "m" => Some(Role::Module),
            "w" => Some(Role::Wrapper),
            "e" => Some(Role::Export),
            "f" => Some(Role::Function),
            "o" => Some(Role::Order),
            "c" => Some(Role::Complete),
            _ => None,
        }
    }
}

pub fn loose_key(loose: (u32, u64)) -> u32 {
    (mix(loose.1 ^ u64::from(loose.0).rotate_left(40)) >> 32) as u32
}

pub fn exact_key(exact: u128) -> u64 {
    (exact >> 64) as u64 ^ exact as u64
}

pub fn order_key(loose: (u32, u64)) -> u64 {
    mix(loose.1.rotate_left(17) ^ u64::from(loose.0))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowData {
    pub loose: u32,
    pub exact: u64,
    pub label: String,
    pub versions: String,
    pub module: String,
    pub role: Role,
    pub own: Option<String>,
    pub inner: Vec<Option<String>>,
    pub outer: Vec<Option<String>>,
    pub specific: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub loose: u32,
    pub exact: u64,
    label: u32,
    versions: u32,
    module: u32,
    pub role: Role,
    own: u32,
    inner: u32,
    outer: u32,
    pub specific: u32,
    pub collection: bool,
}

#[derive(Default)]
struct Interner {
    strings: Vec<String>,
    index: FxHashMap<String, u32>,
    lists: Vec<Vec<u32>>,
    list_index: FxHashMap<Vec<u32>, u32>,
}

impl Interner {
    fn string(&mut self, text: &str) -> u32 {
        if let Some(&known) = self.index.get(text) {
            return known;
        }
        let id = u32::try_from(self.strings.len()).unwrap_or(u32::MAX);
        self.strings.push(text.to_string());
        self.index.insert(text.to_string(), id);
        id
    }

    fn name(&mut self, name: Option<&String>) -> u32 {
        self.string(name.map_or(UNKNOWN, String::as_str))
    }

    fn list(&mut self, names: &[Option<String>]) -> u32 {
        let ids: Vec<u32> = names.iter().map(|name| self.name(name.as_ref())).collect();
        if let Some(&known) = self.list_index.get(&ids) {
            return known;
        }
        let id = u32::try_from(self.lists.len()).unwrap_or(u32::MAX);
        self.lists.push(ids.clone());
        self.list_index.insert(ids, id);
        id
    }
}

#[derive(Clone, Default)]
pub struct Table {
    strings: Vec<String>,
    lists: Lists,
    pub rows: Vec<Row>,
    pub order: Vec<Row>,
    loose: rustc_hash::FxHashSet<u32>,
    exact: FxHashMap<u64, (u32, u32)>,
    collection: bool,
}

impl Table {
    pub fn from_rows(rows: &[RowData]) -> Self {
        let mut interner = Interner::default();
        interner.string(UNKNOWN);
        let compact = rows
            .iter()
            .map(|row| Row {
                loose: row.loose,
                exact: row.exact,
                label: interner.string(&row.label),
                versions: interner.string(&row.versions),
                module: interner.string(&row.module),
                role: row.role,
                own: interner.name(row.own.as_ref()),
                inner: interner.list(&row.inner),
                outer: interner.list(&row.outer),
                specific: row.specific,
                collection: false,
            })
            .collect();
        Self::assemble(interner.strings, Lists::owned(&interner.lists), compact)
    }

    fn assemble(strings: Vec<String>, lists: Lists, rows: Vec<Row>) -> Self {
        let (mut order, mut rows): (Vec<Row>, Vec<Row>) =
            rows.into_iter().partition(|row| row.role == Role::Order);
        rows.sort_by_key(|row| row.exact);
        let mut table = Table {
            strings,
            lists,
            rows,
            ..Table::default()
        };
        order.sort_by(|a, b| {
            (
                table.label(a),
                table.module(a),
                a.specific,
                table.versions(a),
            )
                .cmp(&(
                    table.label(b),
                    table.module(b),
                    b.specific,
                    table.versions(b),
                ))
        });
        table.order = order;
        table.loose.reserve(table.rows.len());
        table.exact.reserve(table.rows.len());
        table.collection = table.rows.iter().any(|row| row.collection);
        for (index, row) in table.rows.iter().enumerate() {
            table.loose.insert(row.loose);
            let index = u32::try_from(index).unwrap_or(u32::MAX);
            table
                .exact
                .entry(row.exact)
                .and_modify(|(_, count)| *count += 1)
                .or_insert((index, 1));
        }
        table
    }

    pub fn merge(tables: Vec<Table>) -> Self {
        let mut strings: Vec<String> = Vec::new();
        let mut lists = Lists::default();
        let mut rows: Vec<Row> = Vec::new();
        for table in tables {
            let string_base = u32::try_from(strings.len()).unwrap_or(u32::MAX);
            let list_base = u32::try_from(lists.len()).unwrap_or(u32::MAX);
            strings.extend(table.strings);
            lists.append(table.lists, string_base);
            rows.extend(table.rows.into_iter().chain(table.order).map(|row| Row {
                label: row.label + string_base,
                versions: row.versions + string_base,
                module: row.module + string_base,
                own: row.own + string_base,
                inner: row.inner + list_base,
                outer: row.outer + list_base,
                ..row
            }));
        }
        Self::assemble(strings, lists, rows)
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn has_collection_rows(&self) -> bool {
        self.collection
    }

    pub fn has_exact(&self, exact: u64) -> bool {
        self.exact.contains_key(&exact)
    }

    pub fn into_collection(self, known: &Table) -> Self {
        let rows = self
            .rows
            .into_iter()
            .filter(|row| !known.has_exact(row.exact))
            .chain(self.order)
            .map(|row| Row {
                collection: true,
                ..row
            })
            .collect();
        Self::assemble(self.strings, self.lists, rows)
    }

    pub fn has_loose(&self, key: u32) -> bool {
        self.loose.contains(&key)
    }

    pub fn rows_for(&self, exact: u64) -> impl Iterator<Item = &Row> {
        let (start, count) = self.exact.get(&exact).copied().unwrap_or((0, 0));
        let start = start as usize;
        self.rows
            .get(start..start + count as usize)
            .unwrap_or_default()
            .iter()
    }

    pub fn text(&self, id: u32) -> &str {
        self.strings
            .get(id as usize)
            .map_or(UNKNOWN, String::as_str)
    }

    fn name(&self, id: u32) -> Option<&str> {
        let text = self.text(id);
        (text != UNKNOWN).then_some(text)
    }

    pub fn label(&self, row: &Row) -> &str {
        self.text(row.label)
    }

    pub fn versions(&self, row: &Row) -> &str {
        self.text(row.versions)
    }

    pub fn module(&self, row: &Row) -> &str {
        self.text(row.module)
    }

    pub fn own(&self, row: &Row) -> Option<&str> {
        self.name(row.own)
    }

    fn names(&self, list: u32) -> Vec<Option<&str>> {
        self.lists
            .get(list)
            .map(|ids| ids.into_iter().map(|id| self.name(id)).collect())
            .unwrap_or_default()
    }

    pub fn inner(&self, row: &Row) -> Vec<Option<&str>> {
        self.names(row.inner)
    }

    pub fn outer(&self, row: &Row) -> Vec<Option<&str>> {
        self.names(row.outer)
    }

    pub fn data(&self, row: &Row) -> RowData {
        let owned = |names: Vec<Option<&str>>| {
            names
                .into_iter()
                .map(|name| name.map(str::to_string))
                .collect()
        };
        RowData {
            loose: row.loose,
            exact: row.exact,
            label: self.label(row).to_string(),
            versions: self.versions(row).to_string(),
            module: self.module(row).to_string(),
            role: row.role,
            own: self.own(row).map(str::to_string),
            inner: owned(self.inner(row)),
            outer: owned(self.outer(row)),
            specific: row.specific,
        }
    }

    pub fn write(&self, id: &str) -> String {
        let lists: Vec<u32> = (0..self.lists.len() as u32).collect();
        self.write_ordered(id, self.rows.iter().chain(&self.order).copied(), &lists)
    }

    pub fn write_grouped(&self, id: &str) -> String {
        let rows = self.grouped_rows();
        let lists = list_order(rows.iter().chain(&self.order), self.lists.len());
        let mut renumbered = vec![0u32; lists.len()];
        for (new, &old) in lists.iter().enumerate() {
            renumbered[old as usize] = new as u32;
        }
        let renumber = |row: &Row| Row {
            inner: renumbered
                .get(row.inner as usize)
                .copied()
                .unwrap_or(row.inner),
            outer: renumbered
                .get(row.outer as usize)
                .copied()
                .unwrap_or(row.outer),
            ..*row
        };
        let ordered = rows.iter().chain(&self.order).map(renumber);
        self.write_ordered(id, ordered, &lists)
    }

    fn grouped_rows(&self) -> Vec<Row> {
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        order.sort_by(|&a, &b| {
            let key = |row: &Row| {
                (
                    self.module(row),
                    self.text(row.own),
                    row.role,
                    self.versions(row),
                )
            };
            key(&self.rows[a]).cmp(&key(&self.rows[b]))
        });
        let mut taken: FxHashMap<u64, u32> = FxHashMap::default();
        order
            .into_iter()
            .map(|index| {
                let exact = self.rows[index].exact;
                let first = self
                    .exact
                    .get(&exact)
                    .map_or(index as u32, |(first, _)| *first);
                let next = taken.entry(exact).or_default();
                let row = self.rows[(first + *next) as usize];
                *next += 1;
                row
            })
            .collect()
    }

    fn write_ordered(&self, id: &str, rows: impl Iterator<Item = Row>, lists: &[u32]) -> String {
        let checked = match self.rows.iter().any(|row| row.role == Role::Complete) {
            true => format!("\t{COMPLETE_CHECKED}"),
            false => String::new(),
        };
        let mut text = format!(
            "{HEADER}\t{FORMAT}\t{id}{checked}\n#strings\t{}\n",
            self.strings.len()
        );
        for string in &self.strings {
            text.push_str(string);
            text.push('\n');
        }
        text.push_str(&format!("#lists\t{}\n", lists.len()));
        for list in lists.iter().filter_map(|&list| self.lists.get(list)) {
            let ids: Vec<String> = list.iter().map(u32::to_string).collect();
            text.push_str(&ids.join(" "));
            text.push('\n');
        }
        text.push_str(&format!("#rows\t{}\n", self.rows.len() + self.order.len()));
        for row in rows {
            text.push_str(&format!(
                "{:08x}\t{:016x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                row.loose,
                row.exact,
                row.label,
                row.versions,
                row.module,
                row.role.code(),
                row.own,
                row.inner,
                row.outer,
                row.specific
            ));
        }
        text
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_in_chunks(text, ROW_CHUNK)
    }

    fn parse_in_chunks(text: &str, chunk: usize) -> Option<Self> {
        let mut lines = TextLines { rest: text };
        let mut header = lines.next()?.split('\t');
        if header.next() != Some(HEADER) || header.next() != Some(FORMAT) {
            return None;
        }
        let checked = header.nth(1) == Some(COMPLETE_CHECKED);
        let count = |line: Option<&str>, tag: &str| -> Option<usize> {
            let (found, count) = line?.split_once('\t')?;
            (found == tag).then(|| count.parse().ok()).flatten()
        };
        let strings_count = count(lines.next(), "#strings")?;
        let strings: Vec<String> = lines
            .by_ref()
            .take(strings_count)
            .map(str::to_string)
            .collect();
        let lists_count = count(lines.next(), "#lists")?;
        let list_lines: Vec<&str> = lines.by_ref().take(lists_count).collect();
        let lists = Lists::from_lines(&list_lines);
        let rows_count = count(lines.next(), "#rows")?;
        let rows = Vec::with_capacity(rows_count.min(text.len() / MIN_ROW_BYTES));
        let rows = parse_rows(lines.take(rows_count), rows, (checked, chunk))?;
        Some(Self::assemble(strings, lists, rows))
    }
}

fn parse_rows<'t>(
    mut lines: impl Iterator<Item = &'t str>,
    mut rows: Vec<Row>,
    (checked, chunk): (bool, usize),
) -> Option<Vec<Row>> {
    while parse_row_chunk(&mut lines, &mut rows, checked, chunk.max(1))? {}
    Some(rows)
}

#[inline(never)]
fn parse_row_chunk<'t>(
    lines: &mut impl Iterator<Item = &'t str>,
    rows: &mut Vec<Row>,
    checked: bool,
    chunk: usize,
) -> Option<bool> {
    for _ in 0..chunk {
        let Some(line) = lines.next() else {
            return Some(false);
        };
        let row = parse_row(line)?;
        rows.push(match (row.role, checked) {
            (Role::Complete, false) => Row {
                role: Role::Module,
                ..row
            },
            _ => row,
        });
    }
    Some(true)
}

fn list_order<'r>(rows: impl Iterator<Item = &'r Row>, count: usize) -> Vec<u32> {
    let mut seen = vec![false; count];
    let mut order = Vec::with_capacity(count);
    for list in rows.flat_map(|row| [row.inner, row.outer]) {
        if let Some(slot) = seen.get_mut(list as usize).filter(|slot| !**slot) {
            *slot = true;
            order.push(list);
        }
    }
    order.extend((0..count as u32).filter(|&list| !seen[list as usize]));
    order
}

struct TextLines<'t> {
    rest: &'t str,
}

impl<'t> Iterator for TextLines<'t> {
    type Item = &'t str;

    fn next(&mut self) -> Option<&'t str> {
        if self.rest.is_empty() {
            return None;
        }
        let Some(at) = memchr::memchr(b'\n', self.rest.as_bytes()) else {
            return Some(std::mem::take(&mut self.rest));
        };
        let line = &self.rest[..at];
        self.rest = &self.rest[at + 1..];
        Some(line.strip_suffix('\r').unwrap_or(line))
    }
}

const ROW_FIELDS: usize = 10;

fn row_fields(line: &str) -> Option<[&str; ROW_FIELDS]> {
    let mut fields = [""; ROW_FIELDS];
    let (mut index, mut start) = (0, 0);
    for (at, byte) in line.bytes().enumerate() {
        if byte == b'\t' {
            *fields.get_mut(index)? = line.get(start..at)?;
            index += 1;
            start = at + 1;
        }
    }
    *fields.get_mut(index)? = line.get(start..)?;
    (index + 1 == ROW_FIELDS).then_some(fields)
}

fn parse_row(line: &str) -> Option<Row> {
    let [loose, exact, label, versions, module, role, own, inner, outer, specific] =
        row_fields(line)?;
    Some(Row {
        loose: u32::from_str_radix(loose, 16).ok()?,
        exact: u64::from_str_radix(exact, 16).ok()?,
        label: number(label)?,
        versions: number(versions)?,
        module: number(module)?,
        role: Role::from_code(role)?,
        own: number(own)?,
        inner: number(inner)?,
        outer: number(outer)?,
        specific: number(specific)?,
        collection: false,
    })
}

const MIN_ROW_BYTES: usize = 40;
const ROW_CHUNK: usize = 1 << 10;
pub const INFLATED_LIMIT: usize = 256 << 20;
const GZIP_HEADER: usize = 10;
const GZIP_TRAILER: usize = 8;

pub fn inflate(data: &[u8]) -> Option<String> {
    inflate_with_limit(data, INFLATED_LIMIT)
}

pub fn inflate_with_limit(data: &[u8], limit: usize) -> Option<String> {
    let body = data.get(GZIP_HEADER..data.len().checked_sub(GZIP_TRAILER)?)?;
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit).ok()?;
    String::from_utf8(raw).ok()
}

fn builtin_sources() -> Vec<(&'static str, &'static [u8])> {
    let mut sources: Vec<(&'static str, &'static [u8])> = Vec::new();
    #[cfg(feature = "libraries-core")]
    sources.extend_from_slice(untwist_libraries_core::TABLES);
    #[cfg(feature = "libraries-corejs")]
    sources.extend_from_slice(untwist_libraries_corejs::TABLES);
    sources
}

pub struct LibraryTables {
    ids: Vec<String>,
    table: Table,
}

impl LibraryTables {
    pub fn from_gz_bytes(data: &[u8]) -> Option<Self> {
        Self::from_text(&inflate(data)?)
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let id = text.lines().next()?.split('\t').nth(2)?.to_string();
        Some(Self {
            ids: vec![id],
            table: Table::parse(text)?,
        })
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub(super) fn into_parts(self) -> (Vec<String>, Table) {
        (self.ids, self.table)
    }
}

pub(super) fn builtin_tables() -> (Vec<String>, Table) {
    let mut ids = Vec::new();
    let mut tables = Vec::new();
    for (id, data) in builtin_sources() {
        if let Some(table) = inflate(data).and_then(|text| Table::parse(&text)) {
            ids.push(id.to_string());
            tables.push(table);
        }
    }
    let table = match tables.len() {
        0 => Table::default(),
        1 => tables.into_iter().next().unwrap_or_default(),
        _ => Table::merge(tables),
    };
    (ids, table)
}

pub use super::registry::{current, load, loaded_ids};

#[cfg(test)]
mod tests {
    use super::*;

    fn complete_row() -> RowData {
        RowData {
            loose: 7,
            exact: 9,
            label: "ieee754".to_string(),
            versions: "1.2.1".to_string(),
            module: "index.js".to_string(),
            role: Role::Complete,
            own: Some("ieee754/index.js".to_string()),
            inner: Vec::new(),
            outer: Vec::new(),
            specific: 3,
        }
    }

    #[test]
    fn table_lines_split_like_str_lines() {
        for text in [
            "",
            "a",
            "a\n",
            "a\nb",
            "a\r\nb\r\n",
            "\n\n",
            "a\r",
            "\r\n",
            "x\n\ny\r\r\n",
        ] {
            let fast: Vec<&str> = TextLines { rest: text }.collect();
            let slow: Vec<&str> = text.lines().collect();
            assert_eq!(fast, slow, "{text:?}");
        }
    }

    fn grouped_row(exact: u64, module: &str, own: &str, inner: &[&str], role: Role) -> RowData {
        RowData {
            loose: exact as u32 % 3,
            exact,
            label: "pkg".to_string(),
            versions: format!("1.{}.0", exact % 4),
            module: module.to_string(),
            role,
            own: Some(own.to_string()),
            inner: inner.iter().map(|name| Some(name.to_string())).collect(),
            outer: vec![None, Some(format!("o{exact}"))],
            specific: 2,
        }
    }

    fn read_back(table: &Table) -> Vec<RowData> {
        table
            .rows
            .iter()
            .chain(&table.order)
            .map(|row| table.data(row))
            .collect()
    }

    #[test]
    fn a_grouped_table_reads_back_to_the_same_rows_in_the_same_order() {
        let rows = vec![
            grouped_row(5, "b.js", "same", &["x", "y"], Role::Function),
            grouped_row(5, "a.js", "Same", &["y"], Role::Function),
            grouped_row(1, "b.js", "f", &["x", "y"], Role::Function),
            grouped_row(9, "a.js", "g", &[], Role::Wrapper),
            grouped_row(5, "a.js", "s_ame", &["z"], Role::Function),
            grouped_row(3, "c.js", "h", &["q"], Role::Order),
            grouped_row(2, "a.js", "i", &["x", "y"], Role::Function),
        ];
        let table = Table::from_rows(&rows);
        let grouped = table.write_grouped("pkg");
        assert_ne!(grouped, table.write("pkg"));
        let back = Table::parse(&grouped).expect("the grouped table parses");
        assert_eq!(read_back(&back), read_back(&table));
    }

    #[test]
    fn rows_parse_only_with_exactly_ten_fields() {
        let ten = "0000000a\t000000000000000b\t1\t2\t3\tm\t4\t5\t6\t7";
        let row = parse_row(ten).map(|row| (row.loose, row.exact, row.own, row.specific));
        assert_eq!(row, Some((10, 11, 4, 7)));
        assert!(parse_row(&format!("{ten}\t8")).is_none());
        assert!(parse_row(ten.rsplit_once('\t').map_or("", |(head, _)| head)).is_none());
        assert!(parse_row("").is_none());
    }

    #[test]
    fn complete_rows_survive_only_in_a_table_marked_checked() {
        let text = Table::from_rows(&[complete_row()]).write("t");
        assert!(text.starts_with(&format!("{HEADER}\t{FORMAT}\tt\t{COMPLETE_CHECKED}\n")));
        let checked = Table::parse(&text).expect("the table parses");
        assert_eq!(checked.rows[0].role, Role::Complete);
        let unmarked = text.replacen(&format!("\t{COMPLETE_CHECKED}"), "", 1);
        let old = Table::parse(&unmarked).expect("the old table parses");
        assert_eq!(old.rows[0].role, Role::Module);
        assert_eq!(old.own(&old.rows[0]), Some("ieee754/index.js"));
    }

    #[test]
    fn a_table_without_complete_rows_keeps_the_old_header() {
        let row = RowData {
            role: Role::Module,
            own: None,
            ..complete_row()
        };
        let text = Table::from_rows(&[row]).write("t");
        assert!(text.starts_with(&format!("{HEADER}\t{FORMAT}\tt\n")));
    }

    fn sized_table(count: usize) -> String {
        let rows: Vec<RowData> = (0..count as u64)
            .map(|exact| grouped_row(exact, "a.js", "f", &["x"], Role::Complete))
            .collect();
        Table::from_rows(&rows).write("pkg")
    }

    fn parsed_in(text: &str, chunk: usize) -> Option<(Vec<RowData>, String)> {
        let table = Table::parse_in_chunks(text, chunk)?;
        Some((read_back(&table), table.write("pkg")))
    }

    fn assert_chunk_free(text: &str) {
        let whole = parsed_in(text, usize::MAX);
        for chunk in [1, 2, ROW_CHUNK - 1, ROW_CHUNK, ROW_CHUNK + 1] {
            assert_eq!(parsed_in(text, chunk), whole, "chunk {chunk}");
        }
    }

    fn boundary_counts() -> [usize; 5] {
        [0, 1, ROW_CHUNK - 1, ROW_CHUNK, ROW_CHUNK + 1]
    }

    #[test]
    fn rows_around_the_chunk_size_parse_the_same() {
        for count in boundary_counts() {
            let text = sized_table(count);
            assert_eq!(
                parsed_in(&text, ROW_CHUNK).map(|(rows, _)| rows.len()),
                Some(count)
            );
            assert_chunk_free(&text);
            let unmarked = text.replacen(&format!("\t{COMPLETE_CHECKED}"), "", 1);
            assert_chunk_free(&unmarked);
        }
    }

    #[test]
    fn a_bad_or_missing_row_at_the_chunk_boundary_refuses_the_same() {
        let text = sized_table(ROW_CHUNK + 2);
        let header = text
            .lines()
            .position(|line| line.starts_with("#rows"))
            .unwrap_or(0);
        for bad in boundary_counts() {
            let broken: Vec<&str> = text
                .lines()
                .enumerate()
                .map(|(at, line)| if at == header + 1 + bad { "bad" } else { line })
                .collect();
            let broken = broken.join("\n");
            assert_eq!(parsed_in(&broken, ROW_CHUNK), None, "bad row {bad}");
            assert_chunk_free(&broken);
            let cut: Vec<&str> = text.lines().take(header + 1 + bad).collect();
            assert_chunk_free(&cut.join("\n"));
        }
    }
}
