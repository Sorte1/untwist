use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_semantic::AstNodes;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

use crate::builtins::Owner;
use crate::facts::Ctx;
use crate::ty::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Array,
    TypedArray,
    ArrayBuffer,
    RegExp,
    Date,
    Map,
    Set,
    WeakMap,
    WeakSet,
}

pub const TYPED_ARRAYS: &[&str] = &[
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

const CONSTRUCTED: &[(&str, Shape)] = &[
    ("Array", Shape::Array),
    ("ArrayBuffer", Shape::ArrayBuffer),
    ("RegExp", Shape::RegExp),
    ("Date", Shape::Date),
    ("Map", Shape::Map),
    ("Set", Shape::Set),
    ("WeakMap", Shape::WeakMap),
    ("WeakSet", Shape::WeakSet),
];

pub fn constructed(name: &str) -> Option<Shape> {
    if TYPED_ARRAYS.contains(&name) {
        return Some(Shape::TypedArray);
    }
    CONSTRUCTED
        .iter()
        .find(|(root, _)| *root == name)
        .map(|(_, shape)| *shape)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Made {
    Fresh(Shape),
    Receiver,
}

const ARRAY_FRESH: &[&str] = &[
    "slice",
    "concat",
    "map",
    "filter",
    "flat",
    "flatMap",
    "splice",
    "toSorted",
    "toReversed",
    "toSpliced",
    "with",
];
const TYPED_FRESH: &[&str] = &[
    "slice",
    "subarray",
    "map",
    "filter",
    "toSorted",
    "toReversed",
    "with",
];
const IN_PLACE: &[&str] = &["reverse", "sort", "fill", "copyWithin"];
const KEYS: &[&str] = &["keys", "values", "entries", "getOwnPropertyNames"];

pub fn made(owner: Owner, key: &str) -> Option<Made> {
    match owner {
        Owner::Global if key == "Array" => Some(Made::Fresh(Shape::Array)),
        Owner::Static("Array") if matches!(key, "from" | "of") => Some(Made::Fresh(Shape::Array)),
        Owner::Static("Object") if KEYS.contains(&key) => Some(Made::Fresh(Shape::Array)),
        Owner::Proto(Kind::String) if key == "split" => Some(Made::Fresh(Shape::Array)),
        Owner::Shape(Shape::Array) if ARRAY_FRESH.contains(&key) => Some(Made::Fresh(Shape::Array)),
        Owner::Shape(Shape::TypedArray) if TYPED_FRESH.contains(&key) => {
            Some(Made::Fresh(Shape::TypedArray))
        }
        Owner::Shape(Shape::ArrayBuffer) if key == "slice" => Some(Made::Fresh(Shape::ArrayBuffer)),
        Owner::Shape(Shape::Array | Shape::TypedArray) if IN_PLACE.contains(&key) => {
            Some(Made::Receiver)
        }
        Owner::Shape(Shape::Map | Shape::WeakMap) if key == "set" => Some(Made::Receiver),
        Owner::Shape(Shape::Set | Shape::WeakSet) if key == "add" => Some(Made::Receiver),
        _ => None,
    }
}

struct Inert {
    shape: Shape,
    calls: &'static [&'static str],
    statements: &'static [&'static str],
    reads: &'static [&'static str],
    elements: bool,
}

const DATE_CALLS: &[&str] = &[
    "getTime",
    "valueOf",
    "getFullYear",
    "getMonth",
    "getDate",
    "getDay",
    "getHours",
    "getMinutes",
    "getSeconds",
    "getMilliseconds",
    "getTimezoneOffset",
    "getUTCFullYear",
    "getUTCMonth",
    "getUTCDate",
    "getUTCDay",
    "getUTCHours",
    "getUTCMinutes",
    "getUTCSeconds",
    "getUTCMilliseconds",
    "setTime",
    "setMilliseconds",
    "setSeconds",
    "setMinutes",
    "setHours",
    "setDate",
    "setMonth",
    "setFullYear",
    "setUTCMilliseconds",
    "setUTCSeconds",
    "setUTCMinutes",
    "setUTCHours",
    "setUTCDate",
    "setUTCMonth",
    "setUTCFullYear",
    "toISOString",
    "toString",
    "toDateString",
    "toTimeString",
    "toUTCString",
    "toLocaleString",
    "toLocaleDateString",
    "toLocaleTimeString",
];

const INERT: &[Inert] = &[
    Inert {
        shape: Shape::Array,
        calls: &[
            "join",
            "indexOf",
            "lastIndexOf",
            "includes",
            "push",
            "unshift",
            "pop",
            "shift",
            "at",
            "slice",
            "concat",
            "splice",
            "toSorted",
            "toReversed",
            "toSpliced",
            "with",
            "flat",
            "toString",
            "toLocaleString",
        ],
        statements: IN_PLACE,
        reads: &["length"],
        elements: true,
    },
    Inert {
        shape: Shape::TypedArray,
        calls: &[
            "join",
            "indexOf",
            "lastIndexOf",
            "includes",
            "at",
            "slice",
            "subarray",
            "toSorted",
            "toReversed",
            "with",
            "toString",
            "toLocaleString",
        ],
        statements: &["reverse", "sort", "fill", "copyWithin", "set"],
        reads: &["length", "byteLength", "byteOffset", "buffer"],
        elements: true,
    },
    Inert {
        shape: Shape::ArrayBuffer,
        calls: &["slice"],
        statements: &[],
        reads: &["byteLength"],
        elements: false,
    },
    Inert {
        shape: Shape::RegExp,
        calls: &["test", "exec", "toString"],
        statements: &[],
        reads: &[
            "source",
            "flags",
            "global",
            "ignoreCase",
            "multiline",
            "sticky",
            "unicode",
            "dotAll",
            "hasIndices",
            "lastIndex",
        ],
        elements: false,
    },
    Inert {
        shape: Shape::Date,
        calls: DATE_CALLS,
        statements: &[],
        reads: &[],
        elements: false,
    },
    Inert {
        shape: Shape::Map,
        calls: &["has", "get", "delete"],
        statements: &["set", "clear"],
        reads: &["size"],
        elements: false,
    },
    Inert {
        shape: Shape::Set,
        calls: &["has", "delete"],
        statements: &["add", "clear"],
        reads: &["size"],
        elements: false,
    },
    Inert {
        shape: Shape::WeakMap,
        calls: &["has", "get", "delete"],
        statements: &["set"],
        reads: &[],
        elements: false,
    },
    Inert {
        shape: Shape::WeakSet,
        calls: &["has", "delete"],
        statements: &["add"],
        reads: &[],
        elements: false,
    },
];

