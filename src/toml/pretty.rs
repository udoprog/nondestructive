use core::fmt;
use core::mem;

use alloc::string::String;
use alloc::vec::Vec;

use std::io;

use crate::toml::data::{ArrayItem, Data, Id, InlineItem, Item, Raw, StringKind};
use crate::toml::edit;
use crate::toml::parsing::Parser;
use crate::toml::Document;

/// How arrays are laid out by pretty printing.
///
/// See [`Format::layout`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Layout {
    /// Each array keeps the layout it is written in: an array written on one
    /// line stays on one line, and any other array is expanded.
    #[default]
    Preserve,
    /// Every array is written on one line.
    ///
    /// ```toml
    /// a = [1, 2]
    /// ```
    Inline,
    /// Every array which is not empty is written with one element per line
    /// and a trailing comma.
    ///
    /// ```toml
    /// a = [
    ///     1,
    ///     2,
    /// ]
    /// ```
    ///
    /// An array inside of an inline table is written on one line, since an
    /// inline table is meant to fit on one.
    Expanded,
}

/// How strings are quoted by pretty printing.
///
/// See [`Format::quotes`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Quotes {
    /// Each string keeps the quotes and the text it is written with.
    #[default]
    Preserve,
    /// Strings are written as basic strings, like `"a\tb"`, and multi-line
    /// strings as multi-line basic strings, delimited by `"""`.
    Basic,
    /// Strings are written as literal strings, like `'C:\a'`, and multi-line
    /// strings as multi-line literal strings, delimited by `'''`.
    ///
    /// A string a literal string cannot hold, such as one with a `'` or a
    /// control character in it, is written as a basic string.
    Literal,
}

/// Options for pretty printing a TOML document.
///
/// Pretty printing writes a document with a new layout while keeping its
/// values and comments. See [`Document::pretty`] and
/// [`Document::write_pretty_to`].
///
/// Whatever the format, pretty printing:
///
/// * Writes key-value pairs as `key = value` and inline tables as
///   `{ a = 1, b = 2 }`. Inline tables stay inline and tables with headers
///   keep their headers, since converting between them changes the
///   structure of the document.
/// * Writes headers as `[a.b]`, without spaces.
/// * Puts exactly one empty line before each table header, together with
///   the comments directly above it, and none at the start of a table. Runs
///   of empty lines elsewhere become one.
/// * Writes each comment as it is written, on the line it belongs to. Arrays
///   which hold comments are always expanded.
/// * Keeps the text of numbers, dates and times, and the text of strings
///   unless [`Format::quotes`] says otherwise. Multi-line strings stay
///   multi-line.
/// * Ends lines the way the first line of the document ends which is not
///   inside of a value, so a document with CRLF line endings keeps them.
///   Line endings in multi-line strings are part of the value and are kept.
///
/// The output parses to the same values as the document, and pretty
/// printing it again gives the same output.
///
/// # Examples
///
/// ```
/// use nondestructive::toml::{self, Format, Layout, Quotes};
///
/// let doc = toml::from_slice("a   =  [1,2]\n[ \"t\" ]\nb={x=1,y='z'}\n")?;
///
/// let format = Format::new();
/// assert_eq!(doc.pretty(&format).to_string(), "a = [1, 2]\n\n[t]\nb = { x = 1, y = 'z' }\n");
///
/// let format = Format::new().layout(Layout::Expanded).quotes(Quotes::Basic);
/// assert_eq!(doc.pretty(&format).to_string(), "a = [\n    1,\n    2,\n]\n\n[t]\nb = { x = 1, y = \"z\" }\n");
/// # Ok::<_, Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    indent: usize,
    layout: Layout,
    quotes: Quotes,
    indent_tables: bool,
    bare_keys: bool,
}

