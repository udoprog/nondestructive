//! Where values and keys are written in the text of a document, found by
//! walking its rendering, so that they follow edits.

use core::ops::{ControlFlow, Range};

use alloc::boxed::Box;
use alloc::collections::BTreeSet;

use crate::toml::data::{Data, Id, InlineItem, Item, Raw, TableKind};
use crate::toml::edit::segment_spans;

/// Something written in the text of a document, with where it is written.
enum Mark<'a> {
    /// A value with text of its own.
    Value(Id, Range<usize>),
    /// A top-level line, from its key or header to the end of its value or
    /// header.
    Item(&'a Item, Range<usize>),
    /// A key-value pair of the inline table `owner`, from its key to the end
    /// of its value.
    Inline(Id, &'a InlineItem, Range<usize>),
}

/// Walks the rendering of a document in the same order as
/// [`Data::write_document`], counting bytes instead of writing them.
struct Walk<'a, F> {
    data: &'a Data,
    pos: usize,
    f: F,
}

impl<'a, F, R> Walk<'a, F>
where
    F: FnMut(Mark<'a>) -> ControlFlow<R>,
{
    fn skip(&mut self, s: &str) {
        self.pos = self.pos.saturating_add(s.len());
    }

    fn document(&mut self) -> ControlFlow<R> {
        let data = self.data;

        for item in &data.items {
            match item {
                Item::Table { prefix, header, .. } => {
                    self.skip(prefix);
                    let start = self.pos;
                    self.skip(header);
                    (self.f)(Mark::Item(item, start..self.pos))?;
                }
                Item::KeyValue {
                    prefix,
                    key,
                    eq,
                    value,
                    ..
                } => {
                    self.skip(prefix);
                    let start = self.pos;
                    self.skip(key);
                    self.skip(eq);
                    self.value(*value)?;
                    (self.f)(Mark::Item(item, start..self.pos))?;
                }
            }
        }

        self.skip(&data.suffix);
        ControlFlow::Continue(())
    }

    fn value(&mut self, id: Id) -> ControlFlow<R> {
        let data = self.data;

        let Some(raw) = data.get(id) else {
            return ControlFlow::Continue(());
        };

        let start = self.pos;

        match raw {
            Raw::Table { .. } | Raw::TableArray(..) => return ControlFlow::Continue(()),
            Raw::String { raw, .. }
            | Raw::Integer { raw, .. }
            | Raw::Float { raw, .. }
            | Raw::Datetime { raw, .. } => self.skip(raw),
            Raw::Bool(b) => self.skip(if *b { "true" } else { "false" }),
            Raw::Array { items, trailing } => {
                self.skip("[");

                for item in items {
                    self.skip(&item.prefix);
                    self.value(item.value)?;
                    self.skip(&item.suffix);

                    if item.comma {
                        self.skip(",");
                    }
                }

                self.skip(trailing);
                self.skip("]");
            }
            Raw::InlineTable {
                items, trailing, ..
            } => {
                self.skip("{");

                for item in items {
                    self.skip(&item.prefix);
                    let key = self.pos;
                    self.skip(&item.key);
                    self.skip(&item.eq);
                    self.value(item.value)?;
                    (self.f)(Mark::Inline(id, item, key..self.pos))?;
                    self.skip(&item.suffix);

                    if item.comma {
                        self.skip(",");
                    }
                }

                self.skip(trailing);
                self.skip("}");
            }
        }

        (self.f)(Mark::Value(id, start..self.pos))
    }
}

/// Grow `span` to cover `range`.
fn extend(span: &mut Option<Range<usize>>, range: Range<usize>) {
    *span = Some(match span.take() {
        Some(span) => span.start.min(range.start)..span.end.max(range.end),
        None => range,
    });
}

/// The span of segment `n` of the key or header `text`, written at `at`.
fn segment(text: &str, n: usize, at: usize) -> Option<Range<usize>> {
    let &(start, end) = segment_spans(text).get(n)?;
    Some(at.checked_add(start)?..at.checked_add(end)?)
}

/// Test if `path` is `prefix` followed by `key` and possibly more.
fn has_key(path: &[Box<str>], prefix: &[Box<str>], key: &str) -> bool {
    path.starts_with(prefix) && path.get(prefix.len()).is_some_and(|s| **s == *key)
}

impl Data {
    /// Walk the rendered document, giving the length of its text unless `f`
    /// breaks.
    fn walk<'a, R>(&'a self, f: impl FnMut(Mark<'a>) -> ControlFlow<R>) -> ControlFlow<R, usize> {
        let mut walk = Walk {
            data: self,
            pos: 0,
            f,
        };

        walk.document()?;
        ControlFlow::Continue(walk.pos)
    }

    /// The span of a value, see [`Document::span`].
    ///
    /// [`Document::span`]: crate::toml::Document::span
    pub(crate) fn span(&self, id: Id) -> Option<Range<usize>> {
        match self.get(id)? {
            Raw::Table { kind, .. } => match kind {
                TableKind::Root => {
                    let len = self
                        .walk(|_| ControlFlow::<()>::Continue(()))
                        .continue_value()?;
                    Some(0..len)
                }
                TableKind::Header => self.sections_span(|t| t == id),
                TableKind::Inline { owner } => self.text_span(*owner),
                TableKind::Dotted {
                    section,
                    path,
                    implicit,
                } => {
                    if *implicit {
                        let sub = self.subtree(id);
                        self.sections_span(|t| sub.contains(&t))
                    } else {
                        self.dotted_span(*section, path)
                    }
                }
            },
            Raw::TableArray(rows) => self.sections_span(|t| rows.contains(&t)),
            _ => self.text_span(id),
        }
    }

    /// The span of a value with text of its own.
    fn text_span(&self, id: Id) -> Option<Range<usize>> {
        self.walk(|mark| match mark {
            Mark::Value(v, span) if v == id => ControlFlow::Break(span),
            _ => ControlFlow::Continue(()),
        })
        .break_value()
    }

    /// The span from the first header of the given tables to the end of the
    /// last line of their sections.
    fn sections_span(&self, contains: impl Fn(Id) -> bool) -> Option<Range<usize>> {
        let mut span = None;

        let _ = self.walk(|mark| {
            if let Mark::Item(Item::Table { table, .. } | Item::KeyValue { table, .. }, range) =
                mark
            {
                if contains(*table) {
                    extend(&mut span, range);
                }
            }

            ControlFlow::<()>::Continue(())
        });

        span
    }

    /// The span from the first to the end of the last key-value pair
    /// written as `path.rest` in `section`.
    fn dotted_span(&self, section: Id, path: &[Box<str>]) -> Option<Range<usize>> {
        let owner = match self.kind(section)? {
            TableKind::Inline { owner } => Some(*owner),
            _ => None,
        };

        let inside = |p: &[Box<str>]| p.len() > path.len() && p.starts_with(path);
        let mut span = None;

        let _ = self.walk(|mark| {
            match mark {
                Mark::Item(Item::KeyValue { path, table, .. }, range)
                    if owner.is_none() && *table == section && inside(path) =>
                {
                    extend(&mut span, range);
                }
                Mark::Inline(o, item, range) if Some(o) == owner && inside(&item.path) => {
                    extend(&mut span, range);
                }
                _ => {}
            }

            ControlFlow::<()>::Continue(())
        });

        span
    }

    /// The span of `key` where it is first written for `table`: a segment of
    /// a key, or of the header of a table inside of its value.
    pub(crate) fn key_span(&self, table: Id, key: &str) -> Option<Range<usize>> {
        let value = self.entry(table, key)?;
        let (section, prefix) = self.section_of(table)?;
        let depth = prefix.len();

        let owner = match self.kind(section)? {
            TableKind::Inline { owner } => Some(*owner),
            _ => None,
        };

        let headers = match self.get(value) {
            Some(Raw::Table { .. } | Raw::TableArray(..)) if owner.is_none() => self.subtree(value),
            _ => BTreeSet::new(),
        };

        let header_depth = if headers.is_empty() {
            0
        } else {
            self.path_of(table)?.len()
        };

        self.walk(|mark| {
            let found = match mark {
                Mark::Item(
                    Item::KeyValue {
                        key: text,
                        path,
                        table,
                        ..
                    },
                    range,
                ) if owner.is_none() && *table == section && has_key(path, &prefix, key) => {
                    segment(text, depth, range.start)
                }
                Mark::Item(Item::Table { header, table, .. }, range) if headers.contains(table) => {
                    segment(header, header_depth, range.start)
                }
                Mark::Inline(o, item, range)
                    if Some(o) == owner && has_key(&item.path, &prefix, key) =>
                {
                    segment(&item.key, depth, range.start)
                }
                _ => return ControlFlow::Continue(()),
            };

            ControlFlow::Break(found)
        })
        .break_value()
        .flatten()
    }
}