fn inert(shape: Shape) -> &'static Inert {
    INERT
        .iter()
        .find(|row| row.shape == shape)
        .unwrap_or(&INERT[0])
}

pub fn parent_past_chain(nodes: &AstNodes<'_>, node: NodeId) -> NodeId {
    let parent = nodes.parent_id(node);
    match nodes.kind(parent) {
        AstKind::ChainExpression(_) => nodes.parent_id(parent),
        _ => parent,
    }
}

fn is_write_target(cx: &Ctx<'_, '_>, member: NodeId) -> bool {
    let span = cx.nodes.kind(member).span();
    match cx.nodes.kind(parent_past_chain(cx.nodes, member)) {
        AstKind::AssignmentExpression(assign) => assign.left.span() == span,
        AstKind::UpdateExpression(_)
        | AstKind::ForInStatement(_)
        | AstKind::ForOfStatement(_)
        | AstKind::ArrayAssignmentTarget(_)
        | AstKind::ObjectAssignmentTarget(_)
        | AstKind::AssignmentTargetWithDefault(_)
        | AstKind::AssignmentTargetPropertyProperty(_)
        | AstKind::AssignmentTargetRest(_)
        | AstKind::ParenthesizedExpression(_) => true,
        AstKind::UnaryExpression(unary) => unary.operator == UnaryOperator::Delete,
        _ => false,
    }
}

fn is_callee(cx: &Ctx<'_, '_>, member: NodeId) -> Option<NodeId> {
    let span = cx.nodes.kind(member).span();
    match cx.nodes.parent_kind(member) {
        AstKind::CallExpression(call) if call.callee.span() == span => {
            Some(cx.nodes.parent_id(member))
        }
        _ => None,
    }
}

fn is_tag(cx: &Ctx<'_, '_>, member: NodeId) -> bool {
    let span = cx.nodes.kind(member).span();
    matches!(cx.nodes.parent_kind(member),
        AstKind::TaggedTemplateExpression(tagged) if tagged.tag.span() == span)
}

fn result_dropped(cx: &Ctx<'_, '_>, call: NodeId) -> bool {
    matches!(cx.nodes.parent_kind(call), AstKind::ExpressionStatement(_))
}

fn tested(cx: &Ctx<'_, '_>, node: NodeId) -> bool {
    let span = cx.nodes.kind(node).span();
    match cx.nodes.parent_kind(node) {
        AstKind::UnaryExpression(unary) => matches!(
            unary.operator,
            UnaryOperator::Typeof | UnaryOperator::LogicalNot | UnaryOperator::Void
        ),
        AstKind::BinaryExpression(binary) => matches!(
            binary.operator,
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
        ),
        AstKind::IfStatement(statement) => statement.test.span() == span,
        AstKind::WhileStatement(statement) => statement.test.span() == span,
        AstKind::ConditionalExpression(conditional) => conditional.test.span() == span,
        _ => false,
    }
}

fn static_use(cx: &Ctx<'_, '_>, member: NodeId, key: &str, rule: &Inert) -> bool {
    if is_write_target(cx, member) || is_tag(cx, member) {
        return false;
    }
    match is_callee(cx, member) {
        Some(call) => {
            rule.calls.contains(&key)
                || (rule.statements.contains(&key) && result_dropped(cx, call))
        }
        None => rule.reads.contains(&key),
    }
}

fn element_use(cx: &Ctx<'_, '_>, member: NodeId, key: &Expression<'_>, rule: &Inert) -> bool {
    if !rule.elements || is_callee(cx, member).is_some() || is_tag(cx, member) {
        return false;
    }
    if !is_write_target(cx, member) {
        return true;
    }
    let written_plainly = match cx.nodes.parent_kind(member) {
        AstKind::AssignmentExpression(assign) => assign.operator.is_assign(),
        _ => false,
    };
    written_plainly && matches!(key.without_parentheses(), Expression::NumericLiteral(_))
}

pub fn inert_use(cx: &Ctx<'_, '_>, reference: NodeId, shape: Shape) -> bool {
    let rule = inert(shape);
    let at = cx.nodes.kind(reference).span();
    let member = cx.nodes.parent_id(reference);
    match cx.nodes.parent_kind(reference) {
        AstKind::StaticMemberExpression(it) if it.object.span() == at && !it.optional => {
            static_use(cx, member, it.property.name.as_str(), rule)
        }
        AstKind::ComputedMemberExpression(it) if it.object.span() == at && !it.optional => {
            element_use(cx, member, &it.expression, rule)
        }
        _ => tested(cx, reference),
    }
}
