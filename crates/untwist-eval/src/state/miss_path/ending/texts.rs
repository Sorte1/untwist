use oxc_span::Span;
use rustc_hash::FxHashSet;

use super::answers::{Answers, Question};
use super::frames::{Call, Frames, Installed, Locals, Write};
use super::values::{Callee, Read, Value};

const NUMBER_STARTS: [&str; 3] = ["NaN", "Infinity", "undefined"];

pub(super) struct Texts<'a> {
    frames: Frames<'a>,
    unit_is_plain: bool,
    keys_are_numbers: bool,
    answers: Answers<'a>,
}

#[derive(Clone, Copy)]
pub(super) struct Names<'s, 'a> {
    texts: &'s Texts<'a>,
    frame: usize,
}

impl Names<'_, '_> {
    pub(super) fn owns(&self, name: &str) -> bool {
        self.texts.frames.all[self.frame].owned.contains(name)
    }

    pub(super) fn is_written_inside(&self, name: &str) -> bool {
        self.texts.frames.all[self.frame].inside.contains(name)
    }

    pub(super) fn is_text(&self, name: &str) -> bool {
        self.texts.always_text(name, self.frame)
    }
}

fn starts_like_a_number(key: &str) -> bool {
    key.starts_with(|first: char| first.is_ascii_digit() || first == '-')
        || NUMBER_STARTS.iter().any(|start| key.starts_with(start))
}

fn reaching<'f, 'a>(frame: &'f Locals<'a>, read: &Read<'a>) -> Option<Vec<&'f Write<'a>>> {
    let is_local = frame.owned.contains(read.name) || frame.params.contains(read.name);
    if !is_local || frame.inside.contains(read.name) {
        return None;
    }
    let writes = frame.writes.get(read.name)?;
    let earlier = |write: &&Write<'a>| write.span.end <= read.at.start;
    let last_settled = writes
        .iter()
        .filter(earlier)
        .filter(|write| write.settled)
        .map(|write| write.span.end)
        .max()
        .unwrap_or(0);
    let reaching = writes
        .iter()
        .filter(|write| write.span.end >= last_settled)
        .filter(|write| read.looped || earlier(write))
        .collect::<Vec<_>>();
    (!reaching.is_empty()).then_some(reaching)
}

impl<'a> Texts<'a> {
    pub(super) fn new(frames: Frames<'a>, unit_is_plain: bool) -> Self {
        let mut texts = Self {
            frames,
            unit_is_plain,
            keys_are_numbers: false,
            answers: Answers::default(),
        };
        texts.keys_are_numbers =
            texts.frames.keyed.iter().all(|(key, frame)| {
                texts.starts_with_a_number(key, *frame, &mut FxHashSet::default())
            });
        texts
    }

    pub(super) fn frame_at(&self, function: Span) -> Option<usize> {
        self.frames.at.get(&function).copied()
    }

    pub(super) fn scope(&self, frame: usize) -> Names<'_, 'a> {
        Names { texts: self, frame }
    }

    fn always_text(&self, name: &str, frame: usize) -> bool {
        let here = &self.frames.all[frame];
        let is_local = here.owned.contains(name) || here.params.contains(name);
        let Some((name, writes)) = here.writes.get_key_value(name) else {
            return false;
        };
        is_local
            && !here.inside.contains(name)
            && self.answers.once(Question::Name(frame, name), || {
                writes.iter().all(|write| self.is_text(&write.value, frame))
            })
    }

    fn is_text(&self, value: &Value<'a>, frame: usize) -> bool {
        self.answers.deeper(|| self.is_text_here(value, frame))
    }

    fn is_text_here(&self, value: &Value<'a>, frame: usize) -> bool {
        match value {
            Value::Text | Value::Appended(_) => true,
            Value::Name(read) => self.always_text(read.name, frame),
            Value::MadeFrom(value) => self.is_text(value, frame),
            Value::Sum(left, right) => self.is_text(right, frame) || self.is_text(left, frame),
            Value::Entry(array, index) => {
                self.is_array(array) && self.is_number(index, frame, &mut FxHashSet::default())
            }
            Value::Returned(callee) => self.returns_a_text(*callee),
            Value::Param(index) => self.answers.once(Question::Param(frame, *index), || {
                self.is_given_texts(frame, *index)
            }),
            Value::Number | Value::Undefined | Value::Other => false,
        }
    }

