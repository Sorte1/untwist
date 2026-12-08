use std::rc::Rc;

use oxc_ast::ast::{Expression, Function, Program, Statement};
use oxc_span::GetSpan;
use rustc_hash::FxHashSet;

use crate::bail::Bail;
use crate::budget::Budget;
use crate::env::read_binding;
use crate::heap::HeapLedger;
use crate::interp::Interp;
use crate::object::{self, lookup_property};
use crate::value::{Closure, Eval, FnCode, JsString, NativeId, ObjKind, ObjRef, PropKey, Value};

const FUNCTION_HEAD: &str = "function anonymous(";

const READER_MEMBERS: [&str; 12] = [
    "map", "filter", "forEach", "reduce", "some", "every", "find", "toString", "valueOf", "call",
    "apply", "bind",
];

const CONSTRUCTOR_UNITS: &[u16] = &[
    b'c' as u16,
    b'o' as u16,
    b'n' as u16,
    b's' as u16,
    b't' as u16,
    b'r' as u16,
    b'u' as u16,
    b'c' as u16,
    b't' as u16,
    b'o' as u16,
    b'r' as u16,
];

const LINKED_CONSTRUCTORS: [&str; 3] = ["Object", "Number", "RegExp"];

const REGEXP_AT: usize = 2;

const INTL: &str = "Intl";

const INTL_KEYS: [&str; 5] = [
    "toString",
    "valueOf",
    "constructor",
    "@@toPrimitive",
    "@@toStringTag",
];

const INTL_READERS: [&str; 2] = ["toString", "valueOf"];

const INTL_USE: &str = "a use of Intl other than its text or its constructor";

const OUTSIDE_POOL: &str = "a Function text outside the sink pool";

const CONFINED_NATIVE: &str = "a native that may write, called in the sink region";

const CONFINED_CLOSURE: &str = "a function from outside the sink region, called in it";

const KEYED_CLOSURE: &str = "a function run while an object becomes a property key";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Watch {
    Off,
    Note,
    Confine,
    Fresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinkCallee {
    Function,
    Eval,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinkOutcome {
    Reached {
        callee: SinkCallee,
        texts: Vec<String>,
    },
    Unknown(Vec<String>),
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinkRun {
    pub outcome: SinkOutcome,
    pub bailed: bool,
    pub prefix_clean: bool,
    pub steps: u64,
    pub heap: u64,
}

pub struct SinkScript<'p, 'a> {
    pub program: &'p Program<'a>,
    pub sink: usize,
    pub region: u32,
    pub pool: Vec<(String, &'p Function<'a>)>,
}

pub(crate) struct SinkState<'a> {
    function: Option<ObjRef<'a>>,
    boolean: Option<ObjRef<'a>>,
    eval: Option<ObjRef<'a>>,
    pool: Vec<(String, FnCode<'a>)>,
    unknown: Option<Vec<String>>,
    region: u32,
    readers: FxHashSet<NativeId>,
    old: FxHashSet<usize>,
    dirty: bool,
    keying: bool,
    intl: Option<ObjRef<'a>>,
    intl_readers: FxHashSet<NativeId>,
    date: Option<ObjRef<'a>>,
}

pub fn function_text(texts: &[String]) -> String {
    match texts.split_last() {
        Some((body, params)) => format!("{FUNCTION_HEAD}{}\n) {{\n{body}\n}}", params.join(",")),
        None => format!("{FUNCTION_HEAD}\n) {{\n\n}}"),
    }
}

pub fn run_sink<'a>(script: SinkScript<'a, 'a>, fuel: u64, heap: u64) -> SinkRun {
    let ledger = HeapLedger::new(heap);
    let mut interp = Interp::new_for_decode(script.program.source_text, Budget::new(fuel));
    interp.set_heap(Some(ledger.clone()));
    object::set_tracing(true);
    crate::unmodelled::set_sink_misses(true);
    let (outcome, bailed) = sunk(&mut interp, &script);
    crate::unmodelled::set_sink_misses(false);
    object::set_tracing(false);
    object::take_trace();
    object::take_builtin_roots();
    let prefix_clean = interp.sink.as_ref().is_some_and(|state| !state.dirty);
    let steps = interp.budget.steps_used();
    drop(interp);
    object::reset_root_table();
    SinkRun {
        outcome,
        bailed,
        prefix_clean,
        steps,
        heap: ledger.peak(),
    }
}

fn sunk<'a>(interp: &mut Interp<'a>, script: &SinkScript<'a, 'a>) -> (SinkOutcome, bool) {
    let program = script.program;
    let Some(Statement::ExpressionStatement(last)) = program.body.get(script.sink) else {
        return (SinkOutcome::Refused, false);
    };
    if !program.directives.is_empty() || super::lexical::refuse_program_dead_zones(program).is_err()
    {
        return (SinkOutcome::Refused, false);
    }
    let state = SinkState::new(interp, script);
    interp.sink = Some(Box::new(state));
    let value = run_to_sink(interp, &program.body[..script.sink], &last.expression);
    interp.watch = Watch::Off;
    let unknown = interp.sink.as_mut().and_then(|state| state.unknown.take());
    match (value, unknown) {
        (_, Some(texts)) => (SinkOutcome::Unknown(texts), false),
        (Ok(value), None) => (
            reached(interp, &value).unwrap_or(SinkOutcome::Refused),
            false,
        ),
        (Err(_), None) => (SinkOutcome::Refused, true),
    }
}

fn run_to_sink<'a>(
    interp: &mut Interp<'a>,
    prefix: &'a [Statement<'a>],
    sink: &'a Expression<'a>,
) -> Eval<'a, Value<'a>> {
    let env = interp.global_env();
    interp.hoist(prefix, &env)?;
    let Some(root) = crate::compile::program::root() else {
        return Err(Bail::Unsupported(&"a program root the compiler could not lay out").into());
    };
    mark_old(interp);
    interp.watch = Watch::Note;
    crate::compile::program::run_top_level(interp, (prefix, &root), &env, Value::Undefined)?;
    mark_old(interp);
    interp.watch = Watch::Confine;
    interp.eval_root_expression(sink)
}

