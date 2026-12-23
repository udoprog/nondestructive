use core::{array, iter, mem};

use alloc::vec::Vec;

use crate::yaml::data::{Data, Id, StringId};
use crate::yaml::error::{Error, ErrorKind};
use crate::yaml::number;
use crate::yaml::raw::{self, Raw};
use crate::yaml::{Document, Stream};

type Result<T, E = Error> = core::result::Result<T, E>;

const EOF: u8 = b'\0';

/// Values inside of more collections than this are rejected rather than
/// risking the stack.
const MAX_DEPTH: usize = 128;

/// Ascii whitespace matching.
macro_rules! other_ws {
    ($($pat:pat_param)|*) => {
        b'\t' | b'\x0C' | b'\r' | raw::SPACE $(| $pat)*
    };
}

macro_rules! ws {
    ($($pat:pat_param)|*) => {
        other_ws!(raw::NEWLINE $(| $pat)*)
    };
}

/// Whitespace, a flow indicator or end of input.
macro_rules! ws_or_flow {
    () => {
        ws!(b',' | b'[' | b']' | b'{' | b'}' | EOF)
    };
}

#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools)]
struct State {
    prefix: StringId,
    parent: Option<Id>,
    inline: bool,
    tabular: bool,
    parent_indent: Option<usize>,
    /// The value is an item of a block sequence.
    sequence: bool,
    /// The value follows a `-`, `?` or explicit `:` indicator on its line, so
    /// it may be a compact block collection.
    compact: bool,
}

impl State {
    #[inline]
    fn new(prefix: StringId) -> Self {
        Self {
            prefix,
            parent: None,
            inline: false,
            tabular: false,
            parent_indent: None,
            sequence: false,
            compact: false,
        }
    }

    #[inline]
    fn with_parent(self, parent: Id) -> Self {
        Self {
            parent: Some(parent),
            ..self
        }
    }

    #[inline]
    fn with_inline(self) -> Self {
        Self {
            inline: true,
            ..self
        }
    }

    #[inline]
    fn with_tabular(self) -> Self {
        Self {
            tabular: true,
            ..self
        }
    }

    #[inline]
    fn with_parent_indent(self, indent: usize) -> Self {
        Self {
            parent_indent: Some(indent),
            ..self
        }
    }

    #[inline]
    fn with_sequence(self) -> Self {
        Self {
            sequence: true,
            ..self
        }
    }

    #[inline]
    fn with_compact(self) -> Self {
        Self {
            compact: true,
            ..self
        }
    }
}

/// A value with node properties but no content, and its trailing whitespace.
type Empty = (Id, Option<StringId>);

/// Node properties written on the same line as the content they precede.
struct LineProperties {
    /// Where the properties start.
    start: usize,
    /// The prefix of the value, up to `start`.
    prefix: StringId,
}

/// A parsed key of a block mapping entry.
struct Key {
    /// The key as text, written verbatim.
    string: raw::String,
    /// The key as a node, see [`raw::MappingItem::key_node`].
    node: Option<Id>,
    /// Whitespace after an explicit key with no `:` value, which is left at
    /// the start of the next line. `None` when the cursor is at the `:`.
    no_value: Option<StringId>,
    /// The key was written with a `?` indicator.
    explicit: bool,
}

impl Key {
    fn text(string: raw::String) -> Self {
        Self {
            string,
            node: None,
            no_value: None,
            explicit: false,
        }
    }
}

/// A parsed key of a flow entry.
struct FlowKey {
    /// The key as text, written verbatim.
    string: raw::String,
    /// Where the properties of the key start, which are before `start`.
    props: usize,
    /// Where the text of the key starts, after any `?` indicator.
    start: usize,
    /// The cursor is at the `:` of its value.
    separator: bool,
}

/// How a parsed document ended.
struct DocumentEnd {
    /// The document has an explicit start or any content.
    present: bool,
    /// The document was closed with `...`.
    ended: bool,
}

/// Block scalar chomping.
#[derive(Clone, Copy)]
enum Chomp {
    Strip,
    Clip,
    Keep,
}

/// A YAML parser.
#[derive(Clone)]
pub(crate) struct Parser<'a> {
    scratch: Vec<u8>,
    data: Data,
    input: &'a [u8],
    /// Where the text starts, after any byte order mark.
    begin: usize,
    n: usize,
    /// The named tag handles (`!name!`) declared by `%TAG` directives of the
    /// current document.
    handles: Vec<&'a [u8]>,
    /// How many collections the cursor is inside of.
    depth: usize,
    /// The first line of the input ends in `\r\n`.
    crlf: bool,
}

impl<'a> Parser<'a> {
    /// Construct a new default parser.
    pub(crate) fn new(input: &'a [u8]) -> Self {
        let begin = if input.starts_with(raw::BOM) {
            raw::BOM.len()
        } else {
            0
        };

        Self {
            scratch: Vec::new(),
            data: Data::default(),
            input,
            begin,
            n: begin,
            handles: Vec::new(),
            depth: 0,
            crlf: memchr::memchr(raw::NEWLINE, input)
                .and_then(|n| input.get(..n))
                .is_some_and(|line| line.ends_with(b"\r")),
        }
    }

    /// Enter a collection.
    fn enter(&mut self) {
        self.depth = self.depth.wrapping_add(1);
    }

    /// Check that the values of the collection which was entered last are not
    /// too deep. Its first token is written from `start` to `end`.
    fn check_depth(&self, start: usize, end: usize) -> Result<()> {
        if self.depth > MAX_DEPTH {
            return Err(Error::new(start..end, ErrorKind::TooDeep));
        }

        Ok(())
    }

    /// Enter a block mapping or a pair, with the cursor after its first key,
    /// which starts at `start`, or at the indicator the key starts with.
    fn enter_at_key(&mut self, start: usize) -> Result<()> {
        self.enter();
        let len = trim_end(self.string(start)).len().max(1);
        self.check_depth(start, start.wrapping_add(len))
    }

    /// Leave a collection entered through [`Parser::enter`].
    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Parse a single document, which must span the whole input.
    pub(crate) fn parse(mut self) -> Result<Document> {
        let (document, _) = self.document(self.begin)?;

        if !self.is_eof() {
            return Err(Error::new(self.n..self.input.len(), ErrorKind::ExpectedEof));
        }

        Ok(document)
    }

    /// Parse a stream of documents.
    pub(crate) fn parse_stream(mut self) -> Result<Stream> {
        let mut documents = Vec::new();
        // Where the next document starts, including any text before it which
        // forms no document of its own.
        let mut start = self.begin;

        while !self.is_eof() {
            let before = self.n;
            let (document, end) = self.document(start)?;

            if end.present {
                documents.push(document);
                start = self.n;
            }

            if self.is_eof() {
                break;
            }

            if self.n == before || (!end.ended && !self.at_document_marker(b'-')) {
                return Err(Error::new(
                    self.n..self.input.len(),
                    ErrorKind::ExpectedDocumentEnd,
                ));
            }
        }

        if documents.is_empty() {
            start = 0;
        }

        let suffix = self.input.get(start..).unwrap_or_default().to_vec();
        Ok(Stream::from_parsed(documents, suffix))
    }

    /// Parse the next document, whose prefix starts at `start`.
    fn document(&mut self, start: usize) -> Result<(Document, DocumentEnd)> {
        self.data.bom = start > 0 && start == self.begin;
        self.data.crlf = self.crlf;
        let (prefix, explicit) = self.start_of_document(start)?;

        let (root, ws) = self.value(&State::new(prefix).with_tabular())?;

        let mut suffix = ws.map(|ws| self.data.str(ws).to_vec()).unwrap_or_default();
        let rest = self.n;
        self.ws();

        let mut ended = false;

        while self.at_document_marker(b'.') {
            self.bump(3);

            // Only a comment may follow a document end marker on its line.
            if !self.is_eol() {
                self.skip_ws();
                return Err(Error::new(
                    self.n..self.input.len(),
                    ErrorKind::ExpectedDocumentEnd,
                ));
            }

            self.ws();
            ended = true;
        }

        suffix.extend_from_slice(self.string(rest));
        let suffix = self.data.insert_str(suffix);

        let present = explicit || !matches!(self.data.raw(root), Raw::Null(raw::Null::Empty));
        let document = Document::from_parsed(suffix, root, mem::take(&mut self.data));
        Ok((document, DocumentEnd { present, ended }))
    }

    /// Process directives and the `---` document start marker, returning the
    /// prefix of the root value from `start` and whether a marker was found.
    ///
    /// Everything up to the root value is kept verbatim as its prefix so that
    /// the header round-trips. Directives must be followed by `---`.
    fn start_of_document(&mut self, start: usize) -> Result<(StringId, bool)> {
        self.ws();
        let mut explicit = false;
        let mut directives = None;
        let mut version = false;
        self.handles.clear();

        loop {
            match self.peek() {
                [b'%', _, _] => {
                    let line = self.n;
                    directives.get_or_insert(line);
                    self.find(raw::NEWLINE);

                    let parts = self
                        .string(line)
                        .split(|&b| matches!(b, other_ws!()))
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>();

                    match parts.as_slice() {
                        [b"%TAG", handle, ..] => {
                            self.handles.push(handle);
                        }
                        [b"%YAML", rest @ ..] => {
                            let valid = match rest {
                                [version] | [version, [b'#', ..], ..] => is_version(version),
                                _ => false,
                            };

                            if !valid || mem::replace(&mut version, true) {
                                let end = line.wrapping_add(trim_end(self.string(line)).len());
                                return Err(Error::new(line..end, ErrorKind::BadDirective));
                            }
                        }
                        _ => {}
                    }

                    self.ws();
                }
                _ if self.at_document_marker(b'-') => {
                    self.bump(3);
                    self.ws();
                    explicit = true;
                    break;
                }
                _ => {
                    if let Some(line) = directives {
                        return Err(Error::new(line..self.n, ErrorKind::ExpectedDocumentStart));
                    }

                    break;
                }
            }
        }

        Ok((self.data.insert_str(self.string(start)), explicit))
    }