impl Format {
    /// Construct the default format: an indentation of 4,
    /// [`Layout::Preserve`], [`Quotes::Preserve`], tables which are not
    /// indented and keys which are bare wherever they can be.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            indent: 4,
            layout: Layout::Preserve,
            quotes: Quotes::Preserve,
            indent_tables: false,
            bare_keys: true,
        }
    }

    /// Set the number of spaces the elements of an expanded array are
    /// indented by, and tables with [`Format::indent_tables`].
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format};
    ///
    /// let doc = toml::from_slice("a = [\n1,\n[\n2\n]]\n")?;
    /// let format = Format::new().indent(2);
    /// assert_eq!(doc.pretty(&format).to_string(), "a = [\n  1,\n  [\n    2,\n  ],\n]\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn indent(mut self, indent: usize) -> Self {
        self.indent = indent;
        self
    }

    /// Set how arrays are laid out.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format, Layout};
    ///
    /// let doc = toml::from_slice("a = [1, 2]\nb = [\n  3\n]\n")?;
    ///
    /// let format = Format::new().layout(Layout::Preserve);
    /// assert_eq!(doc.pretty(&format).to_string(), "a = [1, 2]\nb = [\n    3,\n]\n");
    ///
    /// let format = Format::new().layout(Layout::Inline);
    /// assert_eq!(doc.pretty(&format).to_string(), "a = [1, 2]\nb = [3]\n");
    ///
    /// let format = Format::new().layout(Layout::Expanded);
    /// assert_eq!(doc.pretty(&format).to_string(), "a = [\n    1,\n    2,\n]\nb = [\n    3,\n]\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    /// Set how strings are quoted.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format, Quotes};
    ///
    /// let doc = toml::from_slice("a = 'C:\\x'\nb = \"it's\"\n")?;
    ///
    /// let format = Format::new().quotes(Quotes::Basic);
    /// assert_eq!(doc.pretty(&format).to_string(), "a = \"C:\\\\x\"\nb = \"it's\"\n");
    ///
    /// let format = Format::new().quotes(Quotes::Literal);
    /// assert_eq!(doc.pretty(&format).to_string(), "a = 'C:\\x'\nb = \"it's\"\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn quotes(mut self, quotes: Quotes) -> Self {
        self.quotes = quotes;
        self
    }

    /// Set whether a table header and the key-value pairs after it are
    /// indented by one [`Format::indent`] for each key in the header after
    /// the first. Off by default, which is the convention in TOML.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format};
    ///
    /// let doc = toml::from_slice("[a]\nx = 1\n[a.b]\ny = 2\n")?;
    /// let format = Format::new().indent(2).indent_tables(true);
    /// assert_eq!(doc.pretty(&format).to_string(), "[a]\nx = 1\n\n  [a.b]\n  y = 2\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn indent_tables(mut self, indent_tables: bool) -> Self {
        self.indent_tables = indent_tables;
        self
    }

    /// Set whether keys are written bare wherever they can be, which is the
    /// default, or kept as they are written.
    ///
    /// A key which cannot be bare, such as one with a space in it, is kept as
    /// it is written either way.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format};
    ///
    /// let doc = toml::from_slice("\"a\" . 'b c' = 1\n")?;
    ///
    /// let format = Format::new();
    /// assert_eq!(doc.pretty(&format).to_string(), "a.'b c' = 1\n");
    ///
    /// let format = Format::new().bare_keys(false);
    /// assert_eq!(doc.pretty(&format).to_string(), "\"a\".'b c' = 1\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn bare_keys(mut self, bare_keys: bool) -> Self {
        self.bare_keys = bare_keys;
        self
    }
}

impl Default for Format {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// A pretty printed document, as returned by [`Document::pretty`].
pub struct Pretty<'a> {
    document: &'a Document,
    format: &'a Format,
}

impl<'a> Pretty<'a> {
    pub(crate) fn new(document: &'a Document, format: &'a Format) -> Self {
        Self { document, format }
    }

    pub(crate) fn write_to<O>(&self, output: O) -> io::Result<()>
    where
        O: io::Write,
    {
        self.render(&mut IoSink(output))
    }

    fn render<S>(&self, sink: &mut S) -> Result<(), S::Error>
    where
        S: Sink,
    {
        Printer {
            data: self.document.data(),
            format: self.format,
            out: sink,
            newline: self.document.data().newline(),
            scratch: String::new(),
        }
        .document()
    }
}

