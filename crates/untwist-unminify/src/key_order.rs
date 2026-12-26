use std::borrow::Cow;

use oxc_ast::ast::*;
use oxc_span::GetSpan;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::prop::{number_key, prop_name};
use untwist_core::pass::Cx;

const MAX_COMPARED_MEMBERS: usize = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Data,
    Getter,
    Setter,
}

#[derive(Clone, PartialEq, Eq)]
enum Listed<'k> {
    Name(Cow<'k, str>),
    Unknown(usize),
    Nothing,
}

#[derive(Clone)]
struct Member<'k> {
    listed: Listed<'k>,
    role: Role,
    dynamic: bool,
    copied: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Entry<'m> {
    Name(&'m str),
    Unknown(usize),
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
}

pub fn sets_prototype(property: &ObjectProperty<'_>) -> bool {
    property.kind == PropertyKind::Init
        && !property.method
        && !property.shorthand
        && !property.computed
        && property.key.is_specific_static_name("__proto__")
}

fn copied<'k>(at: usize) -> Member<'k> {
    Member {
        listed: Listed::Unknown(at),
        role: Role::Data,
        dynamic: true,
        copied: true,
    }
}

fn member<'k>(kind: &'k ObjectPropertyKind<'_>, at: usize) -> Option<Member<'k>> {
    let ObjectPropertyKind::ObjectProperty(property) = kind else {
        return Some(copied(at));
    };
    let listed = match prop_name(&property.key) {
        _ if sets_prototype(property) => Listed::Nothing,
        Some(name) => Listed::Name(name),
        None if property.computed => Listed::Unknown(at),
        None => return None,
    };
    Some(Member {
        listed,
        role: Role::of(property.kind),
        dynamic: property.computed,
        copied: false,
    })
}

fn definition<'k>(key: &'k Expression<'_>, at: usize) -> Member<'k> {
    let name = match key.without_parentheses() {
        Expression::StringLiteral(literal) => literal.value.as_str().map(Cow::Borrowed),
        Expression::NumericLiteral(literal) => Some(Cow::Owned(number_key(literal.value))),
        _ => None,
    };
    Member {
        listed: name.map_or(Listed::Unknown(at), Listed::Name),
        role: Role::Data,
        dynamic: true,
        copied: false,
    }
}

fn members_of<'k>(source: &Source<'k, '_>, from: usize) -> Option<Vec<Member<'k>>> {
    match source {
        Source::Members(members) => members
            .iter()
            .zip(from..)
            .map(|(kind, at)| member(kind, at))
            .collect(),
        Source::Definitions(keys) => Some(
            keys.iter()
                .zip(from..)
                .map(|(key, at)| definition(key, at))
                .collect(),
        ),
        Source::Copied => Some(vec![copied(from)]),
    }
}