    /// Test if the cursor is at a `---` (for `-`) or `...` (for `.`) marker
    /// at the start of a line.
    fn at_document_marker(&self, c: u8) -> bool {
        self.at_line_start()
            && matches!(self.peek(), [a, b, d, ws!(EOF)] if a == c && b == c && d == c)
    }

    fn at_line_start(&self) -> bool {
        self.n == self.begin || self.input.get(self.n.wrapping_sub(1)) == Some(&raw::NEWLINE)
    }

    /// Test if the cursor is at any document marker at the start of a line.
    fn at_any_document_marker(&self) -> bool {
        self.at_document_marker(b'-') || self.at_document_marker(b'.')
    }

    /// The position where the line holding `at` starts.
    fn line_start_of(&self, at: usize) -> usize {
        let before = self.input.get(..at).unwrap_or_default();
        memchr::memrchr(raw::NEWLINE, before).map_or(self.begin, |n| n.wrapping_add(1))
    }

    /// Check that a block collection starting at `start` begins its line,
    /// indented by spaces, or follows a `-`, `?` or explicit `:` indicator
    /// when `s` allows a compact collection.
    fn check_block_start(&self, s: &State, start: usize) -> Result<()> {
        let line = self.line_start_of(start);
        let before = self.input.get(line..start).unwrap_or_default();

        if before.iter().all(|&b| b == raw::SPACE) {
            return Ok(());
        }

        if before.iter().all(|&b| matches!(b, raw::SPACE | b'\t')) {
            return Err(Error::new(line..start, ErrorKind::BadIndentation));
        }

        if s.compact && matches!(trim_end(before).last(), Some(b'-' | b'?' | b':')) {
            return Ok(());
        }

        let rest = self.input.get(start..).unwrap_or_default();
        let len = memchr::memchr(raw::NEWLINE, rest).unwrap_or(rest.len());
        let end = start.wrapping_add(trim_end(rest.get(..len).unwrap_or_default()).len());
        Err(Error::new(start..end, ErrorKind::UnexpectedBlockCollection))
    }

    /// Check that the next entry of a block collection, at the cursor, is
    /// indented by spaces only.
    fn check_entry_indent(&self) -> Result<()> {
        let line = self.line_start_of(self.n);
        let before = self.input.get(line..self.n).unwrap_or_default();

        if memchr::memchr(b'\t', before).is_some() {
            return Err(Error::new(line..self.n, ErrorKind::BadIndentation));
        }

        Ok(())
    }

    /// Check the continuation lines of a quoted scalar or flow collection in
    /// block context written from `start` to `end`: they may hold no
    /// document marker and must be indented deeper than `parent_indent`.
    fn check_flow_lines(
        &self,
        start: usize,
        end: usize,
        parent_indent: Option<usize>,
    ) -> Result<()> {
        let text = self.input.get(start..end).unwrap_or_default();
        let mut at = start;

        for (n, line) in text.split(|&b| b == raw::NEWLINE).enumerate() {
            let line_start = at;
            at = at.wrapping_add(line.len()).wrapping_add(1);

            if n == 0 {
                continue;
            }

            if matches!(line, [b'-', b'-', b'-', ..] | [b'.', b'.', b'.', ..])
                && matches!(line.get(3).copied().unwrap_or(EOF), ws!(EOF))
            {
                return Err(Error::new(
                    line_start..line_start.wrapping_add(3),
                    ErrorKind::UnexpectedDocumentMarker,
                ));
            }

            let spaces = line.iter().take_while(|&&b| b == raw::SPACE).count();
            let ws = line
                .iter()
                .take_while(|&&b| matches!(b, other_ws!()))
                .count();

            if ws == line.len() {
                continue;
            }

            if parent_indent.is_some_and(|p| spaces <= p) {
                return Err(Error::new(
                    line_start..line_start.wrapping_add(ws),
                    ErrorKind::BadIndentation,
                ));
            }
        }

        Ok(())
    }

    /// Check that no comment directly follows the token before the cursor.
    fn check_comment(&self) -> Result<()> {
        if self.peek1() == b'#' {
            return Err(Error::new(
                self.n..self.n.wrapping_add(1),
                ErrorKind::BadComment,
            ));
        }

        Ok(())
    }

    /// Check that the node properties from `start` to `end` hold at most one
    /// anchor and one tag.
    fn check_duplicate_properties(&self, start: usize, end: usize) -> Result<()> {
        let mut anchor = false;
        let mut tag = false;
        let mut n = start;

        while n < end {
            let rest = self.input.get(n..end).unwrap_or_default();

            match rest.first() {
                Some(b'#') => {
                    let len = memchr::memchr(raw::NEWLINE, rest).unwrap_or(rest.len());
                    n = n.wrapping_add(len);
                }
                Some(&b @ (b'&' | b'!')) => {
                    let len = rest.iter().take_while(|&&b| !matches!(b, ws!())).count();
                    let seen = if b == b'&' { &mut anchor } else { &mut tag };

                    if mem::replace(seen, true) {
                        return Err(Error::new(
                            n..n.wrapping_add(len),
                            ErrorKind::DuplicateProperty,
                        ));
                    }

                    n = n.wrapping_add(len);
                }
                _ => n = n.wrapping_add(1),
            }
        }

        Ok(())
    }

    /// Test if eof.
    fn is_eof(&self) -> bool {
        self.n == self.input.len()
    }

    /// Peek the next value.
    fn peek1(&self) -> u8 {
        let [a] = self.peek();
        a
    }

    /// Peek the next `N` values.
    fn peek<const N: usize>(&self) -> [u8; N] {
        array::from_fn(|n| {
            self.input
                .get(self.n.wrapping_add(n))
                .copied()
                .unwrap_or(EOF)
        })
    }

    /// Bump `n` bytes of input.
    fn bump(&mut self, n: usize) {
        self.n = self.n.wrapping_add(n).min(self.input.len());
    }

    /// Get the current back span.
    fn span_back(&self, string: StringId) -> usize {
        let len = self.data.str(string).len();
        self.n.saturating_sub(len)
    }

