use super::identify::Size;

mod array;
mod bare;
mod class;
mod destructure;
#[cfg(feature = "test-hooks")]
mod fired;
mod generator;
mod matrix;
mod object;

#[cfg(feature = "test-hooks")]
pub use fired::{note, take, Shape};

pub use bare::HASHES as BARE_HASHES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    ToConsumableArray,
    ArrayWithoutHoles,
    IterableToArray,
    UnsupportedIterableToArray,
    NonIterableSpread,
    ArrayLikeToArray,
    SpreadArray,
    Read,
    Assign,
    ObjectSpread2,
    ObjectSpreadEach,
    ObjectSpreadProps,
    OwnKeys,
    DefineProperty,
    DefinePropertyPlain,
    ToPropertyKey,
    ToPrimitive,
    Typeof,
    SpreadValues,
    SpreadProps,
    DefNormalProp,
    SlicedToArray,
    ArrayWithHoles,
    IterableToArrayLimit,
    NonIterableRest,
    ObjectWithoutProperties,
    ObjectWithoutPropertiesLoose,
    Rest,
    ObjRest,
    ClassCallCheck,
    CreateClass,
    CreateClassOpen,
    DefineProperties,
    DefinePropertiesPlain,
    Inherits,
    InheritsOpen,
    SetPrototypeOf,
    GetPrototypeOf,
    CallSuper,
    PossibleConstructorReturn,
    AssertThisInitialized,
    IsNativeReflectConstruct,
    PublicField,
    Extends,
    Generator,
    Values,
    Awaiter,
    Async,
    ForOfIterator,
    ForOfIteratorLoose,
    Regenerator,
    RegeneratorDefine,
    RegeneratorValues,
    RegeneratorRuntime,
    SuperPropGet,
    Get,
    SuperPropBase,
    AsyncToGenerator,
    AsyncGeneratorStep,
    Alias(Alias),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Alias {
    DefineProperty,
    DefineProperties,
    GetOwnPropertyDescriptors,
    GetOwnPropertySymbols,
    HasOwnProperty,
    PropertyIsEnumerable,
}

pub const ALIASES: [(&str, Alias); 6] = [
    ("defineProperty", Alias::DefineProperty),
    ("defineProperties", Alias::DefineProperties),
    (
        "getOwnPropertyDescriptors",
        Alias::GetOwnPropertyDescriptors,
    ),
    ("getOwnPropertySymbols", Alias::GetOwnPropertySymbols),
    ("hasOwnProperty", Alias::HasOwnProperty),
    ("propertyIsEnumerable", Alias::PropertyIsEnumerable),
];

#[derive(Clone, Copy, Debug)]
pub struct Variant {
    pub kind: Kind,
    pub hash: u128,
    pub params: u8,
    pub statements: u8,
    pub lead: u8,
    pub focus: u8,
    pub external: &'static [Kind],
    pub fixture: &'static str,
    pub cap: u32,
}

pub const FAMILIES: [&[Variant]; 6] = [
    array::VARIANTS,
    object::VARIANTS,
    destructure::VARIANTS,
    class::VARIANTS,
    generator::VARIANTS,
    matrix::VARIANTS,
];

pub fn variants() -> impl Iterator<Item = &'static Variant> {
    FAMILIES.iter().flat_map(|family| family.iter())
}

pub const TOKEN_CAP: u32 = 176;

fn sized(variant: &Variant, size: Size) -> bool {
    variant.params == size.params
        && variant.statements == size.statements
        && variant.lead == size.lead
        && variant.focus == size.focus
}

const MASKED_PARAMS: usize = 8;

const fn size_masks() -> [u64; MASKED_PARAMS] {
    let mut masks = [0u64; MASKED_PARAMS];
    let mut family = 0;
    while family < FAMILIES.len() {
        let variants = FAMILIES[family];
        let mut at = 0;
        while at < variants.len() {
            let variant = &variants[at];
            if (variant.params as usize) < MASKED_PARAMS && variant.statements < 64 {
                masks[variant.params as usize] |= 1 << variant.statements;
            }
            at += 1;
        }
        family += 1;
    }
    masks
}

const SIZE_MASKS: [u64; MASKED_PARAMS] = size_masks();

const fn packed(params: u8, statements: u8, lead: u8, focus: u8) -> u32 {
    u32::from_le_bytes([params, statements, lead, focus])
}

const fn variant_count() -> usize {
    let mut count = 0;
    let mut family = 0;
    while family < FAMILIES.len() {
        count += FAMILIES[family].len();
        family += 1;
    }
    count
}

static SIZE_CAPS: [(u32, u32); variant_count()] = size_caps();

