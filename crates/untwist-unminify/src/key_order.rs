use std::borrow::Cow;

use oxc_ast::ast::*;
use oxc_span::GetSpan;
use rustc_hash::{FxBuildHasher, FxHashMap};
use untwist_core::ast_util::prop::{number_key, prop_name};
use untwist_core::pass::Cx;

const MAX_STEPS_PER_LITERAL: usize = 1 << 18;
const MAX_STEPS_PER_FILE: usize = 1 << 22;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Data,
    Getter,
    Setter,
}

#[derive(Clone, Copy)]
struct Member {
    key: Option<u32>,
    role: Role,
    dynamic: bool,
    copied: bool,
}

pub struct Comparisons {
    steps_left: usize,
}

impl Default for Comparisons {
    fn default() -> Self {
        Self {
            steps_left: MAX_STEPS_PER_FILE,
        }
    }
}

impl Comparisons {
    fn spend(&mut self, steps: usize) -> bool {
        let left = self.steps_left.checked_sub(steps);
        self.steps_left = left.unwrap_or(self.steps_left);
        left.is_some()
    }

    fn spend_on_literal(&mut self, members: usize, candidates: usize) -> bool {
        let steps = members.saturating_mul(candidates);
        steps <= MAX_STEPS_PER_LITERAL && self.spend(steps)
    }
}

struct Keys<'k> {
    named: FxHashMap<Cow<'k, str>, u32>,
    count: u32,
}

impl<'k> Keys<'k> {
    fn for_members(members: usize) -> Self {
        Self {
            named: FxHashMap::with_capacity_and_hasher(members, FxBuildHasher),
            count: 0,
        }
    }

    fn unknown(&mut self) -> Option<u32> {
        self.count += 1;
        Some(self.count)
    }

    fn name(&mut self, name: Cow<'k, str>) -> Option<u32> {
        if is_array_index(&name) {
            return None;
        }
        let next = self.count + 1;
        let key = *self.named.entry(name).or_insert(next);
        self.count = self.count.max(key);
        Some(key)
    }

    fn copied(&mut self) -> Member {
        Member {
            key: self.unknown(),
            role: Role::Data,
            dynamic: true,
            copied: true,
        }
    }

    fn member(&mut self, kind: &'k ObjectPropertyKind<'_>) -> Option<Member> {
        let ObjectPropertyKind::ObjectProperty(property) = kind else {
            return Some(self.copied());
        };
        let key = match prop_name(&property.key) {
            _ if sets_prototype(property) => None,
            Some(name) => self.name(name),
            None if property.computed => self.unknown(),
            None => return None,
        };
        Some(Member {
            key,
            role: Role::of(property.kind),
            dynamic: property.computed,
            copied: false,
        })
    }

    fn definition(&mut self, key: &'k Expression<'_>) -> Member {
        let name = match key.without_parentheses() {
            Expression::StringLiteral(literal) => literal.value.as_str().map(Cow::Borrowed),
            Expression::NumericLiteral(literal) => Some(Cow::Owned(number_key(literal.value))),
            _ => None,
        };
        Member {
            key: match name {
                Some(name) => self.name(name),
                None => self.unknown(),
            },
            role: Role::Data,
            dynamic: true,
            copied: false,
        }
    }

    fn members(&mut self, source: &Source<'k, '_>) -> Option<Vec<Member>> {
        match source {
            Source::Members(members) => members.iter().map(|kind| self.member(kind)).collect(),
            Source::Definitions(keys) => {
                Some(keys.iter().map(|key| self.definition(key)).collect())
            }
            Source::Copied => Some(vec![self.copied()]),
        }
    }
}

impl Role {
    fn of(kind: PropertyKind) -> Self {
        match kind {
            PropertyKind::Init => Role::Data,
            PropertyKind::Get => Role::Getter,
            PropertyKind::Set => Role::Setter,
        }
    }

    fn pairs_with(self, other: Self) -> bool {
        self != other && self != Role::Data && other != Role::Data
    }
}

pub enum Source<'k, 'a> {
    Members(&'k [ObjectPropertyKind<'a>]),
    Definitions(Vec<&'k Expression<'a>>),
    Copied,
}