    /// Get a string from the given starting position to current cursor
    /// location.
    fn string(&self, start: usize) -> &'a [u8] {
        self.input.get(start..self.n).unwrap_or_default()
    }

    /// Find the given character.
    fn find(&mut self, a: u8) {
        let input = self.input.get(self.n..).unwrap_or_default();

        if let Some(n) = memchr::memchr(a, input) {
            self.bump(n);
        } else {
            self.n = self.input.len();
        }
    }

    /// Find the given character.
    fn find2(&mut self, a: u8, b: u8) {
        let input = self.input.get(self.n..).unwrap_or_default();

        if let Some(n) = memchr::memchr2(a, b, input) {
            self.bump(n);
        } else {
            self.n = self.input.len();
        }
    }

    /// Test if the cursor follows whitespace, so that a `#` there starts a
    /// comment.
    fn follows_ws(&self) -> bool {
        matches!(
            self.input.get(self.n.wrapping_sub(1)),
            Some(&(raw::SPACE | b'\t' | raw::NEWLINE))
        )
    }

    /// Advance to the end of a plain scalar's line: a line break, end of
    /// input or the `#` of a comment. Returns `true` at a comment.
    fn plain_line_end(&mut self) -> bool {
        loop {
            self.find2(b'#', raw::NEWLINE);

            match self.peek1() {
                b'#' if self.follows_ws() => return true,
                b'#' => self.bump(1),
                _ => return false,
            }
        }
    }

    /// Consume whitespace.
    fn ws_nl(&mut self) -> (StringId, u32) {
        let start = self.n;
        let mut nl = 0u32;

        loop {
            match self.peek1() {
                b'#' => {
                    self.find(raw::NEWLINE);
                }
                ws!() => {}
                _ => break,
            }

            nl = nl.wrapping_add(u32::from(matches!(self.peek1(), raw::NEWLINE)));
            self.bump(1);
        }

        (self.data.insert_str(self.string(start)), nl)
    }

    /// Consume whitespace.
    fn ws(&mut self) -> StringId {
        self.ws_nl().0
    }

    /// Skip whitespace and comments without recording them.
    fn skip_ws(&mut self) {
        loop {
            match self.peek1() {
                b'#' => self.find(raw::NEWLINE),
                ws!() => self.bump(1),
                _ => break,
            }
        }
    }

    /// Consume the node properties (`&anchor` and `!tag`) on the current line
    /// along with the spaces between them, returning the end of the last one.
    ///
    /// A tag with a named handle (`!name!suffix`) which no `%TAG` directive of
    /// the document declares is an error.
    fn line_properties(&mut self) -> Result<Option<usize>> {
        let mut end = None;

        loop {
            let start = self.n;
            let mut verbatim = false;

            match self.peek() {
                [b'&', ws_or_flow!()] => break,
                [b'!', b'<'] => {
                    self.find(b'>');
                    self.bump(1);
                    verbatim = true;
                }
                [b'&' | b'!', _] => {
                    self.bump(1);
                }
                _ => break,
            }

            while !matches!(self.peek1(), ws_or_flow!()) {
                self.bump(1);
            }

            if !verbatim {
                self.check_tag_handle(start)?;
            }

            end = Some(self.n);

            while matches!(self.peek1(), raw::SPACE | b'\t') {
                self.bump(1);
            }
        }

        if let Some(end) = end {
            self.n = end;
        }

        Ok(end)
    }

    /// Check that the named handle of a tag from `start` to the cursor, if it
    /// has one, is declared.
    fn check_tag_handle(&self, start: usize) -> Result<()> {
        let tag = self.string(start);

        let Some(rest) = tag.strip_prefix(b"!") else {
            return Ok(());
        };

        let Some(n) = memchr::memchr(b'!', rest) else {
            return Ok(());
        };

        let Some(handle) = tag.get(..n.wrapping_add(2)) else {
            return Ok(());
        };

        if handle == b"!!" || self.handles.contains(&handle) {
            return Ok(());
        }

        Err(Error::new(
            start..start.wrapping_add(handle.len()),
            ErrorKind::UndeclaredTagHandle,
        ))
    }

    /// Consume an alias name after its `*`.
    fn alias(&mut self) -> Raw {
        self.bump(1);
        let start = self.n;

        while !matches!(self.peek1(), ws_or_flow!()) {
            self.bump(1);
        }

        let name = self.data.insert_str(self.string(start));
        Raw::Alias(raw::Alias { name })
    }

    /// Give a key the node properties which start at `start` on its line,
    /// keeping them in its original text.
    fn key_with_properties(&mut self, start: usize, key: &raw::String) -> raw::String {
        let original = self.data.insert_str(self.string(start));
        raw::String::new(raw::RawStringKind::Original, key.id, original)
    }

    /// Build an implicit block key from `string`, which starts at `start`,
    /// with the properties starting at `props` on its line.
    ///
    /// A key with properties, or one which is an alias, also gets a node.
    fn implicit_key(&mut self, props: Option<usize>, start: usize, string: &raw::String) -> Key {
        let props = props.unwrap_or(start);

        let Some(node) = self.key_node(props, start, string.id) else {
            return Key::text(string.clone());
        };

        let string = if props == start {
            string.clone()
        } else {
            self.key_with_properties(props, string)
        };

        Key {
            string,
            node: Some(node),
            no_value: None,
            explicit: false,
        }
    }

    /// Construct the node of a key with the text `string` starting at `start`,
    /// if it has properties, which start at `props`, or is an alias.
    fn key_node(&mut self, props: usize, start: usize, string: StringId) -> Option<Id> {
        let alias = self.input.get(start) == Some(&b'*');

        if props == start && !alias {
            return None;
        }

        let prefix = self
            .data
            .insert_str(self.input.get(props..start).unwrap_or_default());

        let raw = if alias {
            let name = self.data.str(string).get(1..).unwrap_or_default().to_vec();
            let name = self.data.insert_str(trim_end(&name));
            Raw::Alias(raw::Alias { name })
        } else {
            Raw::String(raw::String::new(raw::RawStringKind::Bare, string, string))
        };

        Some(self.data.insert(raw, prefix, None))
    }

    /// Construct the block mapping starting with `key`, which starts at
    /// `start` unless it has properties on its line.
    fn block_mapping(
        &mut self,
        s: &State,
        start: usize,
        key: &raw::String,
        props: Option<&LineProperties>,
    ) -> Result<(Id, Option<StringId>)> {
        self.check_block_start(s, props.map_or(start, |p| p.start))?;

        if let Some(props) = props {
            let key = self.implicit_key(Some(props.start), start, key);
            let s = State {
                prefix: props.prefix,
                ..*s
            };
            return self.mapping(&s, props.start, Some(key));
        }

        let key = self.implicit_key(None, start, key);
        self.mapping(s, start, Some(key))
    }

    /// Parse an explicit block key at its `?` indicator, for a mapping at
    /// `indent`.
    ///
    /// The cursor is left at the `:` of its value, or at the start of the
    /// next line if it has none.
    fn explicit_key(&mut self, indent: usize) -> Result<Key> {
        let start = self.n;
        self.bump(1);
        let prefix = self.ws();

        if self.tab_before_collection(prefix) {
            return Err(Error::new(start..self.n, ErrorKind::BadMappingSeparator));
        }

        let (node, ws) = if self.is_empty_value(prefix, indent, false) {
            let separator = self.data.insert_str("");
            let node = self
                .data
                .insert(Raw::Null(raw::Null::Empty), separator, None);
            (node, Some(prefix))
        } else {
            self.value(
                &State::new(prefix)
                    .with_tabular()
                    .with_parent_indent(indent)
                    .with_compact(),
            )?
        };

        let ws = ws.unwrap_or_else(|| self.ws());
        let end = self.n.saturating_sub(self.data.str(ws).len());

        let content = start
            .saturating_add(1)
            .saturating_add(self.data.prefix(node).len());

        let id = match self.data.raw(node) {
            Raw::String(string) => string.id,
            Raw::Null(raw::Null::Empty) => self.data.insert_str(""),
            _ => {
                let text = self.input.get(content..end).unwrap_or_default();
                self.data.insert_str(trim(text))
            }
        };

        let has_value =
            !self.is_eof() && self.indent() == indent && matches!(self.peek(), [b':', ws!(EOF)]);

        let (end, key_only) = if has_value {
            (self.n, None)
        } else {
            (end, Some(ws))
        };

        let original = self
            .data
            .insert_str(self.input.get(start..end).unwrap_or_default());

        Ok(Key {
            string: raw::String::new(raw::RawStringKind::Original, id, original),
            node: Some(node),
            no_value: key_only,
            explicit: true,
        })
    }

    /// Test if a block collection follows on the line of the separation
    /// whitespace `ws` after a `?` or `:` indicator, while `ws` holds a tab,
    /// which may not indent a block collection.
    fn tab_before_collection(&self, ws: StringId) -> bool {
        let ws = self.data.str(ws);

        memchr::memchr(b'\t', ws).is_some()
            && memchr::memchr(raw::NEWLINE, ws).is_none()
            && (matches!(self.peek(), [b'-', ws!(EOF)]) || self.line_has_key())
    }

    /// Consume the node properties of a value whose prefix `s.prefix` has
    /// just been read.
    ///
    /// Properties on lines of their own belong to the value and are added to
    /// its prefix. Properties on the line of its content are returned
    /// separately, since they belong to the first key instead if the value
    /// turns out to be a block mapping. Returns `Err` with the value if it is
    /// empty apart from its properties.
    fn value_properties(
        &mut self,
        s: &State,
    ) -> Result<Result<(State, Option<LineProperties>), Empty>> {
        let start = self.span_back(s.prefix);
        let first = self.n;
        let mut end = None;
        let mut line = None;

        loop {
            let begin = self.n;

            // Properties on a later line belong to the value only when
            // indented deeper than its parent.
            if end.is_some() && !s.inline && s.parent_indent.is_some_and(|p| self.indent() <= p) {
                break;
            }

            let Some(props_end) = self.line_properties()? else {
                break;
            };

            end = Some(props_end);
            self.skip_ws();

            let ws = self.input.get(props_end..self.n).unwrap_or_default();

            if s.inline || memchr::memchr(raw::NEWLINE, ws).is_some() {
                continue;
            }

            line = Some(begin);
            break;
        }

        let Some(end) = end else {
            return Ok(Ok((*s, None)));
        };

        // Properties on the line of an implicit key belong to the key, those
        // on lines before it to the mapping.
        let key = !s.inline && self.line_has_key();

        match line {
            Some(begin) if key => {
                self.check_duplicate_properties(first, begin)?;
                self.check_duplicate_properties(begin, end)?;
            }
            _ => self.check_duplicate_properties(first, end)?,
        }

        if self.peek1() == b'*' && (s.inline || line.is_some() || !key) {
            let rest = self.input.get(self.n..).unwrap_or_default();
            let len = rest
                .iter()
                .take_while(|&&b| !matches!(b, ws_or_flow!()))
                .count();
            return Err(Error::new(
                self.n..self.n.wrapping_add(len),
                ErrorKind::AliasWithProperties,
            ));
        }

        let ws = self.input.get(end..self.n).unwrap_or_default();

        let empty = if s.inline {
            matches!(self.peek1(), b',' | b']' | b'}' | EOF)
        } else {
            match s.parent_indent {
                Some(indent) => self.is_empty_after(ws, indent, s.sequence),
                None => self.is_eof() || self.at_any_document_marker(),
            }
        };

        if empty {
            self.n = end;
            let prefix = self.data.insert_str(self.string(start));
            let keyword = self.data.insert_str("");
            let id = self
                .data
                .insert(Raw::Null(raw::Null::Keyword(keyword)), prefix, s.parent);
            return Ok(Err((id, None)));
        }

        let line = line.map(|begin| LineProperties {
            start: begin,
            prefix: self
                .data
                .insert_str(self.input.get(start..begin).unwrap_or_default()),
        });

        let prefix = self.data.insert_str(self.string(start));
        Ok(Ok((State { prefix, ..*s }, line)))
    }

    /// Test if current position contains nothing but whitespace until we
    /// reach a line end or a comment.
    fn is_eol(&self) -> bool {
        let mut n = self.n;

        while let Some(&b) = self.input.get(n) {
            match b {
                raw::NEWLINE => {
                    return true;
                }
                b'#' => {
                    return n > self.n;
                }
                other_ws!() => {
                    n = n.wrapping_add(1);
                }
                _ => {
                    return false;
                }
            }
        }

        true
    }

    /// Consume a plain scalar that resolves to a number.
    fn number(&mut self, s: &State, start: usize) -> Option<Raw> {
        while matches!(self.peek1(), b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'.' | b'+' | b'-') {
            self.bump(1);
        }

        let hint = number::resolve(self.string(start))?;

        if s.tabular && !self.is_eol() {
            return None;
        }

        if s.inline && !self.is_flow_scalar_end() {
            return None;
        }

        let string = self.data.insert_str(self.string(start));
        Some(Raw::Number(raw::Number::new(string, hint)))
    }

    /// Insert a null value as a placeholder.
    fn placeholder(&mut self, prefix: StringId, parent: Option<Id>) -> Id {
        self.data
            .insert(Raw::Null(raw::Null::Empty), prefix, parent)
    }

    /// Error for a quoted string opened at `original` which reaches end of input.
    fn unterminated_string(&self, original: usize) -> Error {
        Error::new(original..self.input.len(), ErrorKind::UnterminatedString)
    }

    /// Read a single-quoted string.
    fn single_quoted(&mut self) -> Result<raw::String> {
        let original = self.n;
        self.bump(1);
        let start = self.n;

        loop {
            if self.is_eof() {
                return Err(self.unterminated_string(original));
            }

            match self.peek() {
                [b'\'', b'\''] | [raw::NEWLINE | b'\r', _] => {
                    return self.single_quoted_escaped(start, original);
                }
                [b'\'', _] => {
                    break;
                }
                _ => {
                    self.bump(1);
                }
            }
        }

        let string = self.data.insert_str(self.string(start));
        self.bump(1);
        let original = self.data.insert_str(self.string(original));

        Ok(raw::String::new(
            raw::RawStringKind::Original,
            string,
            original,
        ))
    }

    /// Read a single-quoted escaped string.
    fn single_quoted_escaped(&mut self, start: usize, original: usize) -> Result<raw::String> {
        self.scratch.extend(self.string(start));

        loop {
            if self.is_eof() {
                return Err(self.unterminated_string(original));
            }

            if self.line_break_len() > 0 {
                self.fold(0);
                continue;
            }

            match self.peek() {
                [b'\'', b'\''] => {
                    self.bump(2);
                    self.scratch.push(b'\'');
                }
                [b'\'', _] => {
                    break;
                }
                [b, _] => {
                    self.bump(1);
                    self.scratch.push(b);
                }
            }
        }

        let string = self.data.insert_str(&self.scratch);
        self.scratch.clear();
        self.bump(1);

        let original = self.data.insert_str(self.string(original));

        Ok(raw::String::new(
            raw::RawStringKind::Original,
            string,
            original,
        ))
    }

    /// Read a double-quoted string.
    fn double_quoted(&mut self) -> Result<raw::String> {
        let original = self.n;
        self.bump(1);
        let start = self.n;

        loop {
            if self.is_eof() {
                return Err(self.unterminated_string(original));
            }

            match self.peek1() {
                b'"' => break,
                b'\\' | raw::NEWLINE | b'\r' => {
                    return self.double_quoted_escaped(start, original);
                }
                _ => {
                    self.bump(1);
                }
            }
        }

        let string = self.data.insert_str(self.string(start));
        self.bump(1);
        let original = self.data.insert_str(self.string(original));

        Ok(raw::String::new(
            raw::RawStringKind::Original,
            string,
            original,
        ))
    }

    /// Parse a double quoted string.
    fn double_quoted_escaped(&mut self, start: usize, original: usize) -> Result<raw::String> {
        self.scratch.extend(self.string(start));
        // Whitespace produced by escapes is content and must survive folding.
        let mut protected = 0;

        loop {
            if self.is_eof() {
                return Err(self.unterminated_string(original));
            }

            if self.line_break_len() > 0 {
                self.fold(protected);
                continue;
            }

            match self.peek1() {
                b'"' => break,
                b'\\' => {
                    let start = self.n;
                    self.bump(1);
                    self.unescape(start)?;
                    protected = self.scratch.len();
                }
                b => {
                    self.scratch.push(b);
                    self.bump(1);
                }
            }
        }

        let string = self.data.insert_str(&self.scratch);
        self.scratch.clear();
        self.bump(1);

        let original = self.data.insert_str(self.string(original));

        Ok(raw::String::new(
            raw::RawStringKind::Original,
            string,
            original,
        ))
    }

    /// Length of the line break at the cursor, or 0 if there is none.
    fn line_break_len(&self) -> usize {
        match self.peek() {
            [raw::NEWLINE, _] => 1,
            [b'\r', raw::NEWLINE] => 2,
            _ => 0,
        }
    }

    /// Skip the line break at the cursor and any empty lines after it, along
    /// with the leading whitespace of the following line. Returns the number
    /// of line breaks skipped.
    fn skip_line_breaks(&mut self) -> usize {
        let mut count = 0usize;

        loop {
            let len = self.line_break_len();

            if len == 0 {
                return count;
            }

            self.bump(len);
            count = count.wrapping_add(1);

            while matches!(self.peek1(), b' ' | b'\t') {
                self.bump(1);
            }
        }
    }

    /// Fold a line break inside a quoted scalar into the scratch buffer.
    ///
    /// Trailing whitespace before the break is dropped, except the first
    /// `protected` bytes of scratch. A single break becomes a space and each
    /// further empty line a newline.
    fn fold(&mut self, protected: usize) {
        while self.scratch.len() > protected && matches!(self.scratch.last(), Some(b' ' | b'\t')) {
            self.scratch.pop();
        }

        match self.skip_line_breaks() {
            1 => self.scratch.push(b' '),
            n => self
                .scratch
                .extend(iter::repeat_n(raw::NEWLINE, n.saturating_sub(1))),
        }
    }

    /// Unescape into the scratch buffer.
    fn unescape(&mut self, start: usize) -> Result<()> {
        if self.line_break_len() > 0 {
            let n = self.skip_line_breaks();
            self.scratch
                .extend(iter::repeat_n(raw::NEWLINE, n.saturating_sub(1)));
            return Ok(());
        }

        match self.peek1() {
            b'n' => {
                self.scratch.push(raw::NEWLINE);
            }
            b'0' => {
                self.scratch.push(b'\x00');
            }
            b'a' => {
                self.scratch.push(b'\x07');
            }
            b'b' => {
                self.scratch.push(b'\x08');
            }
            b't' | b'\x09' => {
                self.scratch.push(b'\x09');
            }
            b'v' => {
                self.scratch.push(b'\x0b');
            }
            b'f' => {
                self.scratch.push(b'\x0c');
            }
            b'r' => {
                self.scratch.push(b'\r');
            }
            b'e' => {
                self.scratch.push(b'\x1b');
            }
            b' ' => {
                self.scratch.push(b' ');
            }
            b'/' => {
                self.scratch.push(b'/');
            }
            b'\\' => {
                self.scratch.push(b'\\');
            }
            b'"' => {
                self.scratch.push(b'"');
            }
            b'N' => {
                self.scratch.extend("\u{0085}".as_bytes());
            }
            b'_' => {
                self.scratch.extend("\u{00A0}".as_bytes());
            }
            b'L' => {
                self.scratch.extend("\u{2028}".as_bytes());
            }
            b'P' => {
                self.scratch.extend("\u{2029}".as_bytes());
            }
            b'x' => {
                self.bump(1);
                return self.unescape_unicode(start, 2, ErrorKind::BadHexEscape);
            }
            b'u' => {
                self.bump(1);
                return self.unescape_unicode(start, 4, ErrorKind::BadUnicodeEscape);
            }
            b'U' => {
                self.bump(1);
                return self.unescape_unicode(start, 8, ErrorKind::BadUnicodeEscape);
            }
            _ => {
                self.bump(1);
                return Err(Error::new(start..self.n, ErrorKind::BadEscape));
            }
        }

        self.bump(1);
        Ok(())
    }

    /// Unescape a unicode character into the scratch buffer.
    fn unescape_unicode(&mut self, start: usize, count: usize, err: ErrorKind) -> Result<()> {
        let mut c: u32 = 0;

        for _ in 0..count {
            c <<= 4;

            c |= match self.peek1() {
                b @ b'0'..=b'9' => u32::from(b - b'0'),
                b @ b'a'..=b'f' => u32::from(b - b'a') + 0xa,
                b @ b'A'..=b'F' => u32::from(b - b'A') + 0xa,
                _ => {
                    self.bump(1);
                    return Err(Error::new(start..self.n, err));
                }
            };

            self.bump(1);
        }

        let Some(c) = char::from_u32(c) else {
            return Err(Error::new(start..self.n, err));
        };

        self.scratch.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
        Ok(())
    }

    /// Parse an inline sequence.
    fn inline_sequence(&mut self, s: &State) -> Result<Id> {
        let start = self.n;
        self.enter();
        let id = self.placeholder(s.prefix, s.parent);

        self.bump(1);

        let mut items = Vec::new();
        let mut trailing = false;
        let mut item_prefix = self.ws();

        while !matches!(self.peek1(), b']' | EOF) {
            self.check_depth(start, start.wrapping_add(1))?;

            if self.peek1() == b',' {
                return Err(Error::new(
                    self.n..self.n.wrapping_add(1),
                    ErrorKind::UnexpectedIndicator,
                ));
            }

            let item_id = self.placeholder(item_prefix, Some(id));
            let value_prefix = self.ws();
            let (value, next_prefix) = self.flow_sequence_entry(value_prefix, item_id)?;

            items.push(item_id);

            let ws = next_prefix.unwrap_or_else(|| self.ws());
            trailing = matches!(self.peek1(), b',');

            let separator_prefix = if trailing {
                ws
            } else {
                item_prefix = ws;
                self.data.insert_str("")
            };

            self.data.replace(
                item_id,
                raw::SequenceItem {
                    value,
                    separator_prefix,
                },
            );

            if !trailing {
                break;
            }

            self.bump(1);
            self.check_comment()?;
            item_prefix = self.ws();
        }

        if !matches!(self.peek1(), b']') {
            return Err(Error::new(
                self.span_back(item_prefix)..self.n,
                ErrorKind::BadSequenceTerminator,
            ));
        }

        self.bump(1);

        self.data.replace(
            id,
            raw::Sequence {
                indent: 0,
                kind: raw::SequenceKind::Inline {
                    trailing,
                    suffix: item_prefix,
                },
                items,
            },
        );

        self.leave();
        Ok(id)
    }

    /// Parse an inline mapping.
    fn inline_mapping(&mut self, s: &State) -> Result<Id> {
        let open = self.n;
        self.enter();
        let id = self.placeholder(s.prefix, s.parent);
        self.bump(1);

        let mut items = Vec::new();
        let mut trailing = false;
        let mut start = self.n;
        let mut item_prefix = self.ws();

        while !matches!(self.peek1(), b'}' | EOF) {
            self.check_depth(open, open.wrapping_add(1))?;

            let Some(key) = self.flow_key()? else {
                return Err(Error::new(start..self.n, ErrorKind::BadMappingSeparator));
            };

            let FlowKey { separator, .. } = key;
            let item_id = self.placeholder(item_prefix, Some(id));
            let key_node = self.flow_key_node(&key, item_id);

            let (value, next_prefix) = if separator {
                self.flow_value(item_id)?
            } else {
                let separator = self.data.insert_str(" ");
                (self.placeholder(separator, Some(item_id)), None)
            };

            items.push(item_id);

            let ws = next_prefix.unwrap_or_else(|| self.ws());
            trailing = matches!(self.peek1(), b',');

            let separator_prefix = if trailing {
                ws
            } else {
                item_prefix = ws;
                self.data.insert_str("")
            };

            self.data.replace(
                item_id,
                raw::MappingItem {
                    key: key.string,
                    value,
                    separator_prefix,
                    key_only: !separator,
                    key_node,
                },
            );

            if !trailing {
                break;
            }

            self.bump(1);
            self.check_comment()?;
            start = self.n;
            item_prefix = self.ws();
        }

        if !matches!(self.peek1(), b'}') {
            return Err(Error::new(start..self.n, ErrorKind::BadMappingTerminator));
        }

        self.bump(1);

        self.data.replace(
            id,
            raw::Mapping {
                indent: 0,
                items,
                kind: raw::MappingKind::Inline {
                    trailing,
                    suffix: item_prefix,
                },
            },
        );

        self.leave();
        Ok(id)
    }

    /// Parse a sequence.
    fn sequence(&mut self, s: &State) -> Result<(Id, Option<StringId>)> {
        self.enter();
        self.check_depth(self.n, self.n.wrapping_add(1))?;

        let empty = self.data.insert_str("");
        let mapping_id = self.placeholder(s.prefix, s.parent);

        let mut items = Vec::new();
        let mut previous_ws = None;
        let indent = self.indent();

        loop {
            let item_prefix = previous_ws.take().unwrap_or(empty);
            let item_id = self.placeholder(item_prefix, Some(mapping_id));

            self.bump(1);

            let value_prefix = self.ws();

            // A block collection may not be indented by a tab.
            if self.tab_before_collection(value_prefix) {
                let start = self.span_back(value_prefix);
                return Err(Error::new(start..self.n, ErrorKind::BadIndentation));
            }

            let (value, ws) = if self.is_empty_value(value_prefix, indent, true) {
                self.empty_value(value_prefix, item_id)
            } else {
                self.value(
                    &State::new(value_prefix)
                        .with_parent(item_id)
                        .with_tabular()
                        .with_parent_indent(indent)
                        .with_sequence()
                        .with_compact(),
                )?
            };

            self.data.replace(
                item_id,
                raw::SequenceItem {
                    value,
                    separator_prefix: empty,
                },
            );
            items.push(item_id);

            let ws = ws.unwrap_or_else(|| self.ws());
            previous_ws = Some(ws);

            if self.indent() != indent || !matches!(self.peek(), [b'-', ws!(EOF)]) {
                break;
            }

            self.check_entry_indent()?;
        }

        self.data.replace(
            mapping_id,
            raw::Sequence {
                indent,
                kind: raw::SequenceKind::Mapping,
                items,
            },
        );

        self.leave();
        Ok((mapping_id, previous_ws))
    }

    /// Parse a block mapping whose first key starts at `start`, with the
    /// cursor after `key`, or at its `?` indicator without one.
    fn mapping(
        &mut self,
        s: &State,
        mut start: usize,
        key: Option<Key>,
    ) -> Result<(Id, Option<StringId>)> {
        let empty = self.data.insert_str("");
        let mapping_id = self.placeholder(s.prefix, s.parent);

        let mut items = Vec::new();
        let mut previous_ws = None;
        let indent = self.indent_from(start);

        self.enter_at_key(start)?;

        let key = match key {
            Some(key) => key,
            None => self.explicit_key(indent)?,
        };

        let mut current_key = Some(key);

        while let Some(key) = current_key.take() {
            if key.no_value.is_none() && !matches!(self.peek1(), b':') {
                self.bump(1);
                return Err(Error::new(start..self.n, ErrorKind::BadMappingSeparator));
            }

            let item_prefix = previous_ws.take().unwrap_or(empty);
            let item_id = self.placeholder(item_prefix, Some(mapping_id));

            if let Some(node) = key.node {
                self.data.set_parent(node, item_id);
            }

            let (value, ws) = if let Some(ws) = key.no_value {
                self.empty_value(ws, item_id)
            } else {
                let colon = self.n;
                self.bump(1);

                let value_prefix = self.ws();

                if key.explicit && self.tab_before_collection(value_prefix) {
                    return Err(Error::new(colon..self.n, ErrorKind::BadMappingSeparator));
                }

                if self.is_empty_value(value_prefix, indent, false) {
                    self.empty_value(value_prefix, item_id)
                } else {
                    let s = State::new(value_prefix)
                        .with_parent(item_id)
                        .with_tabular()
                        .with_parent_indent(indent);
                    let s = if key.explicit { s.with_compact() } else { s };
                    self.value(&s)?
                }
            };

            self.data.replace(
                item_id,
                raw::MappingItem {
                    key: key.string,
                    value,
                    separator_prefix: empty,
                    key_only: key.no_value.is_some(),
                    key_node: key.node,
                },
            );
            items.push(item_id);

            let ws = ws.unwrap_or_else(|| self.ws());
            previous_ws = Some(ws);

            if self.indent() != indent || self.at_any_document_marker() {
                break;
            }

            self.check_entry_indent()?;
            start = self.n;
            current_key = self.next_mapping_key(indent)?;
        }

        self.data.replace(
            mapping_id,
            raw::Mapping {
                indent,
                kind: raw::MappingKind::Mapping,
                items,
            },
        );

        self.leave();
        Ok((mapping_id, previous_ws))
    }

    /// Test if the value of a block collection entry at `indent`, preceded by
    /// `prefix`, is empty: it ends at end of input or at a line which belongs
    /// to a sibling or an ancestor. A mapping value may be a sequence at the
    /// same indentation as its key.
    fn is_empty_value(&self, prefix: StringId, indent: usize, sequence: bool) -> bool {
        self.is_empty_after(self.data.str(prefix), indent, sequence)
    }

    /// Like [`Parser::is_empty_value`] for the whitespace `ws` just read.
    fn is_empty_after(&self, ws: &[u8], indent: usize, sequence: bool) -> bool {
        if self.is_eof() {
            return true;
        }

        if memchr::memchr(raw::NEWLINE, ws).is_none() {
            return false;
        }

        let current = self.indent();
        current < indent
            || current == indent && (sequence || !matches!(self.peek(), [b'-', ws!(EOF)]))
    }

    /// Construct an empty value. Its prefix is handed back as trailing
    /// whitespace, since an empty value outputs nothing; the value instead gets
    /// the separator a later edit prints before it.
    fn empty_value(&mut self, prefix: StringId, parent: Id) -> (Id, Option<StringId>) {
        let separator = self.data.insert_str(" ");
        let id = self.placeholder(separator, Some(parent));
        (id, Some(prefix))
    }

    /// Count indentation up until the current cursor.
    #[inline]
    fn indent(&self) -> usize {
        self.indent_from(self.n)
    }

    /// Count indentation up until the current cursor.
    fn indent_from(&self, to: usize) -> usize {
        let string = self.input.get(self.begin..to).unwrap_or_default();
        raw::count_indent(string)
    }

    /// Process a plain block key up until a `:` followed by whitespace or end
    /// of input.
    ///
    /// Returns `None` with the cursor at the end of the line or at the `#` of a
    /// comment if the line has no such `:` before either.
    fn key_or_eol(&mut self, start: usize) -> Option<raw::String> {
        loop {
            let input = self.input.get(self.n..).unwrap_or_default();

            match memchr::memchr3(b':', b'#', raw::NEWLINE, input) {
                Some(n) => self.bump(n),
                None => self.n = self.input.len(),
            }

            match self.peek() {
                [raw::NEWLINE | EOF, _] => return None,
                [b'#', _] if self.follows_ws() => return None,
                [b':', ws!(EOF)] => break,
                _ => self.bump(1),
            }
        }

        Some(self.plain_key(start))
    }

    /// Build a plain key from `start` to the cursor, excluding trailing
    /// whitespace from its value but keeping it in its original form.
    fn plain_key(&mut self, start: usize) -> raw::String {
        let original = self.string(start);
        let trimmed = trim_end(original);
        let key = self.data.insert_str(trimmed);

        if trimmed.len() == original.len() {
            return raw::String::new(raw::RawStringKind::Bare, key, key);
        }

        let original = self.data.insert_str(original);
        raw::String::new(raw::RawStringKind::Original, key, original)
    }

    /// Treat a just-read quoted string which started at `start` as a key if
    /// it is followed by `:`, optionally after spaces.
    ///
    /// Otherwise the cursor is left after the closing quote. An implicit key
    /// may not span lines.
    fn quoted_key(&mut self, start: usize, string: &raw::String) -> Result<Option<raw::String>> {
        let end = self.n;

        while matches!(self.peek1(), other_ws!()) {
            self.bump(1);
        }

        if self.peek1() != b':' {
            self.n = end;
            return Ok(None);
        }

        if self.string(start).contains(&raw::NEWLINE) {
            return Err(Error::new(start..end, ErrorKind::MultilineImplicitKey));
        }

        if self.n == end {
            return Ok(Some(string.clone()));
        }

        let original = self.data.insert_str(self.string(start));
        Ok(Some(raw::String::new(
            raw::RawStringKind::Original,
            string.id,
            original,
        )))
    }

    /// Parse an entry of a flow sequence, which is either a value or an
    /// implicit single pair mapping such as `[a: b]`.
    fn flow_sequence_entry(
        &mut self,
        prefix: StringId,
        item: Id,
    ) -> Result<(Id, Option<StringId>)> {
        let start = self.n;

        if self.line_properties()?.is_some() {
            self.skip_ws();
        }

        let explicit = matches!(self.peek(), [b'?', ws_or_flow!()]);
        self.n = start;

        // An implicit key in a flow sequence is restricted to a single line.
        let key = match self.flow_key()? {
            Some(key)
                if explicit || key.separator && !self.string(start).contains(&raw::NEWLINE) =>
            {
                key
            }
            _ => {
                self.n = start;
                return self.value(&State::new(prefix).with_parent(item).with_inline());
            }
        };

        self.enter_at_key(start)?;

        let FlowKey { separator, .. } = key;
        let empty = self.data.insert_str("");
        let mapping = self.placeholder(prefix, Some(item));
        let pair = self.placeholder(empty, Some(mapping));
        let key_node = self.flow_key_node(&key, pair);

        let (value, ws) = if separator {
            self.flow_value(pair)?
        } else {
            let separator = self.data.insert_str(" ");
            (self.placeholder(separator, Some(pair)), None)
        };

        self.data.replace(
            pair,
            raw::MappingItem {
                key: key.string,
                value,
                separator_prefix: empty,
                key_only: !separator,
                key_node,
            },
        );

        self.data.replace(
            mapping,
            raw::Mapping {
                indent: 0,
                kind: raw::MappingKind::Pair,
                items: alloc::vec![pair],
            },
        );

        self.leave();
        Ok((mapping, ws))
    }

    /// Parse the value of a flow mapping entry, starting at its `:`.
    fn flow_value(&mut self, item: Id) -> Result<(Id, Option<StringId>)> {
        self.bump(1);
        let prefix = self.ws();

        if self.is_eof() || matches!(self.peek1(), b',' | b']' | b'}') {
            return Ok(self.empty_value(prefix, item));
        }

        self.value(&State::new(prefix).with_parent(item).with_inline())
    }

    /// Construct the node of the key of the flow entry `item`, if it has one.
    fn flow_key_node(&mut self, key: &FlowKey, item: Id) -> Option<Id> {
        let node = self.key_node(key.props, key.start, key.string.id)?;
        self.data.set_parent(node, item);
        Some(node)
    }

    /// Process the key of a flow entry, with its properties.
    ///
    /// See [`Parser::flow_key_text`] for what is returned.
    fn flow_key(&mut self) -> Result<Option<FlowKey>> {
        let outer = self.n;

        if self.line_properties()?.is_some() {
            self.skip_ws();
        }

        let indicator = self.n;

        while matches!(self.peek(), [b'?', ws_or_flow!()]) {
            self.bump(1);
            self.skip_ws();
        }

        let explicit = self.n != indicator;
        let props = if explicit { self.n } else { outer };

        if explicit && self.line_properties()?.is_some() {
            self.skip_ws();
        }

        let start = self.n;

        let (string, separator) = if explicit
            && (self.is_eof()
                || matches!(self.peek(), [b',' | b']' | b'}', _] | [b':', ws_or_flow!()]))
        {
            let empty = self.data.insert_str("");
            let string = raw::String::new(raw::RawStringKind::Bare, empty, empty);
            (string, self.peek1() == b':')
        } else if let Some(key) = self.flow_key_text()? {
            key
        } else {
            self.n = outer;
            return Ok(None);
        };

        let string = if start == outer {
            string
        } else {
            self.key_with_properties(outer, &string)
        };

        Ok(Some(FlowKey {
            string,
            props,
            start,
            separator,
        }))
    }

    /// Process the text of a key of a flow entry.
    ///
    /// Returns the key and `true` with the cursor at its `:` separator, which
    /// may follow on a later line. A scalar not followed by `:` is returned
    /// with `false` and the cursor at its end, since it is a key with an empty
    /// value in a flow mapping. Returns `None` with the cursor restored if the
    /// entry is neither.
    fn flow_key_text(&mut self) -> Result<Option<(raw::String, bool)>> {
        let start = self.n;

        match self.peek() {
            [b':', ws_or_flow!()] => {
                let key = self.data.insert_str("");
                Ok(Some((
                    raw::String::new(raw::RawStringKind::Bare, key, key),
                    true,
                )))
            }
            [b'"' | b'\'', _] => {
                let string = if self.peek1() == b'"' {
                    self.double_quoted()?
                } else {
                    self.single_quoted()?
                };

                let end = self.n;
                self.skip_ws();

                if self.peek1() != b':' {
                    self.n = end;
                    return Ok(Some((string, false)));
                }

                if self.n == end {
                    return Ok(Some((string, true)));
                }

                let original = self.data.insert_str(self.string(start));
                let key = raw::String::new(raw::RawStringKind::Original, string.id, original);
                Ok(Some((key, true)))
            }
            [b'[' | b'{', _] => {
                if !self.skip_flow_collection() {
                    self.n = start;
                    return Ok(None);
                }

                let end = self.n;
                self.skip_ws();

                if self.peek1() != b':' {
                    self.n = start;
                    return Ok(None);
                }

                Ok(Some((self.collection_key(start, end), true)))
            }
            _ => {
                loop {
                    match self.peek() {
                        [b',' | b']' | b'}', _] | [b':', ws_or_flow!()] => break,
                        [b'#', _] if self.follows_ws() => break,
                        _ if self.is_eof() => break,
                        _ => self.bump(1),
                    }
                }

                let end = start.wrapping_add(trim_end(self.string(start)).len());

                if self.peek1() == b':' {
                    return Ok(Some((self.plain_scalar(start, end), true)));
                }

                if end == start {
                    self.n = start;
                    return Ok(None);
                }

                self.n = end;
                Ok(Some((self.plain_scalar(start, end), false)))
            }
        }
    }

    /// Build a key from a collection written from `start` to `end`, followed
    /// by whitespace up to the cursor. Collections are not supported as keys,
    /// so the key is the text of the collection.
    fn collection_key(&mut self, start: usize, end: usize) -> raw::String {
        let key = self
            .data
            .insert_str(self.input.get(start..end).unwrap_or_default());
        let original = self.data.insert_str(self.string(start));
        raw::String::new(raw::RawStringKind::Original, key, original)
    }

    /// Process a flow collection used as an implicit block key, such as
    /// `[a, b]: c`, leaving the cursor at its `:`.
    ///
    /// Returns `None` with the cursor restored if it is not a key.
    fn block_collection_key(&mut self, start: usize) -> Option<raw::String> {
        if self.skip_flow_collection() {
            let end = self.n;

            while matches!(self.peek1(), raw::SPACE | b'\t') {
                self.bump(1);
            }

            if matches!(self.peek(), [b':', ws!(EOF)])
                && !self.string(start).contains(&raw::NEWLINE)
            {
                return Some(self.collection_key(start, end));
            }
        }

        self.n = start;
        None
    }

    /// Skip over a flow collection starting at its opening bracket, along
    /// with any collections and quoted scalars nested in it. Returns `false`
    /// if it is not terminated.
    fn skip_flow_collection(&mut self) -> bool {
        let mut depth = 0usize;

        while !self.is_eof() {
            match self.peek1() {
                b'[' | b'{' => {
                    depth = depth.wrapping_add(1);
                }
                b']' | b'}' => {
                    depth = depth.saturating_sub(1);

                    if depth == 0 {
                        self.bump(1);
                        return true;
                    }
                }
                b'"' => {
                    if !self.skip_quoted(b'"', b'\\') {
                        return false;
                    }

                    continue;
                }
                b'\'' => {
                    if !self.skip_quoted(b'\'', b'\'') {
                        return false;
                    }

                    continue;
                }
                b'#' if self.follows_ws() => {
                    self.find(raw::NEWLINE);
                    continue;
                }
                _ => {}
            }

            self.bump(1);
        }

        false
    }

    /// Skip a quoted scalar starting at its `quote`, where `escape` escapes
    /// the next byte. Returns `false` if it is not terminated.
    fn skip_quoted(&mut self, quote: u8, escape: u8) -> bool {
        self.bump(1);

        while !self.is_eof() {
            match self.peek() {
                [a, b] if a == escape && b == quote && escape == quote => self.bump(2),
                [a, _] if a == escape && escape != quote => self.bump(2),
                [a, _] if a == quote => {
                    self.bump(1);
                    return true;
                }
                _ => self.bump(1),
            }
        }

        false
    }

    /// Build a plain scalar from `start` to `end`, which may span several
    /// lines, keeping the text up to the cursor as its original form.
    fn plain_scalar(&mut self, start: usize, end: usize) -> raw::String {
        let text = self.input.get(start..end).unwrap_or_default();

        if memchr::memchr(raw::NEWLINE, text).is_none() {
            let saved = self.n;
            self.n = end;
            let key = self.plain_key(start);
            self.n = saved;

            if saved == end {
                return key;
            }

            let original = self.data.insert_str(self.string(start));
            return raw::String::new(raw::RawStringKind::Original, key.id, original);
        }

        let folded = self.fold_plain(text);
        let original = self.data.insert_str(self.string(start));
        raw::String::new(raw::RawStringKind::Original, folded, original)
    }

    /// Fold the lines of a multi-line plain scalar: a single line break
    /// becomes a space and each empty line a newline.
    fn fold_plain(&mut self, text: &[u8]) -> StringId {
        let mut empty = 0usize;

        for (n, line) in text.split(|&b| b == raw::NEWLINE).enumerate() {
            let line = trim(line);

            if line.is_empty() {
                empty = empty.wrapping_add(1);
                continue;
            }

            if n > 0 {
                if empty == 0 {
                    self.scratch.push(raw::SPACE);
                } else {
                    self.scratch.extend(iter::repeat_n(raw::NEWLINE, empty));
                }
            }

            empty = 0;
            self.scratch.extend_from_slice(line);
        }

        let folded = self.data.insert_str(&self.scratch);
        self.scratch.clear();
        folded
    }

    /// Test if a flow scalar ends at the current position, optionally after
    /// whitespace or a comment.
    fn is_flow_scalar_end(&self) -> bool {
        let mut n = self.n;

        while let Some(ws!()) = self.input.get(n).copied() {
            n = n.wrapping_add(1);
        }

        let at = |n: usize| self.input.get(n).copied().unwrap_or(EOF);

        match at(n) {
            b',' | b']' | b'}' | EOF => true,
            b':' => matches!(at(n.wrapping_add(1)), ws_or_flow!()),
            b'#' => n > self.n,
            _ => false,
        }
    }

    /// Process a block scalar starting at its `|` or `>` indicator.
    ///
    /// Content lines must be indented deeper than `parent_indent`. Only a
    /// comment may follow the header on its line.
    fn block(&mut self, parent_indent: Option<usize>) -> Result<(Raw, Option<StringId>)> {
        let start = self.n;
        let folded = self.peek1() == b'>';
        self.bump(1);

        let mut chomp = None;
        let mut explicit = None;

        loop {
            match self.peek1() {
                b'-' if chomp.is_none() => chomp = Some(Chomp::Strip),
                b'+' if chomp.is_none() => chomp = Some(Chomp::Keep),
                b @ b'1'..=b'9' if explicit.is_none() => explicit = Some(usize::from(b - b'0')),
                _ => break,
            }

            self.bump(1);
        }

        let chomp = chomp.unwrap_or(Chomp::Clip);
        let prefix = self.data.insert_str(self.string(start));

        let header = start;
        let start = self.n;
        let end = start;
        // Pending line breaks since the last content line.
        let mut breaks = 0usize;
        // Whether the last content line was more indented, if there was one.
        let mut spaced = None;

        while matches!(self.peek1(), other_ws!()) {
            self.bump(1);
        }

        match self.peek1() {
            b'#' if self.n > start => self.find(raw::NEWLINE),
            raw::NEWLINE | EOF => {}
            _ => {
                self.find(raw::NEWLINE);
                let end = header.wrapping_add(trim_end(self.string(header)).len());
                return Err(Error::new(header..end, ErrorKind::BadBlockScalarHeader));
            }
        }

        if self.peek1() == raw::NEWLINE {
            self.bump(1);
        }

        let mut end = end;

        let min = parent_indent.map_or(0, |p| p.wrapping_add(1));

        // Indentation is spaces. As an extension, tabs count too when the
        // content is indented by nothing else.
        let mut tabs = false;

        let indent = if let Some(d) = explicit {
            parent_indent.map_or(d, |p| p.wrapping_add(d))
        } else {
            let indent = self.detect_block_indent(false);

            if let Some(at) = self.leading_empty_too_deep(min) {
                return Err(Error::new(at..at, ErrorKind::BadIndentation));
            }

            if indent < min {
                let with_tabs = self.detect_block_indent(true);
                // Only a content line indented by tabs enables them.
                tabs = with_tabs >= min && self.first_content_indent() >= min;
                if tabs {
                    with_tabs
                } else {
                    indent
                }
            } else {
                indent
            }
        }
        .max(min);

        while !self.is_eof() && !self.at_any_document_marker() {
            let line = self.n;

            while self.n.wrapping_sub(line) < indent
                && (self.peek1() == raw::SPACE || tabs && self.peek1() == b'\t')
            {
                self.bump(1);
            }

            let text_start = self.n;
            let shallow = text_start.wrapping_sub(line) < indent;
            self.find(raw::NEWLINE);
            let text = self.string(text_start);
            let text = text.strip_suffix(b"\r").unwrap_or(text);

            if text.is_empty() || shallow {
                if !text.iter().all(|&b| matches!(b, other_ws!())) {
                    break;
                }

                // An empty line is indented by spaces only.
                if !tabs && memchr::memchr(b'\t', text).is_some() {
                    return Err(Error::new(line..self.n, ErrorKind::BadIndentation));
                }

                // A final line without a line break still ends in one.
                if self.peek1() == raw::NEWLINE || self.n > line {
                    self.bump(1);
                    breaks = breaks.wrapping_add(1);
                }

                continue;
            }

            let is_spaced = matches!(text.first(), Some(b' ' | b'\t'));

            match spaced {
                Some(false) if folded && !is_spaced => {
                    if breaks == 1 {
                        self.scratch.push(raw::SPACE);
                    } else {
                        let n = breaks.saturating_sub(1);
                        self.scratch.extend(iter::repeat_n(raw::NEWLINE, n));
                    }
                }
                _ => {
                    self.scratch.extend(iter::repeat_n(raw::NEWLINE, breaks));
                }
            }

            self.scratch.extend_from_slice(text);
            // The line break after the content is not part of it.
            end = if self.peek1() == raw::NEWLINE {
                text_start.wrapping_add(text.len())
            } else {
                self.n
            };
            spaced = Some(is_spaced);
            // A final line of only whitespace still ends in a line break.
            breaks = usize::from(
                self.peek1() == raw::NEWLINE || text.iter().all(|&b| matches!(b, other_ws!())),
            );

            if self.peek1() == raw::NEWLINE {
                self.bump(1);
            }
        }

        let trailing = match chomp {
            Chomp::Clip if spaced.is_some() => breaks.min(1),
            Chomp::Strip | Chomp::Clip => 0,
            Chomp::Keep => breaks,
        };

        self.scratch.extend(iter::repeat_n(raw::NEWLINE, trailing));

        let string = self.data.insert_str(&self.scratch);
        self.scratch.clear();

        let original = self
            .data
            .insert_str(self.input.get(start..end).unwrap_or_default());

        self.n = end;
        let ws = self.ws();

        let kind = raw::RawStringKind::Multiline { prefix };
        Ok((
            Raw::String(raw::String::new(kind, string, original)),
            Some(ws),
        ))
    }

    /// The indentation, in spaces and tabs, of the first line from the cursor
    /// which is not empty.
    fn first_content_indent(&self) -> usize {
        self.input
            .get(self.n..)
            .unwrap_or_default()
            .split(|&b| b == raw::NEWLINE)
            .find(|line| !line.iter().all(|&b| matches!(b, other_ws!())))
            .map_or(0, |line| {
                line.iter()
                    .take_while(|&&b| matches!(b, raw::SPACE | b'\t'))
                    .count()
            })
    }

    /// Find the first content line of a block scalar from the cursor, at
    /// least `min` deep, if an empty line before it has more spaces than it
    /// does, which is an error.
    fn leading_empty_too_deep(&self, min: usize) -> Option<usize> {
        let mut max = 0;
        let mut at = self.n;

        for line in self
            .input
            .get(self.n..)
            .unwrap_or_default()
            .split(|&b| b == raw::NEWLINE)
        {
            let spaces = line.iter().take_while(|&&b| b == raw::SPACE).count();
            let rest = line.get(spaces..).unwrap_or_default();

            if !rest.iter().all(|&b| matches!(b, other_ws!())) {
                return (spaces >= min && max > spaces).then_some(at);
            }

            max = max.max(spaces);
            at = at.wrapping_add(line.len()).wrapping_add(1);
        }

        None
    }

    /// Detect the content indentation of a block scalar from the line at the
    /// cursor: that of the first non-empty line, or of a deeper preceding
    /// empty line.
    fn detect_block_indent(&self, tabs: bool) -> usize {
        let mut max = 0;

        for line in self
            .input
            .get(self.n..)
            .unwrap_or_default()
            .split(|&b| b == raw::NEWLINE)
        {
            let spaces = line
                .iter()
                .take_while(|&&b| b == raw::SPACE || tabs && b == b'\t')
                .count();
            let rest = line.get(spaces..).unwrap_or_default();

            if !rest.iter().all(|&b| matches!(b, other_ws!())) {
                return max.max(spaces);
            }

            max = max.max(spaces);
        }

        max
    }

    /// Consume a single value.
    fn value(&mut self, s: &State) -> Result<(Id, Option<StringId>)> {
        let (s, props) = match self.value_properties(s)? {
            Ok(value) => value,
            Err(empty) => return Ok(empty),
        };

        let s = &s;
        let props = props.as_ref();

        let (raw, ws) = match self.peek() {
            [EOF, _] if !s.inline && self.is_eof() => (Raw::Null(raw::Null::Empty), None),
            _ if !s.inline && self.at_any_document_marker() => (Raw::Null(raw::Null::Empty), None),
            [b'-', ws!(EOF)] if !s.inline => {
                self.check_block_start(s, self.n)?;
                return self.sequence(s);
            }
            [b'?', ws!(EOF)] if !s.inline => {
                let start = self.n;
                self.check_block_start(s, start)?;
                return self.mapping(s, start, None);
            }
            [b'"', _] => {
                let start = self.n;
                let string = self.double_quoted()?;

                if !s.inline {
                    if let Some(key) = self.quoted_key(start, &string)? {
                        return self.block_mapping(s, start, &key, props);
                    }

                    self.check_flow_lines(start, self.n, s.parent_indent)?;
                }

                self.check_comment()?;
                (Raw::String(string), None)
            }
            [b'\'', _] => {
                let start = self.n;
                let string = self.single_quoted()?;

                if !s.inline {
                    if let Some(key) = self.quoted_key(start, &string)? {
                        return self.block_mapping(s, start, &key, props);
                    }

                    self.check_flow_lines(start, self.n, s.parent_indent)?;
                }

                self.check_comment()?;
                (Raw::String(string), None)
            }
            [b'*', _] => {
                let start = self.n;
                let alias = self.alias();

                // An alias used as a key, which is kept as plain text.
                if !s.inline && matches!(self.peek1(), b' ' | b'\t') {
                    let end = self.n;

                    while matches!(self.peek1(), raw::SPACE | b'\t') {
                        self.bump(1);
                    }

                    let is_key = matches!(self.peek(), [b':', ws!(EOF)]);
                    self.n = start;

                    if is_key {
                        if let Some(key) = self.key_or_eol(start) {
                            return self.block_mapping(s, start, &key, props);
                        }
                    }

                    self.n = end;
                }

                (alias, None)
            }
            [b'[' | b'{', _] => {
                let start = self.n;

                if !s.inline {
                    if let Some(key) = self.block_collection_key(start) {
                        return self.block_mapping(s, start, &key, props);
                    }
                }

                let id = if self.peek1() == b'[' {
                    self.inline_sequence(s)?
                } else {
                    self.inline_mapping(s)?
                };

                if !s.inline {
                    self.check_flow_lines(start, self.n, s.parent_indent)?;
                }

                self.check_comment()?;
                return Ok((id, None));
            }
            [b'>' | b'|', _] => self.block(s.parent_indent)?,
            // A plain scalar may not start with a flow indicator, nor with a
            // `-` followed by a separator.
            [b',' | b']' | b'}', _] if !s.inline => {
                return Err(Error::new(
                    self.n..self.n.wrapping_add(1),
                    ErrorKind::UnexpectedIndicator,
                ));
            }
            [b'-', ws_or_flow!()] if s.inline => {
                return Err(Error::new(
                    self.n..self.n.wrapping_add(1),
                    ErrorKind::UnexpectedIndicator,
                ));
            }
            // A directive must follow a document end marker.
            [b'%', _] if !s.inline && self.at_line_start() => {
                return Err(Error::new(
                    self.n..self.input.len(),
                    ErrorKind::ExpectedDocumentEnd,
                ));
            }
            _ => {
                'default: {
                    let start = self.n;

                    if let Some(number) = self.number(s, start) {
                        break 'default (number, None);
                    }

                    if s.inline {
                        // A `:` only ends a flow plain scalar when followed by
                        // whitespace or a flow indicator, so `http://x` stays
                        // whole.
                        loop {
                            match self.peek() {
                                [b',' | b']' | b'}' | EOF, _] | [b':', ws_or_flow!()] => break,
                                [b'#', _] if self.follows_ws() => break,
                                _ => self.bump(1),
                            }
                        }
                    } else {
                        if let Some(key) = self.key_or_eol(start) {
                            return self.block_mapping(s, start, &key, props);
                        }

                        // Continuation lines indented deeper than the parent
                        // extend the scalar; a comment, a document marker or
                        // a line holding a key ends it. At the root they may
                        // not continue an indicator such as an explicit key.
                        let root = s.parent_indent.is_none();

                        if root && self.is_indicator_at(start) {
                            break 'default (self.plain(start), None);
                        }

                        loop {
                            if self.peek1() != raw::NEWLINE {
                                break;
                            }
                            let saved = self.n;
                            self.bump(1);
                            // Empty lines are folded into the scalar.
                            while matches!(self.peek1(), ws!()) {
                                self.bump(1);
                            }
                            if self.is_eof()
                                || self.peek1() == b'#'
                                || s.parent_indent.is_some_and(|p| self.indent() <= p)
                                || self.at_any_document_marker()
                                || self.line_has_key()
                            {
                                self.n = saved;
                                break;
                            }
                            if self.plain_line_end() {
                                break;
                            }
                        }
                    }

                    // Trailing whitespace is left to the following whitespace.
                    self.n = start.wrapping_add(trim_end(self.string(start)).len());
                    let string = self.string(start);

                    if memchr::memchr(raw::NEWLINE, string).is_some() {
                        let folded = self.fold_plain(string);
                        let original = self.data.insert_str(string);
                        break 'default (
                            Raw::String(raw::String::new(
                                raw::RawStringKind::Original,
                                folded,
                                original,
                            )),
                            None,
                        );
                    }

                    (self.plain(start), None)
                }
            }
        };

        let value = self.data.insert(raw, s.prefix, s.parent);
        Ok((value, ws))
    }

    /// Build a single-line plain scalar from `start` to the cursor, without
    /// its trailing whitespace.
    fn plain(&mut self, start: usize) -> Raw {
        self.n = start.wrapping_add(trim_end(self.string(start)).len());
        let string = self.string(start);

        if string == b"~" {
            Raw::Null(raw::Null::Tilde)
        } else if raw::NULL.contains(&string) {
            Raw::Null(raw::Null::Keyword(self.data.insert_str(string)))
        } else if raw::TRUE.contains(&string) {
            Raw::Boolean(raw::Boolean::new(true, self.data.insert_str(string)))
        } else if raw::FALSE.contains(&string) {
            Raw::Boolean(raw::Boolean::new(false, self.data.insert_str(string)))
        } else {
            let string = self.data.insert_str(string);
            Raw::String(raw::String::new(raw::RawStringKind::Bare, string, string))
        }
    }

    /// Test if the input at `at` is a `?` or `:` indicator, which cannot start
    /// a plain scalar.
    fn is_indicator_at(&self, at: usize) -> bool {
        matches!(
            self.input.get(at..at.saturating_add(2)).unwrap_or_default(),
            [b'?' | b':'] | [b'?' | b':', ws!()]
        )
    }

    /// Test if the line from the cursor holds an implicit key: a `:` followed
    /// by whitespace or the end of input before any comment.
    fn line_has_key(&self) -> bool {
        let mut n = self.n;

        while let Some(&b) = self.input.get(n) {
            let next = n.wrapping_add(1);

            match b {
                raw::NEWLINE => return false,
                b':' if matches!(self.input.get(next).copied().unwrap_or(EOF), ws!(EOF)) => {
                    return true;
                }
                b'#' if matches!(
                    self.input.get(n.wrapping_sub(1)),
                    Some(&(raw::SPACE | b'\t'))
                ) =>
                {
                    return false;
                }
                _ => {}
            }

            n = next;
        }

        false
    }

    /// Parse the next key of a block mapping at `indent`, or `None` at end of
    /// input. Properties without a key are an error.
    fn next_mapping_key(&mut self, indent: usize) -> Result<Option<Key>> {
        if matches!(self.peek(), [b'?', ws!(EOF)]) {
            return Ok(Some(self.explicit_key(indent)?));
        }

        let props = self.n;

        if let Some(end) = self.line_properties()? {
            self.check_duplicate_properties(props, end)?;

            while matches!(self.peek1(), raw::SPACE | b'\t') {
                self.bump(1);
            }

            if self.peek1() == b'*' {
                let rest = self.input.get(self.n..).unwrap_or_default();
                let len = rest.iter().take_while(|&&b| !matches!(b, ws!())).count();
                return Err(Error::new(
                    self.n..self.n.wrapping_add(len),
                    ErrorKind::AliasWithProperties,
                ));
            }
        }

        let start = self.n;

        let key = match self.peek() {
            [EOF, _] if props == start => return Ok(None),
            [EOF, _] => None,
            [b'[' | b'{', _] => self.block_collection_key(start),
            [b'"', _] => {
                let string = self.double_quoted()?;
                self.quoted_key(start, &string)?
            }
            [b'\'', _] => {
                let string = self.single_quoted()?;
                self.quoted_key(start, &string)?
            }
            _ => self.key_or_eol(start),
        };

        if let Some(key) = key {
            let props = (props != start).then_some(props);
            return Ok(Some(self.implicit_key(props, start, &key)));
        }

        let end = props.wrapping_add(trim_end(self.string(props)).len());
        Err(Error::new(props..end, ErrorKind::BadMappingSeparator))
    }
}

/// Test if `version` is a `%YAML` directive's version, such as `1.2`.
fn is_version(version: &[u8]) -> bool {
    let mut parts = version.split(|&b| b == b'.');

    let mut number = || {
        parts
            .next()
            .is_some_and(|p| !p.is_empty() && p.iter().all(u8::is_ascii_digit))
    };

    number() && number() && parts.next().is_none()
}

/// Trim ascii whitespace.
const fn trim(bytes: &[u8]) -> &[u8] {
    let mut out = bytes;

    while let [ws!(), rest @ ..] = out {
        out = rest;
    }

    while let [rest @ .., ws!()] = out {
        out = rest;
    }

    out
}

/// Trim trailing ascii whitespace.
const fn trim_end(bytes: &[u8]) -> &[u8] {
    let mut out = bytes;

    while let [rest @ .., ws!()] = out {
        out = rest;
    }

    out
}
