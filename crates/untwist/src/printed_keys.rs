use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use untwist_core::visible::Respelling;
use untwist_rename::library::audit;
use untwist_rename::library::collection::ProgramKeys;
use untwist_rename::library::registry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintedKeys {
    keys: ProgramKeys,
    pairs: bool,
    text: Option<String>,
}

impl PrintedKeys {
    pub(crate) fn of_printed<'a>(alloc: &'a Allocator, program: &mut Program<'a>) -> Option<Self> {
        untwist_core::reflow::unplace_names(program);
        if !untwist_core::ast_util::as_reparsed::read_as_reparsed(alloc, program) {
            return None;
        }
        untwist_core::source_map::nest_spans(program);
        let scoping = untwist_core::semantic::scoping_seen_by_every_observer(program);
        Some(Self {
            keys: untwist_rename::library::printed_program_keys(program, &scoping)?,
            pairs: registry::wants_pairs(),
            text: None,
        })
    }

    pub(crate) fn printed_as(self, text: &str) -> Self {
        Self {
            text: Some(text.to_string()),
            ..self
        }
    }

    pub fn for_text(&self, text: &str) -> Option<&ProgramKeys> {
        let printed = self.text.as_deref()?;
        let same = text == printed || text.strip_suffix('\n') == Some(printed);
        (same && self.pairs == registry::wants_pairs()).then_some(&self.keys)
    }

    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn of_text_for_tests(keys_from: &str, text: &str) -> Self {
        Self {
            keys: keys_for(keys_from),
            pairs: registry::wants_pairs(),
            text: Some(text.to_string()),
        }
    }
}

pub fn keys_for(text: &str) -> ProgramKeys {
    let alloc = Allocator::default();
    let parsed = untwist_core::parse::parse_program(&alloc, text);
    match untwist_core::parse::has_error(&parsed.diagnostics) {
        true => ProgramKeys::default(),
        false => {
            let sem = untwist_core::semantic::build_scoping(&parsed.program);
            untwist_rename::library::program_keys(&parsed.program, &sem.scoping)
        }
    }
}

pub fn wanted_printed(text: &str, printed: Option<&PrintedKeys>) -> Vec<String> {
    let Some(keys) = printed.and_then(|printed| printed.for_text(text)) else {
        return registry::wanted(text, &keys_for(text));
    };
    if audit::auditing_keys() {
        audit::check_printed_keys(keys_for(text) == *keys);
    }
    registry::wanted(text, keys)
}

pub(crate) fn respelled_alike(respelling: Respelling, raws: bool) -> bool {
    match respelling {
        Respelling::Plain => true,
        Respelling::Text => !raws,
        Respelling::Parse => false,
    }
}