    fn reaching(&self, frame: usize, read: &Read<'a>) -> Option<Vec<&Write<'a>>> {
        let here = &self.frames.all[frame];
        let writes = here.writes.get(read.name).map_or(0, Vec::len);
        self.answers.spend(writes).then(|| reaching(here, read))?
    }

    fn is_given_texts(&self, frame: usize, index: usize) -> bool {
        let Some(calls) = self.calls_of(frame) else {
            return false;
        };
        calls.iter().all(|call| {
            let Some(value) = call.arguments.get(index) else {
                return false;
            };
            let Value::Name(read) = value else {
                return self.is_text(value, call.frame);
            };
            self.reaching(call.frame, read).is_some_and(|writes| {
                writes
                    .iter()
                    .all(|write| self.is_text(&write.value, call.frame))
            })
        })
    }

    fn returns_a_text(&self, callee: Callee<'a>) -> bool {
        let Some(frame) = self.helper(callee) else {
            return false;
        };
        let here = &self.frames.all[frame];
        here.ends_in_a_return
            && self.answers.once(Question::Returned(frame), || {
                here.returns.iter().all(|value| self.is_text(value, frame))
            })
    }

    fn is_array(&self, name: &str) -> bool {
        self.unit_is_plain
            && self.frames.arrays.contains(name)
            && self.frames.written_once(name)
            && !self.frames.loose.contains(name)
    }

    fn is_number(&self, value: &Value<'a>, frame: usize, asked: &mut FxHashSet<Span>) -> bool {
        self.answers.deeper(|| match value {
            Value::Number => true,
            Value::Sum(left, right) => {
                self.is_number(left, frame, asked) && self.is_number(right, frame, asked)
            }
            Value::Appended(value) => self.is_number(value, frame, asked),
            Value::Name(read) => {
                !asked.insert(read.at)
                    || self.reaching(frame, read).is_some_and(|writes| {
                        writes
                            .iter()
                            .all(|write| self.is_number(&write.value, frame, asked))
                    })
            }
            _ => false,
        })
    }

    fn starts_with_a_number(
        &self,
        value: &Value<'a>,
        frame: usize,
        asked: &mut FxHashSet<Span>,
    ) -> bool {
        self.answers.deeper(|| match value {
            Value::Number | Value::Undefined | Value::Appended(_) => true,
            Value::Sum(left, _) => self.starts_with_a_number(left, frame, asked),
            Value::Name(read) => {
                !asked.insert(read.at)
                    || self.reaching(frame, read).is_some_and(|writes| {
                        writes
                            .iter()
                            .all(|write| self.starts_with_a_number(&write.value, frame, asked))
                    })
            }
            _ => false,
        })
    }

    fn function_named(&self, name: &str) -> Option<Span> {
        if !self.answers.spend(self.frames.functions.len()) {
            return None;
        }
        let mut spans = self
            .frames
            .functions
            .iter()
            .filter(|(known, _)| *known == name)
            .map(|(_, span)| *span);
        let span = spans.next()?;
        let proven = spans.next().is_none()
            && self.frames.written_once(name)
            && !self.frames.loose.contains(name);
        proven.then_some(span)
    }

    fn function_installed(&self, key: &str) -> Option<Span> {
        if !self.answers.spend(self.frames.installed.len()) {
            return None;
        }
        let mut installs = self
            .frames
            .installed
            .iter()
            .filter(|(known, _)| *known == key)
            .map(|(_, installed)| *installed);
        let installed = installs.next()?;
        let proven = installs.next().is_none()
            && self.unit_is_plain
            && !self.frames.is_open
            && !self.frames.loose_keys.contains(key)
            && self.keys_are_numbers
            && !starts_like_a_number(key);
        match installed {
            Installed::Function(span) => proven.then_some(span),
            Installed::Named(name) => self.function_named(name).filter(|_| proven),
            Installed::Other => None,
        }
    }

    fn helper(&self, callee: Callee<'a>) -> Option<usize> {
        let span = match callee {
            Callee::Name(name) => self.function_named(name)?,
            Callee::Key(key) => self.function_installed(key)?,
        };
        let frame = self.frame_at(span)?;
        (!self.frames.all[frame].unusual).then_some(frame)
    }

    fn calls_of(&self, frame: usize) -> Option<Vec<&Call<'a>>> {
        if self.frames.all[frame].unusual || !self.answers.spend(self.frames.calls.len()) {
            return None;
        }
        let is_it = |span: Span| self.frame_at(span) == Some(frame);
        let mut callees = Vec::new();
        for (name, span) in &self.frames.functions {
            if is_it(*span) {
                self.function_named(name)?;
                callees.push(Callee::Name(name));
            }
        }
        for (key, installed) in &self.frames.installed {
            let own = match installed {
                Installed::Function(span) => is_it(*span),
                Installed::Named(name) => callees.contains(&Callee::Name(name)),
                Installed::Other => false,
            };
            if own {
                self.function_installed(key)?;
                callees.push(Callee::Key(key));
            }
        }
        if callees.is_empty() {
            return None;
        }
        let calls = self.frames.calls.iter();
        Some(
            calls
                .filter(|call| callees.contains(&call.callee))
                .collect(),
        )
    }
}