fn mark_old(interp: &mut Interp<'_>) {
    let old = interp.realm.live_object_addresses();
    if let Some(state) = interp.sink.as_mut() {
        state.old = old;
    }
}

fn reached<'a>(interp: &Interp<'a>, value: &Value<'a>) -> Option<SinkOutcome> {
    let state = interp.sink.as_ref()?;
    let obj = value.as_object()?;
    let borrowed = obj.borrow();
    let ObjKind::Array(items) = &borrowed.kind else {
        return None;
    };
    let (callee, args) = items.split_first()?;
    let callee = callee.as_object()?;
    let callee = if state
        .function
        .as_ref()
        .is_some_and(|f| Rc::ptr_eq(f, callee))
    {
        SinkCallee::Function
    } else if state.eval.as_ref().is_some_and(|e| Rc::ptr_eq(e, callee)) {
        SinkCallee::Eval
    } else {
        return None;
    };
    let texts = strings(args)?;
    Some(SinkOutcome::Reached { callee, texts })
}

fn strings(values: &[Value<'_>]) -> Option<Vec<String>> {
    values
        .iter()
        .map(|value| match value {
            Value::Str(text) => text.as_string(),
            _ => None,
        })
        .collect()
}

impl<'a> SinkState<'a> {
    fn new(interp: &mut Interp<'a>, script: &SinkScript<'a, 'a>) -> Self {
        let root = interp.global_env();
        let mut global = |name: &'static str| {
            let name = interp.name_of(name);
            read_binding(&root, name, || Bail::unresolved_global(""))
                .ok()
                .and_then(|value| value.as_object().cloned())
        };
        let function = global("Function");
        let eval = global("eval");
        let boolean = global("Boolean");
        let date = global("Date");
        let constructors = LINKED_CONSTRUCTORS.map(|name| global(name).map(Value::Object));
        let regexp = constructors[REGEXP_AT].clone();
        interp.realm.link_sink_constructors(constructors);
        let mut readers = reader_natives(interp);
        readers.extend(regexp_natives(interp, regexp));
        let intl = intl_stand_in(interp);
        let intl_readers = object_natives(interp, &INTL_READERS);
        let pool = script
            .pool
            .iter()
            .map(|(text, function)| (text.clone(), FnCode::Function(function)))
            .collect();
        Self {
            function,
            boolean,
            eval,
            pool,
            unknown: None,
            region: script.region,
            readers,
            old: FxHashSet::default(),
            dirty: false,
            keying: false,
            intl,
            intl_readers,
            date,
        }
    }

    fn is_intl(&self, obj: &ObjRef<'a>) -> bool {
        self.intl.as_ref().is_some_and(|intl| Rc::ptr_eq(intl, obj))
    }

    fn holds_intl(&self, this: &Value<'a>, args: &[Value<'a>]) -> bool {
        std::iter::once(this)
            .chain(args)
            .any(|value| value.as_object().is_some_and(|obj| self.is_intl(obj)))
    }

    fn is_function(&self, obj: &ObjRef<'a>) -> bool {
        self.function.as_ref().is_some_and(|f| Rc::ptr_eq(f, obj))
    }

    fn is_old(&self, obj: &ObjRef<'a>) -> bool {
        self.old.contains(&(Rc::as_ptr(obj) as usize))
    }
}