impl Source<'_, '_> {
    fn starts_with_copy(&self) -> bool {
        match self {
            Source::Members(members) => {
                matches!(members.first(), Some(ObjectPropertyKind::SpreadProperty(_)))
            }
            Source::Definitions(_) => false,
            Source::Copied => true,
        }
    }

    fn len(&self) -> usize {
        match self {
            Source::Members(members) => members.len(),
            Source::Definitions(keys) => keys.len(),
            Source::Copied => 1,
        }
    }
}

pub fn sets_prototype(property: &ObjectProperty<'_>) -> bool {
    property.kind == PropertyKind::Init
        && !property.method
        && !property.shorthand
        && !property.computed
        && property.key.is_specific_static_name("__proto__")
}

fn is_array_index(name: &str) -> bool {
    name.parse::<u32>()
        .is_ok_and(|index| index != u32::MAX && index.to_string() == name)
}

struct V8Order {
    listed: Vec<u32>,
    seen: Vec<bool>,
    later: Vec<Option<Role>>,
    overridden: Vec<bool>,
}

impl V8Order {
    fn over(keys: &Keys<'_>) -> Self {
        let count = keys.count as usize + 1;
        Self {
            listed: Vec::with_capacity(count),
            seen: vec![false; count],
            later: vec![None; count],
            overridden: Vec::new(),
        }
    }

    fn of(&mut self, members: &[Member]) -> &[u32] {
        self.listed.clear();
        self.seen.fill(false);
        self.append(members);
        &self.listed
    }

    fn append(&mut self, members: &[Member]) {
        if !members.first().is_some_and(|member| member.copied) {
            self.list(members);
            return;
        }
        self.mark_overridden(members);
        let cloned_end = members
            .iter()
            .skip(1)
            .position(|member| member.dynamic)
            .map_or(members.len(), |at| at + 1);
        let (cloned, defined) = members.split_at(cloned_end);
        let (copy, stored) = cloned.split_at(1);
        self.list(copy);
        self.list_stored(stored, |role| role == Role::Data);
        self.list_stored(stored, |role| role != Role::Data);
        self.list(defined);
    }

    fn list(&mut self, members: &[Member]) {
        for member in members {
            self.list_key(member.key);
        }
    }

    fn list_stored(&mut self, stored: &[Member], takes: impl Fn(Role) -> bool) {
        for (at, member) in stored.iter().enumerate() {
            if takes(member.role) && !self.overridden[at + 1] {
                self.list_key(member.key);
            }
        }
    }

    fn list_key(&mut self, key: Option<u32>) {
        let Some(key) = key else {
            return;
        };
        if !std::mem::replace(&mut self.seen[key as usize], true) {
            self.listed.push(key);
        }
    }

    fn mark_overridden(&mut self, members: &[Member]) {
        self.later.fill(None);
        self.overridden.clear();
        self.overridden.resize(members.len(), false);
        for (index, member) in members.iter().enumerate().rev() {
            let Some(key) = member.key.filter(|_| !member.dynamic) else {
                continue;
            };
            let later = &mut self.later[key as usize];
            match *later {
                Some(role) if role.pairs_with(member.role) => {}
                Some(role) => {
                    self.overridden[index] = true;
                    if role != Role::Data {
                        *later = Some(member.role);
                    }
                }
                None => *later = Some(member.role),
            }
        }
    }

    fn is_as_written(&mut self, members: &[Member]) -> bool {
        self.seen.fill(false);
        members.iter().all(|member| {
            member.role == Role::Data
                && member
                    .key
                    .is_none_or(|key| !std::mem::replace(&mut self.seen[key as usize], true))
        })
    }

    fn holds_without_brackets(
        &mut self,
        members: &mut [Member],
        index: usize,
        wanted: &[u32],
    ) -> bool {
        members[index].dynamic = false;
        let holds = self.of(members) == wanted;
        members[index].dynamic = !holds;
        holds
    }
}

pub fn brackets_v8_lists_alike_without(
    object: &ObjectExpression<'_>,
    computed: Vec<usize>,
    comparisons: &mut Comparisons,
) -> Vec<usize> {
    let source = Source::Members(&object.properties);
    if !source.starts_with_copy() {
        return computed;
    }
    let mut keys = Keys::for_members(source.len());
    let Some(mut members) = keys.members(&source) else {
        return Vec::new();
    };
    let mut order = V8Order::over(&keys);
    if order.is_as_written(&members) {
        return computed;
    }
    if !comparisons.spend_on_literal(members.len(), computed.len()) {
        return Vec::new();
    }
    let wanted = order.of(&members).to_vec();
    computed
        .into_iter()
        .filter(|&index| order.holds_without_brackets(&mut members, index, &wanted))
        .collect()
}

