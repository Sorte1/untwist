use super::*;

fn parsed_by_fields(text: &str) -> Option<Table> {
    parse_parts_with(text, parse_rows_by_fields).map(Table::assemble)
}

fn core_js_text() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../untwist-libraries-corejs/data/core-js.table.gz"
    );
    let bytes = std::fs::read(path).expect("the core-js table");
    inflate(&bytes).expect("the core-js table inflates")
}

fn crafted_table() -> String {
    let row = |exact: u64, role: Role, own: &str| RowData {
        loose: (exact % 5) as u32,
        exact,
        label: format!("pkg{}", exact % 3),
        versions: "1.0.0".to_string(),
        module: format!("m{}.js", exact % 4),
        role,
        own: Some(own.to_string()),
        inner: vec![Some("a".to_string()), None],
        outer: vec![Some(format!("o{exact}"))],
        specific: (exact % 7) as u32,
    };
    let rows: Vec<RowData> = [
        (7, Role::Module),
        (3, Role::Complete),
        (7, Role::Function),
        (0, Role::Order),
        (u64::MAX, Role::Wrapper),
        (3, Role::Export),
        (9, Role::Order),
        (7, Role::Complete),
        (1, Role::Module),
    ]
    .into_iter()
    .map(|(exact, role)| row(exact, role, &format!("f{exact}")))
    .collect();
    Table::from_rows(&rows).write("crafted")
}

fn row_lines(text: &str) -> (Vec<&str>, Vec<&str>) {
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with("#rows"))
        .unwrap_or(0)
        + 1;
    (lines[..at].to_vec(), lines[at..].to_vec())
}

fn mutate_rows(text: &str, change: impl Fn(&str) -> String) -> String {
    let (head, rows) = row_lines(text);
    let rows: Vec<String> = rows.iter().map(|row| change(row)).collect();
    format!("{}\n{}", head.join("\n"), rows.join("\n"))
}

fn mutate_first_row(text: &str, change: impl Fn(&str) -> String) -> String {
    let (head, rows) = row_lines(text);
    let mut rows: Vec<String> = rows.iter().map(|row| row.to_string()).collect();
    rows[0] = change(&rows[0]);
    format!("{}\n{}", head.join("\n"), rows.join("\n"))
}

fn crafted_variants() -> Vec<String> {
    let base = crafted_table();
    let unmarked = base.replacen(&format!("\t{COMPLETE_CHECKED}"), "", 1);
    let (head, rows) = row_lines(&base);
    let count = rows.len();
    let recount = |count: usize| {
        let head: Vec<String> = head
            .iter()
            .map(|line| match line.starts_with("#rows") {
                true => format!("#rows\t{count}"),
                false => line.to_string(),
            })
            .collect();
        format!("{}\n{}", head.join("\n"), rows.join("\n"))
    };
    let field = |index: usize, value: &'static str| {
        move |row: &str| {
            let mut fields: Vec<&str> = row.split('\t').collect();
            fields[index] = value;
            fields.join("\t")
        }
    };
    vec![
        base.clone(),
        unmarked.clone(),
        base.replace('\n', "\r\n"),
        format!("{base}\n"),
        base.trim_end().to_string(),
        recount(0),
        recount(1),
        recount(count - 1),
        recount(count + 3),
        mutate_rows(&base, str::to_uppercase),
        mutate_rows(&base, |row| format!("{row}\r")),
        mutate_first_row(&base, |row| format!("{row}\t")),
        mutate_first_row(&base, |row| format!("{row} ")),
        mutate_first_row(&base, |row| row.to_uppercase()),
        mutate_first_row(&base, |row| format!("+{}", &row[1..])),
        mutate_first_row(&base, |row| row[1..].to_string()),
        mutate_first_row(&base, |row| format!("0{row}")),
        mutate_first_row(&base, field(2, "+1")),
        mutate_first_row(&base, field(2, "007")),
        mutate_first_row(&base, field(2, "0000000001")),
        mutate_first_row(&base, field(2, "999999999")),
        mutate_first_row(&base, field(2, "4294967295")),
        mutate_first_row(&base, field(2, "4294967296")),
        mutate_first_row(&base, field(2, "")),
        mutate_first_row(&base, field(5, "c")),
        mutate_first_row(&base, field(5, "o")),
        mutate_first_row(&base, field(5, "x")),
        mutate_first_row(&base, field(5, "mm")),
        mutate_first_row(&base, field(5, "é")),
        mutate_first_row(&base, field(9, "")),
        mutate_first_row(&base, |_| String::new()),
        mutate_first_row(&unmarked, field(5, "c")),
        base.replacen("#rows", "#strings", 1),
        base.replacen(FORMAT, "v1", 1),
        String::new(),
    ]
}