fn overridden(members: &[Member<'_>]) -> Vec<bool> {
    let mut later: FxHashMap<&str, Role> = FxHashMap::default();
    let mut overridden = vec![false; members.len()];
    for (index, member) in members.iter().enumerate().rev() {
        let Listed::Name(name) = &member.listed else {
            continue;
        };
        if member.dynamic {
            continue;
        }
        match later.get(name.as_ref()).copied() {
            Some(role) if role.pairs_with(member.role) => continue,
            Some(role) => {
                overridden[index] = true;
                if role == Role::Data {
                    continue;
                }
            }
            None => {}
        }
        later.insert(name, member.role);
    }
    overridden
}

fn v8_definition_order(members: &[Member<'_>]) -> Vec<usize> {
    if !members.first().is_some_and(|member| member.copied) {
        return (0..members.len()).collect();
    }
    let overridden = overridden(members);
    let cloned_end = (1..members.len())
        .find(|&index| members[index].dynamic)
        .unwrap_or(members.len());
    let stored = |data: bool| {
        let (members, overridden) = (&members, &overridden);
        (1..cloned_end)
            .filter(move |&index| !overridden[index] && (members[index].role == Role::Data) == data)
    };
    std::iter::once(0)
        .chain(stored(true))
        .chain(stored(false))
        .chain(cloned_end..members.len())
        .collect()
}

fn is_array_index(name: &str) -> bool {
    name.parse::<u32>()
        .is_ok_and(|index| index != u32::MAX && index.to_string() == name)
}

fn v8_listed_order<'m>(members: &'m [Member<'_>]) -> Vec<Entry<'m>> {
    first_seen(
        v8_definition_order(members)
            .into_iter()
            .filter_map(|index| match &members[index].listed {
                Listed::Name(name) if is_array_index(name) => None,
                Listed::Name(name) => Some(Entry::Name(name.as_ref())),
                Listed::Unknown(at) => Some(Entry::Unknown(*at)),
                Listed::Nothing => None,
            }),
    )
}

fn first_seen<'m>(entries: impl Iterator<Item = Entry<'m>>) -> Vec<Entry<'m>> {
    let mut seen = FxHashSet::default();
    entries.filter(|entry| seen.insert(*entry)).collect()
}

fn lists_as_written(members: &[Member<'_>]) -> bool {
    let mut seen = FxHashSet::default();
    members.iter().all(|member| {
        member.role == Role::Data
            && match &member.listed {
                Listed::Name(name) => seen.insert(name.as_ref()),
                _ => true,
            }
    })
}

fn with_plain_key<'k>(members: &[Member<'k>], index: usize) -> Vec<Member<'k>> {
    let mut bare = members.to_vec();
    bare[index].dynamic = false;
    bare
}

fn removes_brackets(members: &mut [Member<'_>], index: usize) -> bool {
    let bare = with_plain_key(members, index);
    let keeps_order = v8_listed_order(&bare) == v8_listed_order(members);
    members[index].dynamic = !keeps_order;
    keeps_order
}

pub fn brackets_v8_lists_alike_without(
    object: &ObjectExpression<'_>,
    computed: Vec<usize>,
) -> Vec<usize> {
    if !matches!(
        object.properties.first(),
        Some(ObjectPropertyKind::SpreadProperty(_))
    ) {
        return computed;
    }
    let Some(mut members) = object
        .properties
        .iter()
        .enumerate()
        .map(|(at, kind)| member(kind, at))
        .collect::<Option<Vec<_>>>()
    else {
        return Vec::new();
    };
    if lists_as_written(&members) {
        return computed;
    }
    if members.len().saturating_mul(computed.len()) > MAX_COMPARED_MEMBERS {
        return Vec::new();
    }
    computed
        .into_iter()
        .filter(|&index| removes_brackets(&mut members, index))
        .collect()
}

pub fn brackets_v8_needs_for_the_helper_order(sources: &[Source<'_, '_>]) -> Option<Vec<usize>> {
    if !sources.iter().any(Source::starts_with_copy) {
        return Some(Vec::new());
    }
    let mut from = 0;
    let mut parts = Vec::with_capacity(sources.len());
    for source in sources {
        let part = members_of(source, from)?;
        from += part.len();
        parts.push(part);
    }
    let helper_order = first_seen(parts.iter().flat_map(|part| v8_listed_order(part)));
    needed_brackets(parts.concat(), &helper_order)
}

fn needed_brackets(mut members: Vec<Member<'_>>, helper_order: &[Entry<'_>]) -> Option<Vec<usize>> {
    if v8_listed_order(&members) == helper_order {
        return Some(Vec::new());
    }
    let plain: Vec<usize> = members
        .iter()
        .enumerate()
        .filter(|(_, member)| !member.dynamic && matches!(member.listed, Listed::Name(_)))
        .map(|(index, _)| index)
        .collect();
    if members.len().saturating_mul(plain.len()) > MAX_COMPARED_MEMBERS {
        return None;
    }
    for &index in &plain {
        members[index].dynamic = true;
    }
    if v8_listed_order(&members) != helper_order {
        return None;
    }
    Some(
        plain
            .into_iter()
            .rev()
            .filter(|&index| !removes_brackets(&mut members, index))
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