pub fn brackets_v8_needs_for_the_helper_order(
    sources: &[Source<'_, '_>],
    comparisons: &mut Comparisons,
) -> Option<Vec<usize>> {
    if !sources.iter().any(Source::starts_with_copy) {
        return Some(Vec::new());
    }
    let written = sources.iter().map(Source::len).sum();
    if !comparisons.spend(written) {
        return None;
    }
    let mut keys = Keys::for_members(written);
    let parts = sources
        .iter()
        .map(|source| keys.members(source))
        .collect::<Option<Vec<_>>>()?;
    let mut order = V8Order::over(&keys);
    for part in &parts {
        order.append(part);
    }
    let helper_order = order.listed.clone();
    needed_brackets(parts.concat(), &helper_order, &mut order, comparisons)
}

fn needed_brackets(
    mut members: Vec<Member>,
    helper_order: &[u32],
    order: &mut V8Order,
    comparisons: &mut Comparisons,
) -> Option<Vec<usize>> {
    if order.of(&members) == helper_order {
        return Some(Vec::new());
    }
    let plain: Vec<usize> = members
        .iter()
        .enumerate()
        .filter(|(_, member)| !member.dynamic && member.key.is_some())
        .map(|(index, _)| index)
        .collect();
    if !comparisons.spend_on_literal(members.len(), plain.len()) {
        return None;
    }
    for &index in &plain {
        members[index].dynamic = true;
    }
    if order.of(&members) != helper_order {
        return None;
    }
    Some(
        plain
            .into_iter()
            .rev()
            .filter(|&index| !order.holds_without_brackets(&mut members, index, helper_order))
            .collect(),
    )
}

pub fn add_brackets<'a>(
    members: &mut [ObjectPropertyKind<'a>],
    brackets: &[usize],
    cx: &Cx<'a, '_>,
) {
    for &index in brackets {
        let Some(ObjectPropertyKind::ObjectProperty(property)) = members.get_mut(index) else {
            continue;
        };
        if let PropertyKey::StaticIdentifier(name) = &property.key {
            let (span, name) = (name.span(), name.name);
            property.key = PropertyKey::new_string_literal(span, name, None, cx);
        }
        property.computed = true;
        property.shorthand = false;
    }
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{Expression, Statement};
    use untwist_core::parse::parse_program;

    use super::{brackets_v8_needs_for_the_helper_order, Comparisons, Source};

    fn brackets_beside(chain_key: &str) -> Option<Vec<usize>> {
        let alloc = Allocator::default();
        let source = format!("[{{ a: 1 }}, {chain_key}, {{ a: 3 }}];");
        let parsed = parse_program(&alloc, &source);
        let Some(Statement::ExpressionStatement(statement)) = parsed.program.body.first() else {
            return None;
        };
        let Expression::ArrayExpression(array) = &statement.expression else {
            return None;
        };
        let sources: Vec<Source<'_, '_>> = std::iter::once(Source::Copied)
            .chain(
                array
                    .elements
                    .iter()
                    .filter_map(|element| element.as_expression())
                    .map(|expression| match expression {
                        Expression::ObjectExpression(object) => Source::Members(&object.properties),
                        key => Source::Definitions(vec![key]),
                    }),
            )
            .collect();
        brackets_v8_needs_for_the_helper_order(&sources, &mut Comparisons::default())
    }

    #[test]
    fn a_constant_key_of_a_define_chain_counts_as_that_key() {
        assert_eq!(brackets_beside("\"a\""), Some(Vec::new()));
        assert_eq!(brackets_beside("k"), Some(vec![1]));
    }

    #[test]
    fn an_index_key_of_a_define_chain_does_not_count_for_the_order() {
        assert_eq!(brackets_beside("7"), Some(Vec::new()));
        assert_eq!(brackets_beside("1.5"), Some(vec![1]));
    }
}
