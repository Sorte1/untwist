use rustc_hash::FxHashMap;
use untwist_eval::fold::Const;

pub(super) const NAMED: u32 = 1 << 31;

const MAX_INDEX: f64 = 255.0;

const INHERITED: [&str; 52] = [
    "length",
    "constructor",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
    "at",
    "concat",
    "copyWithin",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "pop",
    "push",
    "reduce",
    "reduceRight",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "toReversed",
    "toSorted",
    "toSpliced",
    "unshift",
    "values",
    "with",
    "group",
    "groupToMap",
    "prototype",
];

#[derive(Default)]
pub(super) struct SlotKeys {
    names: FxHashMap<String, u32>,
}

fn index(text: &str) -> Option<u32> {
    let value: u32 = text.parse().ok()?;
    (value.to_string() == text && f64::from(value) <= MAX_INDEX).then_some(value)
}

impl SlotKeys {
    pub(super) fn key(&mut self, value: &Const) -> Option<u32> {
        match value {
            Const::Num(n) if n.fract() == 0.0 && (0.0..=MAX_INDEX).contains(n) => Some(*n as u32),
            Const::Num(n) if n.fract() == 0.0 && *n < 0.0 && *n > -1e15 => {
                self.key(&Const::Str(format!("{}", *n as i64)))
            }
            Const::Str(text) => match index(text) {
                Some(index) => Some(index),
                None if INHERITED.contains(&text.as_str()) => None,
                None => {
                    let next = NAMED + self.names.len() as u32;
                    Some(*self.names.entry(text.clone()).or_insert(next))
                }
            },
            _ => None,
        }
    }
}
