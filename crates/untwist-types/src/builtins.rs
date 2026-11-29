use untwist_core::semantic::builtins::Reliance;

use crate::shapes::Shape;
use crate::ty::{Kind, Ty};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Num,
    Str,
    Bool,
    StrOrUndefined,
    NumOrUndefined,
}

impl Out {
    pub fn ty(self) -> Ty {
        match self {
            Out::Num => Ty::number(),
            Out::Str => Ty::string(),
            Out::Bool => Ty::boolean(),
            Out::StrOrUndefined => Ty::string().join(&Ty::undefined()),
            Out::NumOrUndefined => Ty::number().join(&Ty::undefined()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    Num,
    Str,
    Any,
    Primitive,
    Pattern,
    Replacement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Global,
    Static(&'static str),
    Proto(Kind),
    Shape(Shape),
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub owner: Owner,
    pub key: &'static str,
    pub proof: Out,
    pub lib: Out,
    pub params: &'static [Param],
    pub call: bool,
}

const fn call(owner: Owner, key: &'static str, out: Out, params: &'static [Param]) -> Row {
    Row {
        owner,
        key,
        proof: out,
        lib: out,
        params,
        call: true,
    }
}

const fn read(owner: Owner, key: &'static str) -> Row {
    Row {
        owner,
        key,
        proof: Out::Num,
        lib: Out::Num,
        params: &[],
        call: false,
    }
}

const G: Owner = Owner::Global;
const MATH: Owner = Owner::Static("Math");
const NUMBER: Owner = Owner::Static("Number");
const STRING: Owner = Owner::Static("String");
const STR: Owner = Owner::Proto(Kind::String);
const NUM: Owner = Owner::Proto(Kind::Number);
const BOOL: Owner = Owner::Proto(Kind::Boolean);
const OBJECT: Owner = Owner::Static("Object");
const DATE: Owner = Owner::Static("Date");
const ARRAY: Owner = Owner::Shape(Shape::Array);
const TYPED: Owner = Owner::Shape(Shape::TypedArray);
const REGEXP: Owner = Owner::Shape(Shape::RegExp);
const DATE_OF: Owner = Owner::Shape(Shape::Date);
const MAP: Owner = Owner::Shape(Shape::Map);
const SET: Owner = Owner::Shape(Shape::Set);
const WEAK_MAP: Owner = Owner::Shape(Shape::WeakMap);
const WEAK_SET: Owner = Owner::Shape(Shape::WeakSet);

const fn flag(owner: Owner, key: &'static str) -> Row {
    Row {
        owner,
        key,
        proof: Out::Bool,
        lib: Out::Bool,
        params: &[],
        call: false,
    }
}

const fn text(owner: Owner, key: &'static str) -> Row {
    Row {
        owner,
        key,
        proof: Out::Str,
        lib: Out::Str,
        params: &[],
        call: false,
    }
}

const N: &[Param] = &[Param::Num];
const NN: &[Param] = &[Param::Num, Param::Num];
const S: &[Param] = &[Param::Str];
const SN: &[Param] = &[Param::Str, Param::Num];
const A: &[Param] = &[Param::Any];
const AA: &[Param] = &[Param::Any, Param::Any];
const NONE: &[Param] = &[];
const MANY_A: &[Param] = &[
    Param::Any,
    Param::Any,
    Param::Any,
    Param::Any,
    Param::Any,
    Param::Any,
];
const MANY_N: &[Param] = &[
    Param::Num,
    Param::Num,
    Param::Num,
    Param::Num,
    Param::Num,
    Param::Num,
];

pub const ROWS: &[Row] = &[
    call(G, "parseInt", Out::Num, SN),
    call(G, "parseFloat", Out::Num, S),
    call(G, "isNaN", Out::Bool, N),
    call(G, "isFinite", Out::Bool, N),
    call(G, "String", Out::Str, A),
    call(G, "Number", Out::Num, A),
    call(G, "Boolean", Out::Bool, A),
    call(G, "encodeURIComponent", Out::Str, &[Param::Primitive]),
    call(G, "encodeURI", Out::Str, S),
    call(G, "decodeURIComponent", Out::Str, S),
    call(G, "decodeURI", Out::Str, S),
    call(G, "escape", Out::Str, S),
    call(G, "unescape", Out::Str, S),
    call(MATH, "abs", Out::Num, N),
    call(MATH, "acos", Out::Num, N),
    call(MATH, "asin", Out::Num, N),
    call(MATH, "atan", Out::Num, N),
    call(MATH, "atan2", Out::Num, NN),
    call(MATH, "cbrt", Out::Num, N),
    call(MATH, "ceil", Out::Num, N),
    call(MATH, "clz32", Out::Num, N),
    call(MATH, "cos", Out::Num, N),
    call(MATH, "exp", Out::Num, N),
    call(MATH, "floor", Out::Num, N),
    call(MATH, "fround", Out::Num, N),
    call(MATH, "hypot", Out::Num, MANY_N),
    call(MATH, "imul", Out::Num, NN),
    call(MATH, "log", Out::Num, N),
    call(MATH, "log10", Out::Num, N),
    call(MATH, "log2", Out::Num, N),
    call(MATH, "max", Out::Num, MANY_N),
    call(MATH, "min", Out::Num, MANY_N),
    call(MATH, "pow", Out::Num, NN),
    call(MATH, "random", Out::Num, NONE),
    call(MATH, "round", Out::Num, N),
    call(MATH, "sign", Out::Num, N),
    call(MATH, "sin", Out::Num, N),
    call(MATH, "sqrt", Out::Num, N),
    call(MATH, "tan", Out::Num, N),
    call(MATH, "trunc", Out::Num, N),
    read(MATH, "E"),
    read(MATH, "LN2"),
    read(MATH, "LN10"),
    read(MATH, "LOG2E"),
    read(MATH, "LOG10E"),
    read(MATH, "PI"),
    read(MATH, "SQRT1_2"),
    read(MATH, "SQRT2"),
    Row {
        owner: Owner::Static("JSON"),
        key: "stringify",
        proof: Out::StrOrUndefined,
        lib: Out::Str,
        params: A,
        call: true,
    },
    call(NUMBER, "isInteger", Out::Bool, A),
    call(NUMBER, "isFinite", Out::Bool, A),
    call(NUMBER, "isNaN", Out::Bool, A),
    call(NUMBER, "isSafeInteger", Out::Bool, A),
    call(NUMBER, "parseFloat", Out::Num, S),
    call(NUMBER, "parseInt", Out::Num, SN),
    read(NUMBER, "MAX_SAFE_INTEGER"),
    read(NUMBER, "MIN_SAFE_INTEGER"),
    read(NUMBER, "EPSILON"),
    read(NUMBER, "MAX_VALUE"),
    read(NUMBER, "MIN_VALUE"),
    read(NUMBER, "POSITIVE_INFINITY"),
    read(NUMBER, "NEGATIVE_INFINITY"),
    call(STRING, "fromCharCode", Out::Str, MANY_N),
    call(Owner::Static("Array"), "isArray", Out::Bool, A),
    call(Owner::Static("Date"), "now", Out::Num, NONE),
    call(Owner::Static("Object"), "is", Out::Bool, AA),
    call(STR, "charAt", Out::Str, N),
    call(STR, "charCodeAt", Out::Num, N),
    call(STR, "codePointAt", Out::NumOrUndefined, N),
    call(STR, "at", Out::StrOrUndefined, N),
    call(STR, "indexOf", Out::Num, SN),
    call(STR, "lastIndexOf", Out::Num, SN),
    call(STR, "includes", Out::Bool, SN),
    call(STR, "startsWith", Out::Bool, SN),
    call(STR, "endsWith", Out::Bool, SN),
    call(STR, "slice", Out::Str, NN),
    call(STR, "substring", Out::Str, NN),
    call(STR, "substr", Out::Str, NN),
    call(STR, "toUpperCase", Out::Str, NONE),
    call(STR, "toLowerCase", Out::Str, NONE),
    call(STR, "trim", Out::Str, NONE),
    call(STR, "trimStart", Out::Str, NONE),
    call(STR, "trimEnd", Out::Str, NONE),
    call(STR, "padStart", Out::Str, &[Param::Num, Param::Str]),
    call(STR, "padEnd", Out::Str, &[Param::Num, Param::Str]),
    call(STR, "repeat", Out::Str, N),
    call(
        STR,
        "concat",
        Out::Str,
        &[Param::Str, Param::Str, Param::Str, Param::Str],
    ),
    call(STR, "localeCompare", Out::Num, S),
    call(STR, "toString", Out::Str, NONE),
    call(STR, "valueOf", Out::Str, NONE),
    call(
        STR,
        "replace",
        Out::Str,
        &[Param::Pattern, Param::Replacement],
    ),
    call(
        STR,
        "replaceAll",
        Out::Str,
        &[Param::Pattern, Param::Replacement],
    ),
    read(STR, "length"),
    call(NUM, "toFixed", Out::Str, N),
    call(NUM, "toPrecision", Out::Str, N),
    call(NUM, "toExponential", Out::Str, N),
    call(NUM, "toString", Out::Str, N),
    call(NUM, "valueOf", Out::Num, NONE),
    call(BOOL, "toString", Out::Str, NONE),
    call(BOOL, "valueOf", Out::Bool, NONE),
    call(G, "Date", Out::Str, NONE),
    call(STRING, "fromCodePoint", Out::Str, MANY_N),
    call(DATE, "parse", Out::Num, S),
    call(DATE, "UTC", Out::Num, MANY_N),
    call(OBJECT, "hasOwn", Out::Bool, AA),
    call(OBJECT, "isFrozen", Out::Bool, A),
    call(OBJECT, "isSealed", Out::Bool, A),
    call(OBJECT, "isExtensible", Out::Bool, A),
    call(STR, "search", Out::Num, &[Param::Pattern]),
    call(STR, "normalize", Out::Str, S),
    call(STR, "toLocaleUpperCase", Out::Str, NONE),
    call(STR, "toLocaleLowerCase", Out::Str, NONE),
    call(STR, "isWellFormed", Out::Bool, NONE),
    call(STR, "toWellFormed", Out::Str, NONE),
    call(ARRAY, "join", Out::Str, A),
    call(ARRAY, "indexOf", Out::Num, AA),
    call(ARRAY, "lastIndexOf", Out::Num, AA),
    call(ARRAY, "includes", Out::Bool, AA),
    call(ARRAY, "push", Out::Num, MANY_A),
    call(ARRAY, "unshift", Out::Num, MANY_A),
    call(ARRAY, "findIndex", Out::Num, AA),
    call(ARRAY, "findLastIndex", Out::Num, AA),
    call(ARRAY, "some", Out::Bool, AA),
    call(ARRAY, "every", Out::Bool, AA),
    call(ARRAY, "toString", Out::Str, NONE),
    call(ARRAY, "toLocaleString", Out::Str, NONE),
    read(ARRAY, "length"),
    call(TYPED, "join", Out::Str, A),
    call(TYPED, "indexOf", Out::Num, AA),
    call(TYPED, "lastIndexOf", Out::Num, AA),
    call(TYPED, "includes", Out::Bool, AA),
    call(TYPED, "findIndex", Out::Num, AA),
    call(TYPED, "findLastIndex", Out::Num, AA),
    call(TYPED, "some", Out::Bool, AA),
    call(TYPED, "every", Out::Bool, AA),
    call(TYPED, "toString", Out::Str, NONE),
    call(TYPED, "toLocaleString", Out::Str, NONE),
    read(TYPED, "length"),
    read(TYPED, "byteLength"),
    read(TYPED, "byteOffset"),
    read(Owner::Shape(Shape::ArrayBuffer), "byteLength"),
    call(REGEXP, "test", Out::Bool, A),
    call(REGEXP, "toString", Out::Str, NONE),
    text(REGEXP, "source"),
    text(REGEXP, "flags"),
    flag(REGEXP, "global"),
    flag(REGEXP, "ignoreCase"),
    flag(REGEXP, "multiline"),
    flag(REGEXP, "sticky"),
    flag(REGEXP, "unicode"),
    flag(REGEXP, "dotAll"),
    flag(REGEXP, "hasIndices"),
    call(MAP, "has", Out::Bool, A),
    call(MAP, "delete", Out::Bool, A),
    read(MAP, "size"),
    call(SET, "has", Out::Bool, A),
    call(SET, "delete", Out::Bool, A),
    read(SET, "size"),
    call(WEAK_MAP, "has", Out::Bool, A),
    call(WEAK_MAP, "delete", Out::Bool, A),
    call(WEAK_SET, "has", Out::Bool, A),
    call(WEAK_SET, "delete", Out::Bool, A),
    call(DATE_OF, "getTime", Out::Num, NONE),
    call(DATE_OF, "valueOf", Out::Num, NONE),
    call(DATE_OF, "getFullYear", Out::Num, NONE),
    call(DATE_OF, "getMonth", Out::Num, NONE),
    call(DATE_OF, "getDate", Out::Num, NONE),
    call(DATE_OF, "getDay", Out::Num, NONE),
    call(DATE_OF, "getHours", Out::Num, NONE),
    call(DATE_OF, "getMinutes", Out::Num, NONE),
    call(DATE_OF, "getSeconds", Out::Num, NONE),
    call(DATE_OF, "getMilliseconds", Out::Num, NONE),
    call(DATE_OF, "getTimezoneOffset", Out::Num, NONE),
    call(DATE_OF, "getUTCFullYear", Out::Num, NONE),
    call(DATE_OF, "getUTCMonth", Out::Num, NONE),
    call(DATE_OF, "getUTCDate", Out::Num, NONE),
    call(DATE_OF, "getUTCDay", Out::Num, NONE),
    call(DATE_OF, "getUTCHours", Out::Num, NONE),
    call(DATE_OF, "getUTCMinutes", Out::Num, NONE),
    call(DATE_OF, "getUTCSeconds", Out::Num, NONE),
    call(DATE_OF, "getUTCMilliseconds", Out::Num, NONE),
    call(DATE_OF, "setTime", Out::Num, N),
    call(DATE_OF, "setMilliseconds", Out::Num, N),
    call(DATE_OF, "setSeconds", Out::Num, MANY_N),
    call(DATE_OF, "setMinutes", Out::Num, MANY_N),
    call(DATE_OF, "setHours", Out::Num, MANY_N),
    call(DATE_OF, "setDate", Out::Num, N),
    call(DATE_OF, "setMonth", Out::Num, MANY_N),
    call(DATE_OF, "setFullYear", Out::Num, MANY_N),
    call(DATE_OF, "setUTCMilliseconds", Out::Num, N),
    call(DATE_OF, "setUTCSeconds", Out::Num, MANY_N),
    call(DATE_OF, "setUTCMinutes", Out::Num, MANY_N),
    call(DATE_OF, "setUTCHours", Out::Num, MANY_N),
    call(DATE_OF, "setUTCDate", Out::Num, N),
    call(DATE_OF, "setUTCMonth", Out::Num, MANY_N),
    call(DATE_OF, "setUTCFullYear", Out::Num, MANY_N),
    call(DATE_OF, "toISOString", Out::Str, NONE),
    call(DATE_OF, "toString", Out::Str, NONE),
    call(DATE_OF, "toDateString", Out::Str, NONE),
    call(DATE_OF, "toTimeString", Out::Str, NONE),
    call(DATE_OF, "toUTCString", Out::Str, NONE),
    call(DATE_OF, "toLocaleString", Out::Str, AA),
    call(DATE_OF, "toLocaleDateString", Out::Str, AA),
    call(DATE_OF, "toLocaleTimeString", Out::Str, AA),
];

const ROOTS: &[&str] = &[
    "Math",
    "JSON",
    "Number",
    "String",
    "Boolean",
    "Array",
    "Object",
    "Date",
    "RegExp",
    "Map",
    "Set",
    "WeakMap",
    "WeakSet",
    "ArrayBuffer",
    "parseInt",
    "parseFloat",
    "isNaN",
    "isFinite",
    "encodeURIComponent",
    "encodeURI",
    "decodeURIComponent",
    "decodeURI",
    "escape",
    "unescape",
    "Int8Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "Int16Array",
    "Uint16Array",
    "Int32Array",
    "Uint32Array",
    "Float32Array",
    "Float64Array",
    "BigInt64Array",
    "BigUint64Array",
];

pub const RELIANCE: Reliance = Reliance {
    roots: ROOTS,
    members: &[
        (
            "Math",
            false,
            &[
                "abs", "acos", "asin", "atan", "atan2", "cbrt", "ceil", "clz32", "cos", "exp",
                "floor", "fround", "hypot", "imul", "log", "log10", "log2", "max", "min", "pow",
                "random", "round", "sign", "sin", "sqrt", "tan", "trunc",
            ],
        ),
        ("JSON", false, &["stringify"]),
        (
            "Number",
            false,
            &[
                "isInteger",
                "isFinite",
                "isNaN",
                "isSafeInteger",
                "parseFloat",
                "parseInt",
            ],
        ),
        (
            "Number",
            true,
            &[
                "toFixed",
                "toPrecision",
                "toExponential",
                "toString",
                "valueOf",
            ],
        ),
        ("String", false, &["fromCharCode", "fromCodePoint"]),
        (
            "String",
            true,
            &[
                "charAt",
                "charCodeAt",
                "codePointAt",
                "at",
                "indexOf",
                "lastIndexOf",
                "includes",
                "startsWith",
                "endsWith",
                "slice",
                "substring",
                "substr",
                "toUpperCase",
                "toLowerCase",
                "trim",
                "trimStart",
                "trimEnd",
                "padStart",
                "padEnd",
                "repeat",
                "concat",
                "localeCompare",
                "toString",
                "valueOf",
                "replace",
                "replaceAll",
                "split",
                "search",
                "normalize",
                "toLocaleUpperCase",
                "toLocaleLowerCase",
                "isWellFormed",
                "toWellFormed",
            ],
        ),
        ("Boolean", false, &[]),
        ("Boolean", true, &["toString", "valueOf"]),
        ("Array", false, &["isArray", "from", "of"]),
        (
            "Object",
            false,
            &[
                "is",
                "keys",
                "values",
                "entries",
                "getOwnPropertyNames",
                "hasOwn",
                "isFrozen",
                "isSealed",
                "isExtensible",
            ],
        ),
        ("Date", false, &["now", "parse", "UTC"]),
        ("RegExp", false, &[]),
    ],
};

pub fn static_root(name: &str) -> &'static str {
    ROOTS
        .iter()
        .find(|root| **root == name)
        .copied()
        .unwrap_or("")
}

pub fn find(owner: Owner, key: &str, called: bool) -> Option<&'static Row> {
    ROWS.iter()
        .find(|row| row.owner == owner && row.key == key && row.call == called)
}

pub const ANY_ARGUMENT_CALLEES: &[(&str, &str)] = &[
    ("console", "log"),
    ("console", "warn"),
    ("console", "error"),
    ("console", "info"),
    ("console", "debug"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::TYPED_ARRAYS;

    #[test]
    fn every_row_key_is_relied_on_when_its_owner_is_a_built_in() {
        for row in ROWS {
            let (root, prototype) = match row.owner {
                Owner::Global => continue,
                Owner::Static(root) => (root, false),
                Owner::Proto(Kind::String) => ("String", true),
                Owner::Proto(Kind::Number) => ("Number", true),
                Owner::Proto(Kind::Boolean) => ("Boolean", true),
                Owner::Proto(_) | Owner::Shape(_) => continue,
            };
            if !row.call || matches!(row.owner, Owner::Proto(_)) && row.key == "length" {
                continue;
            }
            assert!(
                RELIANCE.roots.contains(&root),
                "{root} is not a relied root"
            );
            let listed = RELIANCE.members.iter().any(|(owner, proto, keys)| {
                *owner == root && *proto == prototype && keys.contains(&row.key)
            });
            assert!(
                listed,
                "{root}{} {} is not relied on",
                if prototype { ".prototype" } else { "" },
                row.key
            );
        }
    }

    #[test]
    fn every_shape_prototype_is_relied_on_whole() {
        let roots = [
            "Array",
            "Object",
            "Date",
            "RegExp",
            "Map",
            "Set",
            "WeakMap",
            "WeakSet",
            "ArrayBuffer",
        ];
        for root in roots.iter().chain(TYPED_ARRAYS) {
            assert!(RELIANCE.roots.contains(root), "{root}");
            let listed = RELIANCE
                .members
                .iter()
                .any(|(owner, prototype, _)| owner == root && *prototype);
            assert!(!listed, "{root}.prototype must be relied on for every key");
        }
    }

    #[test]
    fn every_global_row_is_a_relied_root() {
        for row in ROWS.iter().filter(|row| row.owner == Owner::Global) {
            assert!(RELIANCE.roots.contains(&row.key), "{}", row.key);
        }
    }
}
