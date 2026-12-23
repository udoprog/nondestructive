//! The body of a table as text: the lines after its header, or before the
//! first header for the root.

use core::ops::Range;

use alloc::string::String;
use alloc::vec::Vec;

use crate::toml::data::{Data, Id, Item, TableKind};
use crate::toml::parsing::Parser;
use crate::toml::{Error, ErrorKind};

/// Where the body of a table is written in the text of its document.
pub(crate) struct Body {
    /// The text of the whole document.
    pub(crate) text: String,
    /// The range of the body in `text`.
    pub(crate) range: Range<usize>,
    /// The index of the header item of the table, `None` for the root.
    header: Option<usize>,
    /// The header is not followed by a line ending, so a new body must
    /// start with one.
    open: bool,
}

impl Body {
    /// The text of the body.
    pub(crate) fn as_str(&self) -> &str {
        self.text.get(self.range.clone()).unwrap_or_default()
    }
}

/// The offset just past the first line ending of `s`.
fn first_line_end(s: &str) -> Option<usize> {
    s.find('\n')?.checked_add(1)
}

/// The offset in the lines before a header where the trivia belonging to
/// it starts: the comments directly before it, with the run of blank lines
/// before them. The lines before that offset stay with what comes before.
pub(crate) fn attached(s: &str) -> usize {
    let mut offset = 0usize;
    let mut run = None;
    let mut found = 0;

    for line in s.split_inclusive('\n') {
        let blank =
            line.ends_with('\n') && line.trim_start_matches([' ', '\t', '\r', '\n']).is_empty();

        if blank {
            found = *run.get_or_insert(offset);
        } else {
            run = None;
        }

        offset = offset.saturating_add(line.len());
    }

    found
}

/// `s` without the blank lines it starts with.
pub(crate) fn trim_blank_lines(s: &str) -> &str {
    let mut offset = 0usize;

    for line in s.split_inclusive('\n') {
        if !line.ends_with('\n') || !line.trim_start_matches([' ', '\t', '\r', '\n']).is_empty() {
            break;
        }

        offset = offset.saturating_add(line.len());
    }

    s.get(offset..).unwrap_or_default()
}

/// The offset in the trivia before an item where the comments directly above
/// it start, or its own line if there are none.
pub(crate) fn above(s: &str) -> usize {
    let rest = s.get(attached(s)..).unwrap_or_default();
    s.len().saturating_sub(trim_blank_lines(rest).len())
}

impl Data {
    /// Locate the body of a root or header table.
    ///
    /// The body of a header table starts after the line of its header and
    /// runs up to the first header which is not of one of its sub-tables.
    /// The body of the root runs up to the first header. The comments
    /// directly before that header, with no blank line between them and it,
    /// belong to the header rather than to the body, together with the blank
    /// lines before them.
    pub(crate) fn body(&self, table: Id) -> Option<Body> {
        let header =
            match self.kind(table)? {
                TableKind::Root => None,
                TableKind::Header => Some(self.items.iter().position(
                    |item| matches!(item, Item::Table { table: t, .. } if *t == table),
                )?),
                TableKind::Inline { .. } | TableKind::Dotted { .. } => return None,
            };

        let mut text = String::new();
        let mut starts = Vec::with_capacity(self.items.len().saturating_add(1));

        for item in &self.items {
            starts.push(text.len());
            self.write_item(item, &mut text).ok()?;
        }

        starts.push(text.len());
        text.push_str(&self.suffix);

        // Just past the line ending which ends the line before item `n`, or
        // before the trailing trivia of the document.
        let line_end = |n: usize| {
            let prefix = self.items.get(n).map_or(&*self.suffix, Item::prefix);
            starts.get(n)?.checked_add(first_line_end(prefix)?)
        };

        let is_header = |item: &Item| matches!(item, Item::Table { .. });

        let (start, open, end) = match header {
            None => {
                let end = self.items.iter().position(is_header);
                (0, false, end)
            }
            Some(h) => {
                let next = h.checked_add(1)?;
                let sub = self.subtree(table);

                let end = self
                    .items
                    .iter()
                    .enumerate()
                    .skip(next)
                    .find_map(|(n, item)| {
                        matches!(item, Item::Table { table, .. } if !sub.contains(table))
                            .then_some(n)
                    });

                match line_end(next) {
                    Some(start) => (start, false, end),
                    None => (text.len(), true, end),
                }
            }
        };

        // The line before the next header ends the body, followed by the
        // lines before the comments directly before that header.
        let end = match end {
            None => text.len(),
            Some(n) => {
                let prefix = self.items.get(n)?.prefix();

                let rest = match n {
                    0 => 0,
                    _ => first_line_end(prefix)?,
                };

                let rest = rest.checked_add(attached(prefix.get(rest..)?))?;
                starts.get(n)?.checked_add(rest)?.max(start)
            }
        };

        Some(Body {
            text,
            range: start..end,
            header,
            open,
        })
    }

