use core::fmt;
use core::mem;

use alloc::borrow::Cow;
use alloc::vec::Vec;

use std::io;

use bstr::BStr;

use crate::yaml::data::{Data, Id};
use crate::yaml::gap::BlockScalar;
use crate::yaml::raw::{self, Null, Raw, RawStringKind, BOM, NEWLINE, SPACE};
use crate::yaml::sink::{FmtSink, IoSink, Sink};
use crate::yaml::{Document, Stream};

/// How collections are laid out by pretty printing.
///
/// See [`Format::layout`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Layout {
    /// Every mapping and sequence is written in block style, one entry per
    /// line.
    ///
    /// ```yaml
    /// a:
    ///   - 1
    ///   - 2
    /// ```
    #[default]
    Block,
    /// Nested mappings and sequences are written in flow style, while the
    /// root stays in block style.
    ///
    /// ```yaml
    /// a: [1, 2]
    /// ```
    Flow,
    /// Each collection keeps the style it is written in.
    Preserve,
}

/// How strings are quoted by pretty printing.
///
/// Block scalars such as `|` and `>` stay block scalars, and a string is never
/// written in a way that reads back as a different value: a string such as
/// `true` or `123` is quoted under every option, and a key or value which is
/// written plain but would not read as a string, such as the key in `1: a`,
/// keeps its text.
///
/// See [`Format::quotes`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Quotes {
    /// Each string keeps the text it is written with.
    #[default]
    Preserve,
    /// Strings are written plain where that reads back as the same string,
    /// otherwise single-quoted, and double-quoted where they need escapes.
    ///
    /// ```yaml
    /// a: text
    /// b: 'true'
    /// c: "line\n"
    /// ```
    Plain,
    /// Strings are single-quoted, and double-quoted where they need escapes.
    ///
    /// ```yaml
    /// a: 'text'
    /// c: "line\n"
    /// ```
    Single,
    /// Strings are double-quoted.
    ///
    /// ```yaml
    /// a: "text"
    /// ```
    Double,
}

/// Options for pretty printing a YAML document.
///
/// Pretty printing writes a document with a new layout while keeping its
/// values and comments. Scalars keep their exact text unless [`Quotes`] asks
/// for strings to be quoted differently. See
/// [`Document::pretty`] and [`Document::write_pretty_to`].
///
/// Some collections keep their style whatever the [`Layout`] asks for: empty
/// collections such as `[]` stay in flow style, and a collection which holds
/// comments or something that can only be written in block style, such as a
/// block scalar, stays in block style.
///
/// Every line ends the way the first line of the document or stream does, so
/// a document with CRLF line endings keeps them.
///
/// # Examples
///
/// ```
/// use nondestructive::yaml::{self, Format, Layout};
///
/// let doc = yaml::from_slice("a: {b: 1,   c: [1, 2]}\n")?;
///
/// let format = Format::new();
/// assert_eq!(doc.pretty(&format).to_string(), "a:\n  b: 1\n  c:\n    - 1\n    - 2\n");
///
/// let format = Format::new().indent(4).indent_sequences(false);
/// assert_eq!(doc.pretty(&format).to_string(), "a:\n    b: 1\n    c:\n    - 1\n    - 2\n");
///
/// let format = Format::new().layout(Layout::Flow);
/// assert_eq!(doc.pretty(&format).to_string(), "a: {b: 1, c: [1, 2]}\n");
/// # Ok::<_, Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    indent: usize,
    layout: Layout,
    indent_sequences: bool,
    quotes: Quotes,
}