impl fmt::Display for Pretty<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Checks that the output agrees with `write_to` with
        // `--cfg nondestructive_write_to_eq`.
        if cfg!(nondestructive_write_to_eq) {
            use core::fmt::Write;

            struct Inner<'a, 'b>(&'a Pretty<'b>);

            impl fmt::Display for Inner<'_, '_> {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    self.0.render(&mut FmtSink(f))
                }
            }

            let mut string = String::new();
            write!(string, "{}", Inner(self))?;
            let mut bytes = Vec::new();

            if self.write_to(&mut bytes).is_ok() {
                debug_assert_eq!(
                    string.as_bytes(),
                    &bytes[..],
                    "nondestructive_write_to_eq: ensure write_pretty_to produces the same output"
                );
            }

            return f.write_str(&string);
        }

        self.render(&mut FmtSink(f))
    }
}

impl fmt::Debug for Pretty<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pretty")
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

trait Sink {
    type Error;

    fn write(&mut self, s: &str) -> Result<(), Self::Error>;
}

impl<S> Sink for &mut S
where
    S: ?Sized + Sink,
{
    type Error = S::Error;

    #[inline]
    fn write(&mut self, s: &str) -> Result<(), Self::Error> {
        (**self).write(s)
    }
}

struct IoSink<O>(O);

impl<O> Sink for IoSink<O>
where
    O: io::Write,
{
    type Error = io::Error;

    #[inline]
    fn write(&mut self, s: &str) -> Result<(), Self::Error> {
        self.0.write_all(s.as_bytes())
    }
}

struct FmtSink<'a, 'b>(&'a mut fmt::Formatter<'b>);

impl Sink for FmtSink<'_, '_> {
    type Error = fmt::Error;

    #[inline]
    fn write(&mut self, s: &str) -> Result<(), Self::Error> {
        self.0.write_str(s)
    }
}

/// A line of trivia between two things.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line<'a> {
    Blank,
    Comment(&'a str),
}

/// The comments and empty lines between two things, read from the trivia
/// around them.
struct Gap<'a> {
    /// A comment on the line of the thing before.
    trailing: Option<&'a str>,
    /// The lines after it, with runs of empty lines collapsed into one.
    lines: Vec<Line<'a>>,
    /// Nothing but whitespace is on the current line.
    line_start: bool,
}

impl<'a> Gap<'a> {
    /// A gap after something on the current line, or at the start of a line
    /// with `line_start`.
    fn new(line_start: bool) -> Self {
        Self {
            trailing: None,
            lines: Vec::new(),
            line_start,
        }
    }

    /// Read trivia: whitespace, comments and line endings.
    fn read(&mut self, mut rest: &'a str) {
        loop {
            rest = rest.trim_start_matches([' ', '\t']);

            if let Some(after) = rest
                .strip_prefix("\r\n")
                .or_else(|| rest.strip_prefix('\n'))
            {
                if self.line_start && self.lines.last() != Some(&Line::Blank) {
                    self.lines.push(Line::Blank);
                }

                self.line_start = true;
                rest = after;
                continue;
            }

            if rest.starts_with('#') {
                let end = rest.find('\n').unwrap_or(rest.len());
                let (comment, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
                let comment = comment.trim_end();

                if self.line_start {
                    self.lines.push(Line::Comment(comment));
                } else {
                    self.trailing = Some(comment);
                }

                self.line_start = false;
                rest = after;
                continue;
            }

            // Trivia holds nothing else, but skip anything that is.
            let mut chars = rest.chars();

            if chars.next().is_none() {
                break;
            }

            rest = chars.as_str();
        }
    }

    /// Take the lines, without empty lines at the start with `start` or at
    /// the end with `end`.
    fn take(&mut self, start: bool, end: bool) -> Vec<Line<'a>> {
        let mut lines = mem::take(&mut self.lines);

        if end && lines.last() == Some(&Line::Blank) {
            lines.pop();
        }

        if start && lines.first() == Some(&Line::Blank) {
            lines.remove(0);
        }

        lines
    }
}

/// Test if trivia holds a comment.
fn has_comment(trivia: &str) -> bool {
    trivia.contains('#')
}

struct Printer<'a, S> {
    data: &'a Data,
    format: &'a Format,
    out: S,
    /// The line ending of the document.
    newline: &'static str,
    /// A buffer for strings which are written with new quotes.
    scratch: String,
}