fn exact_ranges_by_hash(table: &Table) -> FxHashMap<u64, std::ops::Range<usize>> {
    let mut ranges: FxHashMap<u64, std::ops::Range<usize>> = FxHashMap::default();
    for (index, row) in table.rows.iter().enumerate() {
        ranges
            .entry(row.exact)
            .and_modify(|range| range.end += 1)
            .or_insert(index..index + 1);
    }
    ranges
}

fn assert_lookups_match_a_hash(table: &Table) {
    let ranges = exact_ranges_by_hash(table);
    let probes = ranges
        .keys()
        .flat_map(|&exact| [exact, exact.wrapping_add(1), exact.wrapping_sub(1)])
        .chain([0, u64::MAX]);
    for exact in probes {
        let expected = ranges.get(&exact).cloned().unwrap_or(0..0);
        let found: Vec<Row> = table.rows_for(exact).copied().collect();
        assert_eq!(found, table.rows[expected.clone()], "{exact:x}");
        assert_eq!(table.has_exact(exact), !expected.is_empty(), "{exact:x}");
    }
}

fn assert_same_parse(text: &str) {
    let new = Table::parse(text);
    let old = parsed_by_fields(text);
    match (&new, &old) {
        (Some(new), Some(old)) => {
            assert!(new.same_as(old), "{text:?}");
            assert_lookups_match_a_hash(new);
        }
        (None, None) => {}
        _ => panic!("one reader refused {text:?}"),
    }
}

#[test]
fn the_shipped_core_js_table_parses_the_same_both_ways() {
    let text = core_js_text();
    assert_same_parse(&text);
    let table = Table::parse(&text).expect("the core-js table parses");
    assert!(table.rows.len() > 10_000, "{}", table.rows.len());
    for row in table.rows.iter().take(64) {
        assert!(table.has_loose(row.loose));
    }
}

#[test]
fn crafted_tables_parse_the_same_both_ways() {
    for text in crafted_variants() {
        assert_same_parse(&text);
    }
}

#[test]
fn merging_parsed_parts_matches_merging_whole_tables() {
    let tables = [
        core_js_text(),
        crafted_table(),
        crafted_variants()[1].clone(),
    ];
    for count in 1..=tables.len() {
        let texts = &tables[..count];
        let wholes: Vec<Table> = texts
            .iter()
            .filter_map(|text| parsed_by_fields(text))
            .collect();
        let old = Table::merge(wholes);
        let parts: Vec<Parts> = texts
            .iter()
            .filter_map(|text| parse_parts(text, ROW_CHUNK))
            .collect();
        let new = Table::merge_parts(parts);
        assert!(new.same_as(&old), "{count}");
        assert_lookups_match_a_hash(&new);
    }
}

#[test]
fn adding_parts_to_a_table_matches_merging_whole_tables() {
    let base = Table::parse(&crafted_table()).expect("the crafted table parses");
    let extra = crafted_variants()[1].clone();
    let old = Table::merge(vec![
        base.clone(),
        parsed_by_fields(&extra).expect("parses"),
    ]);
    let new = base.with_parts(parse_parts(&extra, ROW_CHUNK).expect("parses"));
    assert!(new.same_as(&old));
}