pub(super) fn reader_natives(interp: &Interp<'_>) -> FxHashSet<NativeId> {
    let protos = [
        interp.realm.array_prototype(),
        interp.realm.object_prototype(),
        interp.realm.function_prototype(),
    ];
    let mut ids = FxHashSet::default();
    for proto in protos.iter().flatten() {
        for name in READER_MEMBERS {
            let key = PropKey::Name(JsString::from_str(name));
            let Ok(Some(member)) = lookup_property(proto, &key) else {
                continue;
            };
            if let Some(id) = native_id(&member) {
                ids.insert(id);
            }
        }
    }
    ids
}

fn intl_stand_in<'a>(interp: &mut Interp<'a>) -> Option<ObjRef<'a>> {
    let proto = interp.realm.object_prototype();
    let intl = interp.realm.new_object(ObjKind::Plain(0), proto);
    let obj = intl.as_object()?.clone();
    interp.realm.add_hostile(obj.clone(), INTL);
    let name = interp.names.intern(INTL);
    crate::env::declare(&interp.global_env(), name, intl);
    Some(obj)
}

fn is_intl_key(key: &PropKey) -> bool {
    let PropKey::Name(name) = key else {
        return false;
    };
    name.as_string()
        .is_some_and(|text| INTL_KEYS.contains(&text.as_str()))
}

fn object_natives(interp: &Interp<'_>, names: &[&str]) -> FxHashSet<NativeId> {
    let Some(proto) = interp.realm.object_prototype() else {
        return FxHashSet::default();
    };
    names
        .iter()
        .filter_map(|name| {
            let key = PropKey::Name(JsString::from_str(name));
            lookup_property(&proto, &key).ok().flatten()
        })
        .filter_map(|member| native_id(&member))
        .collect()
}

fn regexp_natives<'a>(interp: &Interp<'a>, constructor: Option<Value<'a>>) -> Vec<NativeId> {
    let key = PropKey::Name(JsString::from_str("toString"));
    let text = interp
        .realm
        .regexp_prototype()
        .and_then(|proto| lookup_property(&proto, &key).ok().flatten());
    [constructor, text]
        .iter()
        .flatten()
        .filter_map(native_id)
        .collect()
}

fn native_id(value: &Value<'_>) -> Option<NativeId> {
    match value.as_object()?.borrow().kind {
        ObjKind::Native(id, _) => Some(id),
        _ => None,
    }
}

