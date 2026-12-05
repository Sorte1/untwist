use std::collections::{BTreeMap, BTreeSet};

use untwist_rename::library::table::{Role, RowData as Row};

pub(crate) const VENDORED_SHARE: f64 = 0.5;
const RUNTIME_PREFIX: &str = "__";

pub(crate) fn runtime_named(row: &Row) -> bool {
    row.own
        .as_deref()
        .is_some_and(|own| own.starts_with(RUNTIME_PREFIX))
}

fn label_keys(rows: &[Row]) -> BTreeMap<&str, BTreeSet<u64>> {
    let mut keys: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.role != Role::Order) {
        keys.entry(row.label.as_str())
            .or_default()
            .insert(row.exact);
    }
    keys
}

fn owns(small: (&str, usize), large: (&str, usize)) -> bool {
    (small.1, small.0) < (large.1, large.0)
}

pub(crate) fn vendored_copies(
    rows: &[Row],
    downloads: &BTreeMap<String, u64>,
) -> BTreeSet<(String, u64)> {
    let popularity = |label: &str| downloads.get(label).copied().unwrap_or(0);
    let keys = label_keys(rows);
    let mut holders: BTreeMap<u64, Vec<&str>> = BTreeMap::new();
    for (label, exacts) in &keys {
        for exact in exacts {
            holders.entry(*exact).or_default().push(label);
        }
    }
    let mut shared: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for labels in holders.values().filter(|labels| labels.len() > 1) {
        for a in labels {
            for b in labels.iter().filter(|b| *b != a) {
                *shared.entry((a, b)).or_default() += 1;
            }
        }
    }
    let mut copies = BTreeSet::new();
    for ((owner, copy), count) in shared {
        let owner_size = keys[owner].len();
        let vendored = count as f64 >= owner_size as f64 * VENDORED_SHARE;
        let original = popularity(owner) >= popularity(copy);
        if !vendored || !original || !owns((owner, owner_size), (copy, keys[copy].len())) {
            continue;
        }
        for exact in keys[owner].intersection(&keys[copy]) {
            copies.insert((copy.to_string(), *exact));
        }
    }
    copies
}

fn holders(rows: &[Row]) -> BTreeMap<u64, BTreeSet<&str>> {
    let mut holders: BTreeMap<u64, BTreeSet<&str>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.role != Role::Order) {
        holders.entry(row.exact).or_default().insert(&row.label);
    }
    holders
}

pub(crate) fn popular_owners(
    rows: &[Row],
    downloads: &BTreeMap<String, u64>,
) -> BTreeSet<(String, u64)> {
    let count = |label: &str| downloads.get(label).copied().unwrap_or(0);
    let mut losers = BTreeSet::new();
    for (exact, labels) in holders(rows)
        .into_iter()
        .filter(|(_, labels)| labels.len() > 1)
    {
        let owner = labels
            .iter()
            .copied()
            .max_by(|a, b| count(a).cmp(&count(b)).then_with(|| b.cmp(a)))
            .unwrap_or_default();
        for label in labels.into_iter().filter(|label| *label != owner) {
            losers.insert((label.to_string(), exact));
        }
    }
    losers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(exact: u64, label: &str) -> Row {
        Row {
            loose: 1,
            exact,
            label: label.to_string(),
            versions: "1.0.0".to_string(),
            module: "index.js".to_string(),
            role: Role::Function,
            own: None,
            inner: Vec::new(),
            outer: Vec::new(),
            specific: 3,
        }
    }

    #[test]
    fn a_package_that_vendors_most_of_another_gives_up_the_shared_rows() {
        let mut rows: Vec<Row> = (1..=4).map(|exact| row(exact, "eventemitter3")).collect();
        rows.extend((1..=3).map(|exact| row(exact, "phaser")));
        rows.extend((10..=40).map(|exact| row(exact, "phaser")));
        rows.extend([row(10, "other"), row(50, "other"), row(51, "other")]);
        let copies = vendored_copies(&rows, &BTreeMap::new());
        let expected: BTreeSet<(String, u64)> =
            (1..=3).map(|exact| ("phaser".to_string(), exact)).collect();
        assert_eq!(copies, expected);
    }

    #[test]
    fn a_shape_in_a_few_packages_stays_with_the_most_downloaded_one() {
        let rows = [
            row(1, "ms"),
            row(1, "mqtt"),
            row(1, "engine.io-client"),
            row(2, "mqtt"),
            row(3, "unknown"),
            row(3, "mqtt"),
        ];
        let downloads = BTreeMap::from([
            ("ms".to_string(), 300),
            ("mqtt".to_string(), 20),
            ("engine.io-client".to_string(), 90),
        ]);
        let losers = popular_owners(&rows, &downloads);
        let expected = BTreeSet::from([
            ("mqtt".to_string(), 1),
            ("engine.io-client".to_string(), 1),
            ("unknown".to_string(), 3),
        ]);
        assert_eq!(losers, expected);
    }

    #[test]
    fn a_tie_in_downloads_goes_to_the_first_label_by_name() {
        let rows = [row(1, "b"), row(1, "a")];
        let losers = popular_owners(&rows, &BTreeMap::new());
        assert_eq!(losers, BTreeSet::from([("b".to_string(), 1)]));
    }

    #[test]
    fn a_small_clone_with_fewer_downloads_does_not_take_the_original_rows() {
        let mut rows: Vec<Row> = (1..=3).map(|exact| row(exact, "buffer-clone")).collect();
        rows.extend((1..=40).map(|exact| row(exact, "buffer")));
        let downloads = BTreeMap::from([
            ("buffer".to_string(), 1_000),
            ("buffer-clone".to_string(), 5),
        ]);
        assert!(vendored_copies(&rows, &downloads).is_empty());
        assert_eq!(vendored_copies(&rows, &BTreeMap::new()).len(), 3);
    }

    #[test]
    fn a_double_underscore_name_is_a_bundler_runtime_row() {
        let mut runtime = row(1, "phaser");
        runtime.own = Some("__webpack_require__".to_string());
        assert!(runtime_named(&runtime));
        assert!(!runtime_named(&row(2, "phaser")));
    }
}