impl<'a, S> Printer<'a, S>
where
    S: Sink,
{
    fn document(mut self) -> Result<(), S::Error> {
        let data = self.data;
        // Something has been written.
        let mut written = false;
        // The next line starts the root table or the body of a table.
        let mut body_start = true;
        let mut indent = 0;

        for item in &data.items {
            let mut gap = Gap::new(!written);
            gap.read(item.prefix());
            self.end_line(gap.trailing, written)?;
            let mut lines = gap.take(body_start, false);

            match item {
                Item::Table { header, .. } => {
                    // One empty line before the comments right above the
                    // header.
                    if written && lines.iter().all(|line| matches!(line, Line::Comment(..))) {
                        lines.insert(0, Line::Blank);
                    }

                    indent = self.table_indent(header);
                    self.lines(&lines, indent)?;
                    self.spaces(indent)?;
                    self.header(header)?;
                    body_start = true;
                }
                Item::KeyValue { key, value, .. } => {
                    self.lines(&lines, indent)?;
                    self.spaces(indent)?;
                    self.key(key)?;
                    self.out.write(" = ")?;
                    self.value(*value, indent, false)?;
                    body_start = false;
                }
            }

            written = true;
        }

        let mut gap = Gap::new(!written);
        gap.read(&data.suffix);
        self.end_line(gap.trailing, written)?;
        let lines = gap.take(!written, true);
        self.lines(&lines, indent)
    }

    /// End the current line with its trailing `comment`, if anything is
    /// `written` on it.
    fn end_line(&mut self, comment: Option<&str>, written: bool) -> Result<(), S::Error> {
        if let Some(comment) = comment {
            self.out.write(" ")?;
            self.out.write(comment)?;
        }

        if written {
            self.out.write(self.newline)?;
        }

        Ok(())
    }

    /// Write lines of comments and empty lines.
    fn lines(&mut self, lines: &[Line<'_>], indent: usize) -> Result<(), S::Error> {
        for line in lines {
            if let Line::Comment(comment) = *line {
                self.spaces(indent)?;
                self.out.write(comment)?;
            }

            self.out.write(self.newline)?;
        }

        Ok(())
    }

    fn spaces(&mut self, mut n: usize) -> Result<(), S::Error> {
        const SPACES: &str = "                                ";

        while n > 0 {
            let m = n.min(SPACES.len());
            self.out.write(SPACES.get(..m).unwrap_or_default())?;
            n = n.saturating_sub(m);
        }

        Ok(())
    }

    /// The indentation of a table with the given header.
    fn table_indent(&self, header: &str) -> usize {
        if !self.format.indent_tables {
            return 0;
        }

        edit::segment_spans(header)
            .len()
            .saturating_sub(1)
            .saturating_mul(self.format.indent)
    }

    fn header(&mut self, header: &str) -> Result<(), S::Error> {
        let array = header.starts_with("[[");
        self.out.write(if array { "[[" } else { "[" })?;
        self.key(header)?;
        self.out.write(if array { "]]" } else { "]" })
    }

    /// Write a possibly dotted key from its text, or the key of a header.
    fn key(&mut self, text: &str) -> Result<(), S::Error> {
        for (n, (start, end)) in edit::segment_spans(text).into_iter().enumerate() {
            if n > 0 {
                self.out.write(".")?;
            }

            let segment = text.get(start..end).unwrap_or_default();

            if self.format.bare_keys {
                if let Some(decoded) = Parser::decode_key_segment(segment) {
                    if edit::is_bare(&decoded) {
                        self.out.write(&decoded)?;
                        continue;
                    }
                }
            }

            self.out.write(segment)?;
        }

        Ok(())
    }

    /// Write a value on a line indented by `indent`, inside of an inline
    /// table with `inline`.
    fn value(&mut self, id: Id, indent: usize, inline: bool) -> Result<(), S::Error> {
        let data = self.data;

        let Some(raw) = data.get(id) else {
            return Ok(());
        };

        match raw {
            Raw::Table { .. } | Raw::TableArray(..) => Ok(()),
            Raw::String { kind, raw, value } => self.string(*kind, raw, value),
            Raw::Integer { raw, .. } | Raw::Float { raw, .. } | Raw::Datetime { raw, .. } => {
                self.out.write(raw)
            }
            Raw::Bool(b) => self.out.write(if *b { "true" } else { "false" }),
            Raw::Array { items, trailing } => self.array(id, items, trailing, indent, inline),
            Raw::InlineTable { items, .. } => self.inline_table(items, indent),
        }
    }

    fn string(&mut self, kind: StringKind, raw: &str, value: &str) -> Result<(), S::Error> {
        let mut scratch = mem::take(&mut self.scratch);
        scratch.clear();

        // The line ending written right after the opening quotes of a
        // multi-line string.
        let lead = raw.get(3..).and_then(|rest| {
            if rest.starts_with("\r\n") {
                Some("\r\n")
            } else if rest.starts_with('\n') {
                Some("\n")
            } else {
                None
            }
        });

        let lead = edit::multiline_lead(value, lead, self.newline);

        let quoted = match (self.format.quotes, kind) {
            (Quotes::Basic, StringKind::Literal) => {
                edit::basic_string(&mut scratch, value);
                true
            }
            (Quotes::Basic, StringKind::MultilineLiteral) => {
                edit::multiline_basic_string(&mut scratch, value, lead);
                true
            }
            (Quotes::Literal, StringKind::Basic) => edit::literal_string(&mut scratch, value),
            (Quotes::Literal, StringKind::MultilineBasic) => {
                edit::multiline_literal_string(&mut scratch, value, lead)
            }
            _ => false,
        };

        let result = self.out.write(if quoted { &scratch } else { raw });
        self.scratch = scratch;
        result
    }

    /// Test if an array, or an array inside of it, holds comments.
    fn holds_comments(&self, id: Id) -> bool {
        match self.data.get(id) {
            Some(Raw::Array { items, trailing }) => {
                has_comment(trailing)
                    || items.iter().any(|item| {
                        has_comment(&item.prefix)
                            || has_comment(&item.suffix)
                            || self.holds_comments(item.value)
                    })
            }
            Some(Raw::InlineTable { items, .. }) => {
                items.iter().any(|item| self.holds_comments(item.value))
            }
            _ => false,
        }
    }

    fn array(
        &mut self,
        id: Id,
        items: &'a [ArrayItem],
        trailing: &'a str,
        indent: usize,
        inline: bool,
    ) -> Result<(), S::Error> {
        let expanded = self.holds_comments(id)
            || match self.format.layout {
                Layout::Inline => false,
                Layout::Expanded => !inline && !items.is_empty(),
                Layout::Preserve => {
                    !items.is_empty()
                        && (trailing.contains('\n')
                            || items.iter().any(|item| {
                                item.prefix.contains('\n') || item.suffix.contains('\n')
                            }))
                }
            };

        if !expanded {
            self.out.write("[")?;

            for (n, item) in items.iter().enumerate() {
                if n > 0 {
                    self.out.write(", ")?;
                }

                self.value(item.value, indent, inline)?;
            }

            return self.out.write("]");
        }

        let inner = indent.saturating_add(self.format.indent);
        self.out.write("[")?;

        let mut gap = Gap::new(false);

        for (n, item) in items.iter().enumerate() {
            gap.read(&item.prefix);
            self.end_line(gap.trailing, true)?;
            let lines = gap.take(n == 0, false);
            self.lines(&lines, inner)?;
            self.spaces(inner)?;
            self.value(item.value, inner, inline)?;
            self.out.write(",")?;

            gap = Gap::new(false);
            gap.read(&item.suffix);
        }

        gap.read(trailing);
        self.end_line(gap.trailing, true)?;
        let lines = gap.take(items.is_empty(), true);
        self.lines(&lines, inner)?;
        self.spaces(indent)?;
        self.out.write("]")
    }

    fn inline_table(&mut self, items: &'a [InlineItem], indent: usize) -> Result<(), S::Error> {
        if items.is_empty() {
            return self.out.write("{}");
        }

        self.out.write("{ ")?;

        for (n, item) in items.iter().enumerate() {
            if n > 0 {
                self.out.write(", ")?;
            }

            self.key(&item.key)?;
            self.out.write(" = ")?;
            self.value(item.value, indent, true)?;
        }

        self.out.write(" }")
    }
}