impl Format {
    /// Construct the default format: an indentation of 2, [`Layout::Block`],
    /// indented sequences and [`Quotes::Preserve`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            indent: 2,
            layout: Layout::Block,
            indent_sequences: true,
            quotes: Quotes::Preserve,
        }
    }

    /// Set the number of spaces nested block collections are indented by,
    /// at least 1.
    ///
    /// The entries of a block mapping inside a sequence item always start
    /// right after its `- `, as in `- a: 1`.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format};
    ///
    /// let doc = yaml::from_slice("a:\n b:\n  c: 1\n")?;
    /// let format = Format::new().indent(4);
    /// assert_eq!(doc.pretty(&format).to_string(), "a:\n    b:\n        c: 1\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn indent(mut self, indent: usize) -> Self {
        self.indent = if indent == 0 { 1 } else { indent };
        self
    }

    /// Set how collections are laid out.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format, Layout};
    ///
    /// let doc = yaml::from_slice("a: [1, 2]\nb:\n  c: 3\n")?;
    ///
    /// let format = Format::new().layout(Layout::Flow);
    /// assert_eq!(doc.pretty(&format).to_string(), "a: [1, 2]\nb: {c: 3}\n");
    ///
    /// let format = Format::new().layout(Layout::Preserve);
    /// assert_eq!(doc.pretty(&format).to_string(), "a: [1, 2]\nb:\n  c: 3\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    /// Set whether a block sequence which is the value of a mapping entry is
    /// indented under its key (`key:\n  - a`, the default) or written flush
    /// with it (`key:\n- a`).
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format};
    ///
    /// let doc = yaml::from_slice("a:\n  - 1\n")?;
    /// let format = Format::new().indent_sequences(false);
    /// assert_eq!(doc.pretty(&format).to_string(), "a:\n- 1\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn indent_sequences(mut self, indent_sequences: bool) -> Self {
        self.indent_sequences = indent_sequences;
        self
    }

    /// Set how strings, including mapping keys, are quoted.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format, Quotes};
    ///
    /// let doc = yaml::from_slice("\"a\": 'text'\nb: \"true\"\nc: \"it's\\n\"\n")?;
    ///
    /// let format = Format::new().quotes(Quotes::Plain);
    /// assert_eq!(doc.pretty(&format).to_string(), "a: text\nb: 'true'\nc: \"it's\\n\"\n");
    ///
    /// let format = Format::new().quotes(Quotes::Single);
    /// assert_eq!(doc.pretty(&format).to_string(), "'a': 'text'\n'b': 'true'\n'c': \"it's\\n\"\n");
    ///
    /// let format = Format::new().quotes(Quotes::Double);
    /// assert_eq!(doc.pretty(&format).to_string(), "\"a\": \"text\"\n\"b\": \"true\"\n\"c\": \"it's\\n\"\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn quotes(mut self, quotes: Quotes) -> Self {
        self.quotes = quotes;
        self
    }
}

impl Default for Format {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// A pretty printed document or stream, as returned by [`Document::pretty`]
/// and [`Stream::pretty`].
pub struct Pretty<'a> {
    target: Target<'a>,
    format: &'a Format,
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Document(&'a Document),
    Stream(&'a Stream),
}

impl<'a> Pretty<'a> {
    pub(crate) fn document(document: &'a Document, format: &'a Format) -> Self {
        Self {
            target: Target::Document(document),
            format,
        }
    }

    pub(crate) fn stream(stream: &'a Stream, format: &'a Format) -> Self {
        Self {
            target: Target::Stream(stream),
            format,
        }
    }

    pub(crate) fn write_to<O>(&self, output: O) -> io::Result<()>
    where
        O: io::Write,
    {
        self.render(&mut IoSink(output))
    }

    /// The line ending of the first line.
    fn newline(&self) -> &'static [u8] {
        let mut first = FirstNewline::default();

        // Fails once the line ending is found, to stop there.
        let _ = match self.target {
            Target::Document(document) => document.write_to(&mut first),
            Target::Stream(stream) => stream.write_to(&mut first),
        };

        if first.crlf {
            b"\r\n"
        } else {
            &[NEWLINE]
        }
    }

    fn render<S>(&self, sink: &mut S) -> Result<(), S::Error>
    where
        S: Sink,
    {
        let newline = self.newline();

        match self.target {
            Target::Document(document) => Printer::new(&document.data, self.format, newline, sink)
                .document(document.root, document.data.suffix()),
            Target::Stream(stream) => {
                for document in stream.documents() {
                    Printer::new(&document.data, self.format, newline, &mut *sink)
                        .document(document.root, document.data.suffix())?;
                }

                write_trimmed(sink, stream.suffix_bytes(), newline)
            }
        }
    }
}

impl fmt::Display for Pretty<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Checks that the output agrees with `write_to` with
        // `--cfg nondestructive_write_to_eq`.
        if cfg!(nondestructive_write_to_eq) {
            use alloc::string::String;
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
                    BStr::new(string.as_bytes()),
                    BStr::new(&bytes),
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

/// Reads up to the first line ending written to it.
#[derive(Default)]
struct FirstNewline {
    /// The last byte written is a carriage return.
    cr: bool,
    crlf: bool,
}

impl io::Write for FirstNewline {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for &b in bytes {
            if b == NEWLINE {
                self.crlf = self.cr;
                return Err(io::Error::from(io::ErrorKind::Other));
            }

            self.cr = b == b'\r';
        }

        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The style a collection is written in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Block,
    Flow,
    /// An empty block collection, which is written as nothing.
    Empty,
}

/// Where a node is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    /// After the `-` of a block sequence item.
    SequenceItem,
    /// After the `:` of a block mapping entry.
    MappingValue,
    /// An item of a flow sequence.
    Flow,
    /// After the `:` of a flow mapping entry.
    FlowValue,
}

/// The enclosing block collection of a node.
#[derive(Clone, Copy)]
struct Parent {
    /// The indentation it is written at.
    indent: Option<usize>,
    /// The indentation it was parsed at.
    original: Option<usize>,
}

const ROOT: Parent = Parent {
    indent: None,
    original: None,
};

struct Printer<'a, S> {
    data: &'a Data,
    format: &'a Format,
    /// The line ending to write.
    newline: &'static [u8],
    out: S,
    /// Nothing has been written on the current line.
    line_start: bool,
    /// A comment to put at the end of the current line.
    trailing: Option<&'a [u8]>,
    /// Comments to put on lines of their own before the next line.
    comments: Vec<&'a [u8]>,
    /// Empty lines to put before the next line, which belong to the value of
    /// a keeping block scalar.
    blanks: usize,
}

