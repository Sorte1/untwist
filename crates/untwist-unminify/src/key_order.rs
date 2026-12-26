use std::borrow::Cow;

use oxc_ast::ast::*;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::prop::prop_name;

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
    Unknown,
    Nothing,
}

#[derive(Clone)]
struct Member<'k> {
    listed: Listed<'k>,
    role: Role,
    dynamic: bool,
}

#[derive(PartialEq, Eq)]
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

fn sets_prototype(property: &ObjectProperty<'_>) -> bool {
    property.kind == PropertyKind::Init
        && !property.method
        && !property.shorthand
        && !property.computed
        && property.key.is_specific_static_name("__proto__")
}

fn member<'k>(kind: &'k ObjectPropertyKind<'_>) -> Option<Member<'k>> {
    let ObjectPropertyKind::ObjectProperty(property) = kind else {
        return Some(Member {
            listed: Listed::Unknown,
            role: Role::Data,
            dynamic: true,
        });
    };
    let listed = match prop_name(&property.key) {
        _ if sets_prototype(property) => Listed::Nothing,
        Some(name) => Listed::Name(name),
        None if property.computed => Listed::Unknown,
        None => return None,
    };
    Some(Member {
        listed,
        role: Role::of(property.kind),
        dynamic: property.computed,
    })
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

fn v8_listed_order<'m>(members: &'m [Member<'_>]) -> Vec<Entry<'m>> {
    let mut seen = FxHashSet::default();
    v8_definition_order(members)
        .into_iter()
        .filter_map(|index| match &members[index].listed {
            Listed::Name(name) => seen
                .insert(name.as_ref())
                .then(|| Entry::Name(name.as_ref())),
            Listed::Unknown => Some(Entry::Unknown(index)),
            Listed::Nothing => None,
        })
        .collect()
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
        .map(member)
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