impl<'a> Interp<'a> {
    pub(crate) fn sink_boolean_member(&self, key: &PropKey) -> Option<Value<'a>> {
        let state = self.sink.as_ref()?;
        let PropKey::Name(name) = key else {
            return None;
        };
        if name.units() != CONSTRUCTOR_UNITS {
            return None;
        }
        state.boolean.clone().map(Value::Object)
    }

    pub(crate) fn sink_reads_hostile(&self, obj: &ObjRef<'a>, key: &PropKey) -> bool {
        let Some(state) = self.sink.as_ref() else {
            return false;
        };
        if state.is_intl(obj) {
            return is_intl_key(key);
        }
        matches!(obj.borrow().kind, ObjKind::Native(_, _))
    }

    pub(crate) fn sink_date(&self, value: &Value<'a>) -> bool {
        let Some(date) = self.sink.as_ref().and_then(|state| state.date.as_ref()) else {
            return false;
        };
        value.as_object().is_some_and(|obj| Rc::ptr_eq(date, obj))
    }

    pub(crate) fn sink_tag(&self, obj: &ObjRef<'a>) -> Option<&'static str> {
        self.sink
            .as_ref()
            .is_some_and(|state| state.is_intl(obj))
            .then_some(INTL)
    }

    pub(crate) fn sink_constructs(&self, obj: &ObjRef<'a>) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|state| state.is_function(obj))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn sink_function(&mut self, args: &[Value<'a>]) -> Eval<'a, Value<'a>> {
        let Some(texts) = strings(args) else {
            return Err(Bail::Unsupported(&OUTSIDE_POOL).into());
        };
        let text = function_text(&texts);
        let Some(state) = self.sink.as_mut() else {
            return Err(Bail::Unsupported(&OUTSIDE_POOL).into());
        };
        let Some(code) = state
            .pool
            .iter()
            .find_map(|(known, code)| (*known == text).then_some(*code))
        else {
            state.unknown = Some(texts);
            return Err(Bail::Unsupported(&OUTSIDE_POOL).into());
        };
        let env = self.global_env();
        let strict = std::mem::replace(&mut self.strict, false);
        let closure = self.make_closure(code, &env);
        self.strict = strict;
        Ok(closure)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn watched_native(
        &mut self,
        id: NativeId,
        this: &Value<'a>,
        args: &[Value<'a>],
    ) -> Eval<'a, ()> {
        if self.watch == Watch::Fresh {
            return self.fresh_native(id, this, args);
        }
        let Some(state) = self.sink.as_ref() else {
            return Err(Bail::Unsupported(&CONFINED_NATIVE).into());
        };
        if state.holds_intl(this, args) && !state.intl_readers.contains(&id) {
            return Err(Bail::Unsupported(&INTL_USE).into());
        }
        let fresh = this.as_object().is_some_and(|obj| !state.is_old(obj));
        let admitted = self.realm.is_pure_native(id)
            || state.readers.contains(&id)
            || self.realm.is_locally_pure_native(id) && fresh;
        self.watched(admitted, &CONFINED_NATIVE)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn watched_closure(&mut self, closure: &Closure<'a>) -> Eval<'a, ()> {
        if self.watch == Watch::Fresh {
            return Ok(());
        }
        let start = match closure.code {
            FnCode::Function(function) => function.span().start,
            FnCode::Arrow(arrow) => arrow.span().start,
        };
        let (inside, keying) = self.sink.as_ref().map_or((false, false), |state| {
            (start >= state.region, state.keying)
        });
        if keying {
            return Err(Bail::Unsupported(&KEYED_CLOSURE).into());
        }
        self.watched(inside, &CONFINED_CLOSURE)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn sink_key(&mut self, value: &Value<'a>) -> Eval<'a, PropKey> {
        let set = |interp: &mut Self, on: bool| {
            if let Some(state) = interp.sink.as_mut() {
                state.keying = on;
            }
        };
        set(self, true);
        let key = crate::ops::to_property_key(value, self);
        set(self, false);
        key
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn watched_write(&mut self, obj: &ObjRef<'a>) {
        let old = self.sink.as_ref().is_some_and(|state| state.is_old(obj));
        if old {
            self.mark_dirty();
        }
    }

    fn watched(&mut self, admitted: bool, why: &'static &'static str) -> Eval<'a, ()> {
        match (admitted, self.watch) {
            (true, _) | (_, Watch::Off) => Ok(()),
            (false, Watch::Note) => {
                self.mark_dirty();
                Ok(())
            }
            (false, Watch::Confine | Watch::Fresh) => Err(Bail::Unsupported(why).into()),
        }
    }

    fn mark_dirty(&mut self) {
        if let Some(state) = self.sink.as_mut() {
            state.dirty = true;
        }
    }
}