const fn size_caps() -> [(u32, u32); variant_count()] {
    let mut caps = [(0, 0); variant_count()];
    let mut filled = 0;
    let mut family = 0;
    while family < FAMILIES.len() {
        let mut at = 0;
        while at < FAMILIES[family].len() {
            let it = &FAMILIES[family][at];
            caps[filled] = (packed(it.params, it.statements, it.lead, it.focus), it.cap);
            filled += 1;
            at += 1;
        }
        family += 1;
    }
    caps
}

pub fn sized_cap(size: Size) -> Option<u32> {
    let sized_like_one = size.statements < 64
        && SIZE_MASKS
            .get(usize::from(size.params))
            .is_some_and(|mask| mask & (1 << size.statements) != 0);
    if !sized_like_one {
        return None;
    }
    let wanted = packed(size.params, size.statements, size.lead, size.focus);
    SIZE_CAPS
        .iter()
        .filter(|(size, _)| *size == wanted)
        .map(|(_, cap)| *cap)
        .max()
}

static BY_HASH: [(u128, u8, u8); variant_count()] = by_hash();

const fn by_hash() -> [(u128, u8, u8); variant_count()] {
    let mut sorted = [(0, 0, 0); variant_count()];
    let mut filled = 0;
    let mut family = 0;
    while family < FAMILIES.len() {
        let mut at = 0;
        while at < FAMILIES[family].len() {
            let row = (FAMILIES[family][at].hash, family as u8, at as u8);
            let mut place = filled;
            while place > 0 && sorted[place - 1].0 > row.0 {
                sorted[place] = sorted[place - 1];
                place -= 1;
            }
            sorted[place] = row;
            filled += 1;
            at += 1;
        }
        family += 1;
    }
    sorted
}

pub fn known(hash: u128, size: Size) -> Option<&'static Variant> {
    let first = BY_HASH.partition_point(|(known, _, _)| *known < hash);
    BY_HASH
        .iter()
        .skip(first)
        .take_while(|(known, _, _)| *known == hash)
        .filter_map(|(_, family, at)| FAMILIES.get(usize::from(*family))?.get(usize::from(*at)))
        .find(|variant| sized(variant, size))
}

pub fn known_bare(hash: u128, size: Size, named: Option<&str>) -> Option<&'static Variant> {
    let first = bare::HASHES.partition_point(|(bare, _, _)| *bare < hash);
    let (bare, shared, name) = bare::HASHES.get(first)?;
    let wanted = *bare == hash && named.is_none_or(|named| named == *name);
    wanted.then(|| known(*shared, size)).flatten()
}