    /// Replace the body of a root or header table with `text`, returning
    /// the table's new identifier. The document is left unchanged on
    /// errors.
    pub(crate) fn replace_body(&mut self, table: Id, text: &str) -> Result<Id, Error> {
        let Some(body) = self.body(table) else {
            return Err(Error::new(0..0, ErrorKind::NoBody));
        };

        let path = match body.header {
            None => Vec::new(),
            Some(_) => self
                .path_of(table)
                .ok_or(Error::new(0..0, ErrorKind::NoBody))?,
        };

        // The text must parse as TOML, and only have headers of
        // sub-tables. A body may only parse after the header of its table,
        // such as one with a key `a` of the table `[a.b]` and the header of
        // the sub-table `[a.b.c]`, so that is tried when it does not.
        let (parsed, skip, shift) = match Parser::new(text).parse_document() {
            Ok(doc) => (doc.into_data(), 0, 0),
            Err(error) => {
                let header = body.header.and_then(|h| match self.items.get(h) {
                    Some(Item::Table { header, .. }) => Some(header),
                    _ => None,
                });

                let Some(header) = header else {
                    return Err(error);
                };

                let mut lead = String::from(&**header);
                lead.push_str(self.newline());
                let n = lead.len();
                lead.push_str(text);

                match Parser::new(&lead).parse_document() {
                    Ok(doc) => (doc.into_data(), 1, n),
                    Err(error) => {
                        let span = error.span();
                        let map = |at: usize| at.saturating_sub(n).min(text.len());
                        return Err(Error::new(
                            map(span.start)..map(span.end),
                            error.kind().clone(),
                        ));
                    }
                }
            }
        };

        // Offsets in the parsed text, which starts `shift` bytes before
        // `text` when parsed after the header.
        let mut offset = 0usize;

        for item in parsed.items.iter().take(skip) {
            let mut out = String::new();
            let _ = parsed.write_item(item, &mut out);
            offset = offset.saturating_add(out.len());
        }

        for item in parsed.items.iter().skip(skip) {
            if let Item::Table {
                prefix,
                header,
                table,
            } = item
            {
                let inside = parsed
                    .path_of(*table)
                    .is_some_and(|p| p.len() > path.len() && p.starts_with(&path));

                if !inside {
                    let start = offset.saturating_add(prefix.len()).saturating_sub(shift);
                    let end = start.saturating_add(header.len());
                    return Err(Error::new(start..end, ErrorKind::OutsideTable));
                }
            }

            let mut out = String::new();
            let _ = parsed.write_item(item, &mut out);
            offset = offset.saturating_add(out.len());
        }

        let nl = self.newline();
        let before = body.text.get(..body.range.start).unwrap_or_default();
        let after = body.text.get(body.range.end..).unwrap_or_default();

        let mut out = String::from(before);

        if !text.is_empty() {
            if body.open {
                out.push_str(nl);
            }

            out.push_str(text);

            if !text.ends_with('\n') && !after.is_empty() {
                out.push_str(nl);
            }
        }

        let text_start = out.len().saturating_sub(text.len());
        out.push_str(after);

        let data = match Parser::new(&out).parse_document() {
            Ok(doc) => doc.into_data(),
            Err(error) => {
                let span = error.span();
                let map = |n: usize| n.saturating_sub(text_start).min(text.len());
                return Err(Error::new(
                    map(span.start)..map(span.end),
                    error.kind().clone(),
                ));
            }
        };

        // The items up to the header are parsed from the same text, so the
        // header is at the same index.
        let id = match body.header {
            None => Id::ROOT,
            Some(h) => match data.items.get(h) {
                Some(Item::Table { table, .. }) => *table,
                _ => return Err(Error::new(0..0, ErrorKind::NoBody)),
            },
        };

        *self = data;
        Ok(id)
    }
}