impl<'a, S> Printer<'a, S>
where
    S: Sink,
{
    fn new(data: &'a Data, format: &'a Format, newline: &'static [u8], out: S) -> Self {
        Self {
            data,
            format,
            newline,
            out,
            line_start: true,
            trailing: None,
            comments: Vec::new(),
            blanks: 0,
        }
    }

    fn document(mut self, root: Id, suffix: &'a [u8]) -> Result<(), S::Error> {
        if self.data.bom {
            self.out.write(BOM)?;
        }

        let prefix: &[u8] = self.data.prefix(root);
        let text = trim_lines(prefix);

        // The document prefix, with its markers, directives and the root's
        // properties, is kept as written.
        for (n, line) in text.iter().enumerate() {
            if n > 0 {
                self.write(self.newline)?;
            }

            self.write(line)?;
        }

        let raw = self.data.raw(root);
        let style = self.style(root, false, true);

        if !text.is_empty() {
            let own_line = style == Style::Block
                || ends_in_comment(&text)
                || prefix
                    .iter()
                    .rposition(|b| !b.is_ascii_whitespace())
                    .and_then(|n| prefix.get(n..))
                    .is_some_and(|rest| rest.contains(&NEWLINE));

            if own_line {
                self.write(self.newline)?;
            } else if !matches!(raw, Raw::Null(Null::Empty)) && style != Style::Empty {
                self.write(&[SPACE])?;
            }
        }

        match style {
            Style::Block => self.block(root, 0, false)?,
            Style::Empty => {}
            Style::Flow => {
                // Indented, a plain scalar is no document marker.
                if let Raw::String(string) = raw {
                    if self.line_start && is_marker(&self.scalar(string, false)) {
                        self.write(&[SPACE])?;
                    }
                }

                self.content(root, ROOT, false)?;
            }
        }

        self.finish(suffix)
    }

    /// Write the suffix of the document.
    fn finish(&mut self, suffix: &'a [u8]) -> Result<(), S::Error> {
        let mut lines = suffix.split(|&b| b == NEWLINE);
        let mut rest = Vec::new();

        // Text such as a `...` marker after the root goes on a line of its
        // own.
        if let Some(first) = lines.next() {
            if trim(split_comment(first).0).is_empty() {
                self.absorb_line(first, true);
            } else {
                rest.push(trim(first));
            }
        }

        if let Some(comment) = self.trailing.take() {
            if !self.line_start {
                self.write(&[SPACE])?;
            }

            self.write(comment)?;
        }

        rest.extend(lines.map(trim).filter(|line| !line.is_empty()));

        let pending = self.blanks > 0 || !self.comments.is_empty() || !rest.is_empty();

        if !(pending || suffix.contains(&NEWLINE)) {
            return Ok(());
        }

        if !self.line_start {
            self.write(self.newline)?;
        }

        for _ in 0..mem::take(&mut self.blanks) {
            self.write(self.newline)?;
        }

        for comment in mem::take(&mut self.comments).into_iter().chain(rest) {
            self.write(comment)?;
            self.write(self.newline)?;
        }

        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), S::Error> {
        if let Some(&last) = bytes.last() {
            self.out.write(bytes)?;
            self.line_start = last == NEWLINE;
        }

        Ok(())
    }

    fn spaces(&mut self, mut n: usize) -> Result<(), S::Error> {
        const SPACES: [u8; 32] = [SPACE; 32];

        while n > 0 {
            let len = n.min(SPACES.len());
            self.write(SPACES.get(..len).unwrap_or_default())?;
            n = n.saturating_sub(len);
        }

        Ok(())
    }

    fn has_pending(&self) -> bool {
        self.trailing.is_some() || !self.comments.is_empty() || self.blanks > 0
    }

    /// Take the comments in the whitespace `gap` between two nodes.
    fn absorb(&mut self, gap: &'a [u8]) {
        for (n, line) in gap.split(|&b| b == NEWLINE).enumerate() {
            self.absorb_line(line, n == 0);
        }
    }

    fn absorb_line(&mut self, line: &'a [u8], first: bool) {
        let Some(comment) = split_comment(line).1 else {
            return;
        };

        if first && !self.line_start && self.trailing.is_none() && self.comments.is_empty() {
            self.trailing = Some(comment);
        } else {
            self.comments.push(comment);
        }
    }

    /// Start a new line indented by `indent`, writing the pending comments
    /// first.
    fn newline(&mut self, indent: usize) -> Result<(), S::Error> {
        if let Some(comment) = self.trailing.take() {
            if !self.line_start {
                self.write(&[SPACE])?;
            }

            self.write(comment)?;
        }

        if !self.line_start {
            self.write(self.newline)?;
        }

        for _ in 0..mem::take(&mut self.blanks) {
            self.write(self.newline)?;
        }

        for comment in mem::take(&mut self.comments) {
            self.spaces(indent)?;
            self.write(comment)?;
            self.write(self.newline)?;
        }

        self.spaces(indent)
    }

    /// The style to write the collection `id` in.
    fn style(&self, id: Id, in_flow: bool, root: bool) -> Style {
        let (written_flow, empty) = match self.data.raw(id) {
            Raw::Mapping(m) => (m.is_flow(), m.items.is_empty()),
            Raw::Sequence(s) => (
                matches!(s.kind, raw::SequenceKind::Inline { .. }),
                s.items.is_empty(),
            ),
            _ => return Style::Flow,
        };

        if empty {
            return if written_flow {
                Style::Flow
            } else {
                Style::Empty
            };
        }

        if in_flow {
            return Style::Flow;
        }

        let flow = match self.format.layout {
            Layout::Block => false,
            Layout::Flow => !root,
            Layout::Preserve => written_flow,
        };

        // A comment on a line of its own before the collection would end up
        // after it in flow style.
        let flowable = self.flowable(id) && !has_own_line_comment(self.data.prefix(id));

        if (flow && flowable) || (written_flow && !self.blockable(id)) {
            Style::Flow
        } else {
            Style::Block
        }
    }

    /// Test if `id` can be written in flow style.
    fn flowable(&self, id: Id) -> bool {
        match self.data.raw(id) {
            Raw::Null(Null::Empty) | Raw::MappingItem(..) | Raw::SequenceItem(..) => false,
            Raw::Null(..) | Raw::Boolean(..) | Raw::Number(..) | Raw::Alias(..) => true,
            Raw::String(string) => {
                block_scalar(self.data, string).is_none()
                    && is_flow_text(&self.scalar(string, true), false)
            }
            Raw::Mapping(m) => {
                if let raw::MappingKind::Inline { suffix, .. } = m.kind {
                    if has_comment(self.data.str(suffix)) {
                        return false;
                    }
                }

                (m.is_flow() || !m.items.is_empty())
                    && m.items.iter().all(|&item| {
                        let it = self.data.mapping_item(item);

                        !has_comment(self.data.prefix(item))
                            && !has_comment(self.data.str(it.separator_prefix))
                            && !has_comment(self.data.prefix(it.value))
                            && (m.is_flow() || it.key_node.is_none())
                            && is_flow_text(&self.scalar(&it.key, true), true)
                            && (m.is_flow() || !self.scalar(&it.key, true).starts_with(b":"))
                            && (m.is_flow() || !self.is_colon_scalar(it.value))
                            && (matches!(self.data.raw(it.value), Raw::Null(Null::Empty))
                                || self.flowable(it.value))
                    })
            }
            Raw::Sequence(s) => {
                let suffix = match s.kind {
                    raw::SequenceKind::Inline { suffix, .. } => Some(suffix),
                    raw::SequenceKind::Mapping => None,
                };

                if suffix.is_some_and(|suffix| has_comment(self.data.str(suffix))) {
                    return false;
                }

                let is_flow = suffix.is_some();

                (is_flow || !s.items.is_empty())
                    && s.items.iter().all(|&item| {
                        let it = self.data.sequence_item(item);

                        !has_comment(self.data.prefix(item))
                            && !has_comment(self.data.str(it.separator_prefix))
                            && !has_comment(self.data.prefix(it.value))
                            && (is_flow || !self.is_colon_scalar(it.value))
                            && self.flowable(it.value)
                    })
            }
        }
    }

    /// Test if `id` is a scalar whose text starts with `:`, which libyaml does
    /// not read in a flow collection.
    fn is_colon_scalar(&self, id: Id) -> bool {
        matches!(self.data.raw(id), Raw::String(s) if self.scalar(s, true).starts_with(b":"))
    }

    /// Test if the flow collection `id` can be written in block style.
    fn blockable(&self, id: Id) -> bool {
        let Raw::Mapping(m) = self.data.raw(id) else {
            return true;
        };

        m.items.iter().all(|&item| {
            let key = self.scalar(&self.data.mapping_item(item).key, false);
            !key.contains(&NEWLINE) && !key.starts_with(b"?") && !key.starts_with(b"- ")
        })
    }

    /// The text of a scalar string, which is not a block scalar, inside a flow
    /// collection with `flow`.
    fn scalar(&self, string: &'a raw::String, flow: bool) -> Cow<'a, [u8]> {
        if let Some(kind) = self.requote(string, flow) {
            let mut out = Vec::new();
            let Ok(()) = raw::String::new(kind, string.id, string.id).write(self.data, &mut out);
            return Cow::Owned(out);
        }

        match string.kind {
            RawStringKind::Bare => Cow::Borrowed(self.data.str(string.id)),
            RawStringKind::Original | RawStringKind::Multiline { .. } => {
                Cow::Borrowed(self.data.str(string.original))
            }
            _ => {
                let mut out = Vec::new();
                let Ok(()) = string.write(self.data, &mut out);
                Cow::Owned(out)
            }
        }
    }

    /// The kind to write `string` as under the format's [`Quotes`], or `None`
    /// to keep its text.
    fn requote(&self, string: &raw::String, flow: bool) -> Option<RawStringKind> {
        if self.format.quotes == Quotes::Preserve {
            return None;
        }

        let value = core::str::from_utf8(self.data.str(string.id)).ok()?;

        // Only text which is known to be a quoted or plain string is
        // rewritten. Anything else, such as a plain key which reads as a
        // number, a key with properties or a block scalar, keeps its text.
        let is_string = match string.kind {
            RawStringKind::Single | RawStringKind::Double => true,
            RawStringKind::Bare => raw::is_plain_safe(value, false),
            RawStringKind::Original => {
                let text = self.data.str(string.original).trim_ascii();

                match text {
                    [q @ (b'\'' | b'"'), .., end] => q == end,
                    _ => {
                        text.first() == value.as_bytes().first() && raw::is_plain_safe(value, false)
                    }
                }
            }
            RawStringKind::Multiline { .. } => false,
        };

        if !is_string {
            return None;
        }

        let escape = value.chars().any(raw::needs_escape);

        let kind = match self.format.quotes {
            Quotes::Plain if raw::is_plain_safe(value, flow) => RawStringKind::Bare,
            Quotes::Plain | Quotes::Single if !escape => RawStringKind::Single,
            _ => RawStringKind::Double,
        };

        Some(kind)
    }

    /// Write the block collection `id` at `indent`. With `inline`, the
    /// first entry follows on the current line if no comments come before it.
    fn block(&mut self, id: Id, indent: usize, inline: bool) -> Result<(), S::Error> {
        let data = self.data;

        match data.raw(id) {
            Raw::Mapping(m) => {
                let parent = Parent {
                    indent: Some(indent),
                    original: (!m.is_flow()).then_some(m.indent),
                };

                for (n, &item) in m.items.iter().enumerate() {
                    self.absorb(data.prefix(item));
                    self.entry_start(n == 0 && inline, indent)?;

                    let it = data.mapping_item(item);
                    if self.key(it, indent, parent.original)? {
                        self.write(b":")?;
                    }

                    self.node(it.value, parent, Position::MappingValue)?;
                    self.absorb(data.str(it.separator_prefix));
                }

                if let raw::MappingKind::Inline { suffix, .. } = m.kind {
                    self.absorb(data.str(suffix));
                }
            }
            Raw::Sequence(s) => {
                let flow = match s.kind {
                    raw::SequenceKind::Inline { suffix, .. } => Some(suffix),
                    raw::SequenceKind::Mapping => None,
                };

                let parent = Parent {
                    indent: Some(indent),
                    original: flow.is_none().then_some(s.indent),
                };

                for (n, &item) in s.items.iter().enumerate() {
                    self.absorb(data.prefix(item));
                    self.entry_start(n == 0 && inline, indent)?;
                    self.write(b"-")?;

                    let it = data.sequence_item(item);
                    self.node(it.value, parent, Position::SequenceItem)?;
                    self.absorb(data.str(it.separator_prefix));
                }

                if let Some(suffix) = flow {
                    self.absorb(data.str(suffix));
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn entry_start(&mut self, inline: bool, indent: usize) -> Result<(), S::Error> {
        if inline && !self.has_pending() {
            self.write(&[SPACE])
        } else {
            self.newline(indent)
        }
    }

    /// Write the key of a block mapping entry, returning whether it is
    /// followed by a `:`.
    fn key(
        &mut self,
        item: &'a raw::MappingItem,
        indent: usize,
        original: Option<usize>,
    ) -> Result<bool, S::Error> {
        let key = self.scalar(&item.key, false);

        if item.key_node.is_none() || !key.starts_with(b"?") {
            if indent == 0 && is_marker(&key) {
                let quoted = raw::key_kind(self.data.str(item.key.id), false);
                raw::String::new(quoted, item.key.id, item.key.id)
                    .write(self.data, &mut self.out)?;
                self.line_start = false;
            } else {
                self.write(&key)?;
            }

            return Ok(true);
        }

        let separator = item.has_separator(self.data);

        // The scalar at the end of the key, if it keeps its final empty lines.
        let kept = item.key_node.and_then(|id| self.data.kept_block(id));

        // An explicit key is shifted along with its mapping, with the `:`
        // of a value on a line of its own.
        let mut lines = key.split(|&b| b == NEWLINE);

        if let Some(first) = lines.next() {
            self.write(trim_end(first))?;
        }

        let mut lines = lines.collect::<Vec<_>>();

        // The last line is the one the `:` is on.
        if separator && lines.last().is_some_and(|line| trim(line).is_empty()) {
            lines.pop();
        }

        while kept.is_none() && lines.last().is_some_and(|line| trim(line).is_empty()) {
            lines.pop();
        }

        // Empty lines can be part of a scalar.
        for line in lines {
            self.write(self.newline)?;
            self.shifted(line, original.unwrap_or(0), indent)?;
        }

        if let (Some(value), false) = (kept, separator) {
            self.blanks = final_blanks(self.data.str(value));
        }

        if separator {
            self.write(self.newline)?;
            self.spaces(indent)?;
        }

        Ok(separator)
    }

    /// Write `line` with its indentation moved from `from` to `to` columns.
    fn shifted(&mut self, line: &[u8], from: usize, to: usize) -> Result<(), S::Error> {
        let line = line.strip_suffix(b"\r").unwrap_or(line);

        // Lines of only spaces up to the indentation are empty.
        if line.len() <= from && line.iter().all(|&b| matches!(b, b' ' | b'\t')) {
            return Ok(());
        }

        let rest = match line.get(..from) {
            Some(head) if head.iter().all(|&b| b == SPACE) => line.get(from..).unwrap_or_default(),
            _ => trim_start(line),
        };

        self.spaces(to)?;
        self.write(rest)
    }

    /// Write the node `id` at `position`, with its properties and the
    /// comments before it.
    fn node(&mut self, id: Id, parent: Parent, position: Position) -> Result<(), S::Error> {
        let data = self.data;
        let prefix = data.prefix(id);
        let properties = properties(prefix);
        let mut lead = position != Position::Flow;

        for token in &properties {
            if lead {
                self.write(&[SPACE])?;
            }

            self.write(token)?;
            lead = true;
        }

        self.absorb(prefix);

        let raw = data.raw(id);
        let base = parent.indent.unwrap_or(0);

        let nested = match position {
            Position::SequenceItem => Some(base.saturating_add(2)),
            Position::MappingValue => Some(base.saturating_add(self.format.indent)),
            Position::Flow | Position::FlowValue => None,
        };

        let style = match raw {
            Raw::Mapping(..) | Raw::Sequence(..) => {
                let in_flow = matches!(position, Position::Flow | Position::FlowValue);
                self.style(id, in_flow, false)
            }
            raw if is_empty_null(data, raw) => Style::Empty,
            Raw::String(string) if block_scalar(data, string).is_some() => {
                self.write(&[SPACE])?;
                return self.content(id, parent, false);
            }
            _ => Style::Flow,
        };

        match style {
            Style::Empty => {}
            Style::Flow => {
                // Comments between an indicator and the value stay there,
                // with the value on the next line.
                match nested {
                    Some(indent) if self.has_pending() => self.newline(indent)?,
                    _ if lead => self.write(&[SPACE])?,
                    _ => {}
                }

                if matches!(raw, Raw::Mapping(..) | Raw::Sequence(..)) {
                    self.flow(id, parent, position == Position::Flow)?;
                } else {
                    let in_flow = matches!(position, Position::Flow | Position::FlowValue);
                    self.content(id, parent, in_flow)?;
                }
            }
            Style::Block => {
                let (indent, inline) = if position == Position::SequenceItem {
                    (base.saturating_add(2), properties.is_empty())
                } else if matches!(raw, Raw::Sequence(..)) && !self.format.indent_sequences {
                    (base, false)
                } else {
                    (base.saturating_add(self.format.indent), false)
                };

                self.block(id, indent, inline)?;
            }
        }

        Ok(())
    }

    /// Write a node which is written in flow style, inside a flow collection
    /// with `in_flow`.
    fn content(&mut self, id: Id, parent: Parent, in_flow: bool) -> Result<(), S::Error> {
        let data = self.data;

        match data.raw(id) {
            Raw::Null(Null::Empty) | Raw::MappingItem(..) | Raw::SequenceItem(..) => {}
            Raw::Null(Null::Keyword(string)) => self.write(data.str(*string))?,
            Raw::Null(Null::Tilde) => self.write(b"~")?,
            Raw::Boolean(raw) => self.write(data.str(raw.string))?,
            Raw::Number(raw) => self.write(data.str(raw.string))?,
            Raw::Alias(raw) => {
                self.write(b"*")?;
                self.write(data.str(raw.name))?;
            }
            Raw::String(string) => {
                if let Some((header, body)) = block_scalar(data, string) {
                    self.block_scalar(string, header, body, parent)?;
                } else {
                    let text = self.scalar(string, in_flow);
                    let indent = parent
                        .indent
                        .map_or(self.format.indent, |p| p.saturating_add(self.format.indent));
                    self.multiline(&text, indent)?;
                }
            }
            Raw::Mapping(..) | Raw::Sequence(..) => self.flow(id, parent, false)?,
        }

        Ok(())
    }

    /// Write a flow scalar, putting its continuation lines at `indent`.
    fn multiline(&mut self, text: &[u8], indent: usize) -> Result<(), S::Error> {
        let mut lines = text.split(|&b| b == NEWLINE);

        if let Some(first) = lines.next() {
            self.write(first.strip_suffix(b"\r").unwrap_or(first))?;
        }

        for line in lines {
            self.write(self.newline)?;
            let line = trim_start(line.strip_suffix(b"\r").unwrap_or(line));

            if !line.is_empty() {
                self.spaces(indent)?;
                self.write(line)?;
            }
        }

        Ok(())
    }

    fn block_scalar(
        &mut self,
        string: &raw::String,
        header: &'a [u8],
        body: &'a [u8],
        parent: Parent,
    ) -> Result<(), S::Error> {
        let digit = header
            .iter()
            .find(|b| b.is_ascii_digit())
            .map(|&b| usize::from(b.wrapping_sub(b'0')));

        let mut lines = body.split(|&b| b == NEWLINE);
        let rest = trim_end(lines.next().unwrap_or_default());

        let (from, to) = if let Some(d) = digit {
            (
                parent.original.map_or(d, |p| p.saturating_add(d)),
                parent.indent.map_or(d, |p| p.saturating_add(d)),
            )
        } else {
            let from = body
                .split(|&b| b == NEWLINE)
                .skip(1)
                .find(|line| line.iter().any(|&b| !matches!(b, SPACE | b'\r')))
                .map_or(0, |line| line.iter().take_while(|&&b| b == SPACE).count());

            let to = match parent.indent {
                Some(p) => p.saturating_add(self.format.indent),
                None => from,
            };

            (from, to)
        };

        self.write(header)?;

        if !rest.is_empty() {
            self.write(rest)?;
        }

        // The header line is the only place a comment can go before the
        // content of the block.
        if let Some(comment) = self.trailing.take() {
            if rest.is_empty() {
                self.write(&[SPACE])?;
                self.write(comment)?;
            } else {
                self.comments.insert(0, comment);
            }
        }

        for line in lines {
            self.write(self.newline)?;
            self.shifted(line, from, to)?;
        }

        if header.contains(&b'+') {
            self.blanks = final_blanks(self.data.str(string.id));
        }

        Ok(())
    }

    /// Write the collection `id` in flow style.
    ///
    /// With `pair`, the collection is an item of a flow sequence, where a
    /// single pair needs no braces.
    fn flow(&mut self, id: Id, parent: Parent, pair: bool) -> Result<(), S::Error> {
        let data = self.data;

        match data.raw(id) {
            Raw::Mapping(m) => {
                // A single pair in a flow sequence keeps going without
                // braces, anything else written in flow style needs them.
                let braces = !(pair && matches!(m.kind, raw::MappingKind::Pair)) || m.has_braces();

                if braces {
                    self.write(b"{")?;
                }

                for (n, &item) in m.items.iter().enumerate() {
                    self.absorb(data.prefix(item));

                    if n > 0 {
                        self.write(b", ")?;
                    }

                    let it = data.mapping_item(item);
                    let key = self.scalar(&it.key, true);
                    self.write(&key)?;

                    if it.has_separator(data) {
                        self.write(b":")?;
                        self.node(it.value, parent, Position::FlowValue)?;

                        // libyaml needs a space between a `:` or a tag and
                        // what follows an empty value.
                        if is_empty_null(data, data.raw(it.value)) {
                            self.write(&[SPACE])?;
                        }
                    } else {
                        self.absorb(data.prefix(it.value));
                    }

                    self.absorb(data.str(it.separator_prefix));
                }

                if let raw::MappingKind::Inline { suffix, .. } = m.kind {
                    self.absorb(data.str(suffix));
                }

                if braces {
                    self.write(b"}")?;
                }
            }
            Raw::Sequence(s) => {
                self.write(b"[")?;

                for (n, &item) in s.items.iter().enumerate() {
                    self.absorb(data.prefix(item));

                    if n > 0 {
                        self.write(b", ")?;
                    }

                    let it = data.sequence_item(item);
                    self.node(it.value, parent, Position::Flow)?;

                    if is_empty_null(data, data.raw(it.value)) {
                        self.write(&[SPACE])?;
                    }

                    self.absorb(data.str(it.separator_prefix));
                }

                if let raw::SequenceKind::Inline { suffix, .. } = s.kind {
                    self.absorb(data.str(suffix));
                }

                self.write(b"]")?;
            }
            _ => {}
        }

        Ok(())
    }
}

/// Write the text after the last document of a stream, without trailing
/// whitespace on its lines.
fn write_trimmed<S>(sink: &mut S, text: &[u8], newline: &[u8]) -> Result<(), S::Error>
where
    S: Sink,
{
    for line in trim_lines(text) {
        sink.write(line)?;
        sink.write(newline)?;
    }

    Ok(())
}

/// The lines of `text` without trailing whitespace, and without the empty
/// lines at its end.
fn trim_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut lines = text
        .split(|&b| b == NEWLINE)
        .map(trim_end)
        .collect::<Vec<_>>();

    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }

    lines
}

/// The number of empty lines at the end of a keeping block scalar.
fn final_blanks(value: &[u8]) -> usize {
    let breaks = value.iter().rev().take_while(|&&b| b == NEWLINE).count();

    if value.len() > breaks {
        breaks.saturating_sub(1)
    } else {
        breaks
    }
}

fn ends_in_comment(lines: &[&[u8]]) -> bool {
    lines
        .last()
        .is_some_and(|line| split_comment(line).1.is_some())
}

/// The header of a block scalar, such as `|-`, and the text after it.
fn block_scalar<'a>(data: &'a Data, string: &raw::String) -> Option<(&'a [u8], &'a [u8])> {
    let block = BlockScalar::of(data, string)?;
    let text: &[u8] = data.str(string.original);

    match string.kind {
        RawStringKind::Multiline { prefix } => Some((data.str(prefix), text)),
        _ => text.split_at_checked(block.header),
    }
}

/// Test if a line which starts with `text` starts or ends a document.
fn is_marker(text: &[u8]) -> bool {
    matches!(text, [b'-', b'-', b'-', rest @ ..] | [b'.', b'.', b'.', rest @ ..]
        if rest.first().is_none_or(u8::is_ascii_whitespace))
}

/// Test if a scalar written as `text` reads the same inside a flow
/// collection.
fn is_flow_text(text: &[u8], key: bool) -> bool {
    if text.contains(&NEWLINE) {
        return false;
    }

    if matches!(text.first(), Some(b'"' | b'\'')) {
        return true;
    }

    if key && text.starts_with(b"?") {
        return false;
    }

    !text
        .iter()
        .any(|b| matches!(b, b',' | b'[' | b']' | b'{' | b'}'))
        && !text.windows(2).any(|w| w == b": ")
        && !text.ends_with(b":")
}

/// Split a line of whitespace into its text and its comment, if any.
fn split_comment(line: &[u8]) -> (&[u8], Option<&[u8]>) {
    let mut after_space = true;

    for (n, &b) in line.iter().enumerate() {
        if b == b'#' && after_space {
            let comment = line.get(n..).map(trim_end);
            return (line.get(..n).unwrap_or_default(), comment);
        }

        after_space = matches!(b, b' ' | b'\t');
    }

    (line, None)
}

fn has_own_line_comment(gap: &[u8]) -> bool {
    gap.split(|&b| b == NEWLINE)
        .skip(1)
        .any(|line| split_comment(line).1.is_some())
}

fn has_comment(gap: &[u8]) -> bool {
    gap.split(|&b| b == NEWLINE)
        .any(|line| split_comment(line).1.is_some())
}

/// Test if `raw` is a null without any text, which may still have properties.
fn is_empty_null(data: &Data, raw: &Raw) -> bool {
    match raw {
        Raw::Null(Null::Empty) => true,
        Raw::Null(Null::Keyword(string)) => data.str(*string).is_empty(),
        _ => false,
    }
}

/// The node properties in the prefix of a value.
///
/// Other text, such as a `---` marker, resets what has been read so far.
fn properties(prefix: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();

    for line in prefix.split(|&b| b == NEWLINE) {
        let tokens = split_comment(line)
            .0
            .split(|b| matches!(b, b' ' | b'\t' | b'\r'))
            .filter(|token| !token.is_empty());

        for token in tokens {
            if matches!(token.first(), Some(b'&' | b'!')) {
                out.push(token);
            } else {
                out.clear();
            }
        }
    }

    out
}

fn trim(bytes: &[u8]) -> &[u8] {
    trim_start(trim_end(bytes))
}

fn trim_start(bytes: &[u8]) -> &[u8] {
    let n = bytes
        .iter()
        .take_while(|b| matches!(b, b' ' | b'\t' | b'\r'))
        .count();
    bytes.get(n..).unwrap_or_default()
}

fn trim_end(bytes: &[u8]) -> &[u8] {
    let n = bytes
        .iter()
        .rev()
        .take_while(|b| matches!(b, b' ' | b'\t' | b'\r'))
        .count();
    bytes
        .get(..bytes.len().saturating_sub(n))
        .unwrap_or_default()
}