pub const HELPER_NAMES: [(&str, Kind); 75] = [
    ("_toConsumableArray", Kind::ToConsumableArray),
    ("_to_consumable_array", Kind::ToConsumableArray),
    ("_arrayWithoutHoles", Kind::ArrayWithoutHoles),
    ("_array_without_holes", Kind::ArrayWithoutHoles),
    ("_iterableToArray", Kind::IterableToArray),
    ("_iterable_to_array", Kind::IterableToArray),
    (
        "_unsupportedIterableToArray",
        Kind::UnsupportedIterableToArray,
    ),
    (
        "_unsupported_iterable_to_array",
        Kind::UnsupportedIterableToArray,
    ),
    ("_arrayLikeToArray", Kind::ArrayLikeToArray),
    ("_array_like_to_array", Kind::ArrayLikeToArray),
    ("__spreadArray", Kind::SpreadArray),
    ("__read", Kind::Read),
    ("__assign", Kind::Assign),
    ("_objectSpread2", Kind::ObjectSpread2),
    ("_objectSpread", Kind::ObjectSpread2),
    ("_object_spread", Kind::ObjectSpreadEach),
    ("_object_spread_props", Kind::ObjectSpreadProps),
    ("_defineProperty", Kind::DefineProperty),
    ("_define_property", Kind::DefinePropertyPlain),
    ("__spreadValues", Kind::SpreadValues),
    ("__spreadProps", Kind::SpreadProps),
    ("__defNormalProp", Kind::DefNormalProp),
    ("_slicedToArray", Kind::SlicedToArray),
    ("_sliced_to_array", Kind::SlicedToArray),
    ("_arrayWithHoles", Kind::ArrayWithHoles),
    ("_array_with_holes", Kind::ArrayWithHoles),
    ("_iterableToArrayLimit", Kind::IterableToArrayLimit),
    ("_iterable_to_array_limit", Kind::IterableToArrayLimit),
    ("_nonIterableRest", Kind::NonIterableRest),
    ("_non_iterable_rest", Kind::NonIterableRest),
    ("_objectWithoutProperties", Kind::ObjectWithoutProperties),
    ("_object_without_properties", Kind::ObjectWithoutProperties),
    (
        "_objectWithoutPropertiesLoose",
        Kind::ObjectWithoutPropertiesLoose,
    ),
    (
        "_object_without_properties_loose",
        Kind::ObjectWithoutPropertiesLoose,
    ),
    ("__rest", Kind::Rest),
    ("__objRest", Kind::ObjRest),
    ("_classCallCheck", Kind::ClassCallCheck),
    ("_class_call_check", Kind::ClassCallCheck),
    ("_createClass", Kind::CreateClass),
    ("_create_class", Kind::CreateClassOpen),
    ("_defineProperties", Kind::DefineProperties),
    ("_inherits", Kind::Inherits),
    ("_setPrototypeOf", Kind::SetPrototypeOf),
    ("_set_prototype_of", Kind::SetPrototypeOf),
    ("_getPrototypeOf", Kind::GetPrototypeOf),
    ("_get_prototype_of", Kind::GetPrototypeOf),
    ("_callSuper", Kind::CallSuper),
    ("_call_super", Kind::CallSuper),
    (
        "_possibleConstructorReturn",
        Kind::PossibleConstructorReturn,
    ),
    (
        "_possible_constructor_return",
        Kind::PossibleConstructorReturn,
    ),
    ("_assertThisInitialized", Kind::AssertThisInitialized),
    ("_assert_this_initialized", Kind::AssertThisInitialized),
    ("_isNativeReflectConstruct", Kind::IsNativeReflectConstruct),
    (
        "_is_native_reflect_construct",
        Kind::IsNativeReflectConstruct,
    ),
    ("__publicField", Kind::PublicField),
    ("__extends", Kind::Extends),
    ("__generator", Kind::Generator),
    ("_ts_generator", Kind::Generator),
    ("__values", Kind::Values),
    ("_ts_values", Kind::Values),
    ("__awaiter", Kind::Awaiter),
    ("__async", Kind::Async),
    ("_createForOfIteratorHelper", Kind::ForOfIterator),
    ("_create_for_of_iterator_helper", Kind::ForOfIterator),
    ("_createForOfIteratorHelperLoose", Kind::ForOfIteratorLoose),
    (
        "_create_for_of_iterator_helper_loose",
        Kind::ForOfIteratorLoose,
    ),
    ("_regenerator", Kind::Regenerator),
    ("_regeneratorDefine2", Kind::RegeneratorDefine),
    ("_regeneratorValues", Kind::RegeneratorValues),
    ("_regeneratorRuntime", Kind::RegeneratorRuntime),
    ("_superPropGet", Kind::SuperPropGet),
    ("_get", Kind::Get),
    ("_superPropBase", Kind::SuperPropBase),
    ("_asyncToGenerator", Kind::AsyncToGenerator),
    ("asyncGeneratorStep", Kind::AsyncGeneratorStep),
];

pub fn is_consumer(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ToConsumableArray
            | Kind::SpreadArray
            | Kind::Assign
            | Kind::ObjectSpread2
            | Kind::ObjectSpreadEach
            | Kind::ObjectSpreadProps
            | Kind::SpreadValues
            | Kind::SpreadProps
    )
}

pub fn is_destructurer(kind: Kind) -> bool {
    matches!(kind, Kind::SlicedToArray | Kind::Read)
}

pub fn is_class_trigger(kind: Kind) -> bool {
    matches!(kind, Kind::CreateClass | Kind::CreateClassOpen)
}

pub fn is_field_definer(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::DefineProperty | Kind::DefinePropertyPlain | Kind::PublicField
    )
}

pub fn is_machine_runtime(kind: Kind) -> bool {
    matches!(kind, Kind::Generator)
}

pub fn is_async_runner(kind: Kind) -> bool {
    matches!(kind, Kind::Awaiter | Kind::Async | Kind::AsyncToGenerator)
}

pub fn is_iterator_helper(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ForOfIterator | Kind::ForOfIteratorLoose | Kind::Values
    )
}

pub fn is_regenerator(kind: Kind) -> bool {
    matches!(kind, Kind::Regenerator | Kind::RegeneratorRuntime)
}

pub fn is_object_rest(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ObjectWithoutProperties | Kind::Rest | Kind::ObjRest
    )
}

pub fn named_kind(name: &str) -> Option<Kind> {
    HELPER_NAMES
        .iter()
        .find(|(helper, _)| *helper == name)
        .map(|(_, kind)| *kind)
}

#[inline]
pub fn fire(pass: &'static str, shape: &'static str) {
    #[cfg(feature = "test-hooks")]
    fired::note(pass, shape);
    #[cfg(not(feature = "test-hooks"))]
    let _ = (pass, shape);
}
