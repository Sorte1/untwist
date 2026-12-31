use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watched {
    Regexp,
    CodeText,
}

#[derive(Default)]
struct Watch {
    is_forbidden: bool,
    is_decoded: bool,
    names: Vec<String>,
}

thread_local! {
    static WATCHES: RefCell<[Watch; 2]> = RefCell::default();
}

fn with_watch<R>(watched: Watched, read: impl FnOnce(&mut Watch) -> R) -> R {
    WATCHES.with_borrow_mut(|watches| {
        let [regexp, code_text] = watches;
        read(match watched {
            Watched::Regexp => regexp,
            Watched::CodeText => code_text,
        })
    })
}

pub(crate) fn note_decoded(watched: Watched, names: &[&str]) {
    with_watch(watched, |watch| {
        watch.is_decoded = true;
        watch
            .names
            .extend(names.iter().map(|name| (*name).to_string()));
    });
}

pub(crate) fn forget_decoded() {
    for watched in [Watched::Regexp, Watched::CodeText] {
        with_watch(watched, |watch| {
            *watch = Watch {
                is_forbidden: watch.is_forbidden,
                ..Watch::default()
            };
        });
    }
}

pub fn is_decoded(watched: Watched) -> bool {
    with_watch(watched, |watch| watch.is_decoded)
}

pub fn is_forbidden(watched: Watched) -> bool {
    with_watch(watched, |watch| watch.is_forbidden)
}

pub(crate) fn decoded_names(watched: Watched) -> Vec<String> {
    with_watch(watched, |watch| watch.names.clone())
}

pub struct Forbidden {
    watched: Watched,
    was: bool,
}

impl Forbidden {
    pub fn enter(watched: Watched) -> Self {
        let was = with_watch(watched, |watch| {
            std::mem::replace(&mut watch.is_forbidden, true)
        });
        Self { watched, was }
    }
}

impl Drop for Forbidden {
    fn drop(&mut self) {
        with_watch(self.watched, |watch| watch.is_forbidden = self.was);
    }
}
