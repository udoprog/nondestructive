use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use std::collections::HashMap;

use crate::toml::data::{ArrayItem, Data, Id, InlineItem, Item, Raw, StringKind, TableKind};
use crate::toml::datetime;
use crate::toml::{Document, Error, ErrorKind};

/// Values inside of more tables and arrays than this, not counting the root,
/// are rejected rather than risking the stack.
const MAX_DEPTH: usize = 128;

/// Tables with more keys than this are searched through an index.
const INDEX_LEN: usize = 128;

pub(crate) struct Parser<'a> {
    input: &'a str,
    pos: usize,
    data: Data,
    /// Tables created by dotted keys, which only dotted keys may extend.
    dotted: BTreeSet<Id>,
    /// The entries of each table with more than [`INDEX_LEN`] keys.
    index: HashMap<Id, HashMap<Box<str>, Id>>,
}

struct Key {
    raw: Box<str>,
    path: Vec<Box<str>>,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(input: &'a str) -> Self {
        Self {
            input,
            pos: 0,
            data: Data::default(),
            dotted: BTreeSet::new(),
            index: HashMap::new(),
        }
    }

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.pos).copied()
    }

    #[inline]
    fn peek_at(&self, n: usize) -> Option<u8> {
        self.input.as_bytes().get(self.pos.checked_add(n)?).copied()
    }

    #[inline]
    fn starts_with(&self, s: &str) -> bool {
        self.rest().starts_with(s)
    }

    #[inline]
    fn rest(&self) -> &'a str {
        self.input.get(self.pos..).unwrap_or_default()
    }

    #[inline]
    fn bump(&mut self, n: usize) {
        self.pos = self.pos.saturating_add(n).min(self.input.len());
    }

    #[inline]
    fn slice(&self, start: usize) -> Box<str> {
        self.input.get(start..self.pos).unwrap_or_default().into()
    }

    #[inline]
    fn error(&self, start: usize, kind: ErrorKind) -> Error {
        Error::new(start..self.pos, kind)
    }

    /// Error spanning the next character.
    fn error_here(&mut self, kind: ErrorKind) -> Error {
        let start = self.pos;
        let len = self.rest().chars().next().map_or(0, char::len_utf8);
        Error::new(start..start.saturating_add(len), kind)
    }

    fn is_newline(&self) -> bool {
        matches!(self.peek(), Some(b'\n')) || self.starts_with("\r\n")
    }

    fn skip_ws(&mut self) {
        while let Some(b' ' | b'\t') = self.peek() {
            self.bump(1);
        }
    }

    fn skip_comment(&mut self) -> Result<(), Error> {
        if self.peek() != Some(b'#') {
            return Ok(());
        }

        while let Some(b) = self.peek() {
            if self.is_newline() {
                break;
            }

            if matches!(b, b'\0'..=b'\x08' | b'\x0a'..=b'\x1f' | b'\x7f') {
                return Err(self.error_here(ErrorKind::ControlCharacter));
            }

            self.bump(1);
        }

        Ok(())
    }

    /// Skip whitespace, comments and newlines.
    fn skip_trivia(&mut self) -> Result<(), Error> {
        loop {
            self.skip_ws();
            self.skip_comment()?;

            if self.peek() == Some(b'\n') {
                self.bump(1);
            } else if self.starts_with("\r\n") {
                self.bump(2);
            } else {
                return Ok(());
            }
        }
    }

    /// Check that only whitespace and a comment remain on the line, without
    /// consuming them.
    fn expect_line_end(&mut self) -> Result<(), Error> {
        let start = self.pos;
        self.skip_ws();
        self.skip_comment()?;
        let ok = self.peek().is_none() || self.is_newline();
        let end = self.pos;
        self.pos = start;

        if !ok {
            return Err(Error::new(end..end, ErrorKind::ExpectedNewline));
        }

        Ok(())
    }

    fn expect(&mut self, b: u8, kind: ErrorKind) -> Result<(), Error> {
        if self.peek() != Some(b) {
            return Err(self.error_here(kind));
        }

        self.bump(1);
        Ok(())
    }

    /// Parse `input` as exactly one value nested `depth` deep, adding it to
    /// `data` and returning its identifier. Nothing is added to `data` on
    /// errors.
    pub(crate) fn parse_value_into(
        input: &'a str,
        data: &mut Data,
        depth: usize,
    ) -> Result<Id, Error> {
        let len = data.len();

        let mut parser = Self {
            input,
            pos: 0,
            data: core::mem::take(data),
            dotted: BTreeSet::new(),
            index: HashMap::new(),
        };

        let result = match parser.parse_value(depth) {
            Ok(id) if parser.peek().is_none() => Ok(id),
            Ok(..) => Err(Error::new(parser.pos..input.len(), ErrorKind::ExpectedEnd)),
            Err(error) => Err(error),
        };

        *data = parser.data;

        if result.is_err() {
            data.truncate(len);
        }

        result
    }

    /// Decode a single key segment written as `raw`, such as `a` or
    /// `"a b"`.
    pub(crate) fn decode_key_segment(raw: &'a str) -> Option<Box<str>> {
        let mut parser = Self::new(raw);
        let segment = parser.parse_key_segment().ok()?;
        parser.peek().is_none().then_some(segment)
    }

    pub(crate) fn parse_document(mut self) -> Result<Document, Error> {
        let root = self.data.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Root,
        });
        let mut current = root;
        // The depth of the values in `current`.
        let mut current_depth = 0;
        let mut items = Vec::new();

        let suffix = loop {
            let start = self.pos;
            self.skip_trivia()?;
            let prefix = self.slice(start);

            match self.peek() {
                None => break prefix,
                Some(b'[') => {
                    let start = self.pos;
                    let array = self.peek_at(1) == Some(b'[');
                    self.bump(if array { 2 } else { 1 });
                    self.skip_ws();
                    let key = self.parse_key(0)?;
                    self.skip_ws();
                    self.expect(b']', ErrorKind::ExpectedTableHeaderEnd)?;

                    if array {
                        self.expect(b']', ErrorKind::ExpectedTableHeaderEnd)?;
                    }

                    let Some((last, parents)) = key.path.split_last() else {
                        return Err(self.error(start, ErrorKind::ExpectedKey));
                    };

                    let mut table = root;
                    let mut section = root;
                    let mut rel = Vec::new();
                    let mut depth = 0usize;

                    for segment in parents {
                        let (next, levels) =
                            self.descend(table, segment, start, true, section, &rel)?;
                        table = next;
                        depth = depth.saturating_add(levels);

                        if matches!(self.kind(table), Some(TableKind::Dotted { .. })) {
                            rel.push(segment.clone());
                        } else {
                            section = table;
                            rel.clear();
                        }
                    }

                    if array {
                        depth = depth.saturating_add(1);
                    }

                    // The key alone is within the limit, but the arrays of
                    // tables it goes through count too.
                    if depth > MAX_DEPTH {
                        return Err(self.error(start, ErrorKind::TooDeep));
                    }

                    current_depth = depth.saturating_add(1);

                    current = if array {
                        self.push_table(table, last, start)?
                    } else {
                        self.define_table(table, last, start)?
                    };

                    items.push(Item::Table {
                        prefix,
                        header: self.slice(start),
                        table: current,
                    });
                }
                Some(_) => {
                    let (key, eq, value) = self.parse_key_value(current, current_depth)?;

                    items.push(Item::KeyValue {
                        prefix,
                        key: key.raw,
                        path: key.path,
                        eq,
                        value,
                        table: current,
                    });
                }
            }

            self.expect_line_end()?;
        };

        self.data.items = items;
        self.data.suffix = suffix;
        Ok(Document::from_parsed(self.data, root))
    }

    fn kind(&self, table: Id) -> Option<&TableKind> {
        match self.data.get(table)? {
            Raw::Table { kind, .. } => Some(kind),
            _ => None,
        }
    }

    fn lookup(&self, table: Id, key: &str, start: usize) -> Result<Option<Id>, Error> {
        let Some(Raw::Table { entries, .. }) = self.data.get(table) else {
            return Err(self.error(start, ErrorKind::NotATable));
        };

        if entries.len() > INDEX_LEN {
            if let Some(index) = self.index.get(&table) {
                return Ok(index.get(key).copied());
            }
        }

        Ok(entries.iter().find(|(k, _)| **k == *key).map(|&(_, id)| id))
    }

    /// Find or create the table `key` in `table`, as a parent in a table
    /// header if `header` is set, else as a parent in a dotted key.
    ///
    /// A header may descend into any table that is not inline, and into the
    /// last table of an array of tables. A dotted key may only descend into
    /// tables without a header of their own, which it then defines. A
    /// created table is dotted, written as `rel.key` in `section`.
    ///
    /// Returns the table with the number of levels it is below `table`.
    fn descend(
        &mut self,
        table: Id,
        key: &str,
        start: usize,
        header: bool,
        section: Id,
        rel: &[Box<str>],
    ) -> Result<(Id, usize), Error> {
        if let Some(id) = self.lookup(table, key, start)? {
            let kind = match self.data.get(id) {
                Some(Raw::Table { .. }) if header => return Ok((id, 1)),
                Some(Raw::Table {
                    kind: TableKind::Dotted { .. },
                    ..
                }) => {
                    if let Some(Raw::Table {
                        kind: TableKind::Dotted { implicit, .. },
                        ..
                    }) = self.data.get_mut(id)
                    {
                        *implicit = false;
                    }

                    self.dotted.insert(id);
                    return Ok((id, 1));
                }
                Some(Raw::TableArray(tables)) if header => match tables.last() {
                    Some(&last) => return Ok((last, 2)),
                    None => ErrorKind::NotATable,
                },
                Some(Raw::Table { .. } | Raw::TableArray(..) | Raw::InlineTable { .. }) => {
                    ErrorKind::DuplicateKey
                }
                _ => ErrorKind::NotATable,
            };

            return Err(self.error(start, kind));
        }

        let mut path = rel.to_vec();
        path.push(key.into());

        let id = self.data.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Dotted {
                section,
                path,
                implicit: header,
            },
        });

        if !header {
            self.dotted.insert(id);
        }

        self.push(table, key.into(), id, start)?;
        Ok((id, 1))
    }

    /// Define the table `key` in `table` through a `[header]`. Only a table
    /// created implicitly by the parents of an earlier header may be defined
    /// again.
    fn define_table(&mut self, table: Id, key: &str, start: usize) -> Result<Id, Error> {
        let Some(id) = self.lookup(table, key, start)? else {
            let id = self.data.insert(Raw::Table {
                entries: Vec::new(),
                kind: TableKind::Header,
            });

            self.push(table, key.into(), id, start)?;
            return Ok(id);
        };

        let implicit = !self.dotted.contains(&id);

        let kind = match self.data.get_mut(id) {
            Some(Raw::Table { kind, .. })
                if implicit && matches!(kind, TableKind::Dotted { .. }) =>
            {
                let old = core::mem::replace(kind, TableKind::Header);

                if let TableKind::Dotted { section, path, .. } = old {
                    self.rehome(section, &path, id);
                }

                return Ok(id);
            }
            Some(Raw::Table { .. } | Raw::TableArray(..) | Raw::InlineTable { .. }) => {
                ErrorKind::DuplicateTable
            }
            _ => ErrorKind::NotATable,
        };

        Err(self.error(start, kind))
    }

    /// Move the implicit tables written as `path.rest` in `section` to the
    /// section of `table`, which now has a header, as `rest`.
    fn rehome(&mut self, section: Id, path: &[Box<str>], table: Id) {
        // They are all below `table`, with only tables like them between.
        let mut stack = alloc::vec![table];

        while let Some(current) = stack.pop() {
            let children = match self.data.get(current) {
                Some(Raw::Table { entries, .. }) => entries.iter().map(|e| e.1).collect::<Vec<_>>(),
                _ => continue,
            };

            for id in children {
                let Some(Raw::Table {
                    kind:
                        TableKind::Dotted {
                            section: s,
                            path: p,
                            ..
                        },
                    ..
                }) = self.data.get_mut(id)
                else {
                    continue;
                };

                if *s != section {
                    continue;
                }

                if let Some(rest) = p.strip_prefix(path) {
                    *p = rest.to_vec();
                    *s = table;
                    stack.push(id);
                }
            }
        }
    }

    /// Append a new table to the array of tables `key` in `table`, creating
    /// the array if it is missing.
    fn push_table(&mut self, table: Id, key: &str, start: usize) -> Result<Id, Error> {
        let existing = self.lookup(table, key, start)?;

        let id = self.data.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Header,
        });

        let Some(existing) = existing else {
            let array = self.data.insert(Raw::TableArray(alloc::vec![id]));
            self.push(table, key.into(), array, start)?;
            return Ok(id);
        };

        let Some(Raw::TableArray(tables)) = self.data.get_mut(existing) else {
            let kind = match self.data.get(existing) {
                Some(Raw::Table { .. } | Raw::InlineTable { .. }) => ErrorKind::DuplicateTable,
                _ => ErrorKind::NotATable,
            };

            return Err(self.error(start, kind));
        };

        tables.push(id);
        Ok(id)
    }

    /// Add `key` to `table`, which must not have it already.
    fn push(&mut self, table: Id, key: Box<str>, value: Id, start: usize) -> Result<(), Error> {
        let Some(Raw::Table { entries, .. }) = self.data.get_mut(table) else {
            return Err(self.error(start, ErrorKind::NotATable));
        };

        if entries.len() >= INDEX_LEN {
            self.index
                .entry(table)
                .or_insert_with(|| entries.iter().cloned().collect())
                .insert(key.clone(), value);
        }

        entries.push((key, value));
        Ok(())
    }

    /// Parse `key = value`, inserting the value into `table`, which is the
    /// section the key-value pair is written in and whose values are nested
    /// `depth` deep.
    fn parse_key_value(&mut self, table: Id, depth: usize) -> Result<(Key, Box<str>, Id), Error> {
        let start = self.pos;
        let key = self.parse_key(depth)?;

        let eq_start = self.pos;
        self.skip_ws();
        self.expect(b'=', ErrorKind::ExpectedEq)?;
        self.skip_ws();
        let eq = self.slice(eq_start);

        let Some((last, parents)) = key.path.split_last() else {
            return Err(self.error(start, ErrorKind::ExpectedKey));
        };

        let value = self.parse_value(depth.saturating_add(parents.len()))?;

        let section = table;
        let mut table = table;

        for (n, segment) in parents.iter().enumerate() {
            let rel = parents.get(..n).unwrap_or_default();
            (table, _) = self.descend(table, segment, start, false, section, rel)?;
        }

        if self.lookup(table, last, start)?.is_some() {
            return Err(self.error(start, ErrorKind::DuplicateKey));
        }

        self.push(table, last.clone(), value, start)?;
        Ok((key, eq, value))
    }

    /// Parse a possibly dotted key, whose first segment is nested `depth`
    /// deep and each one after it one deeper.
    fn parse_key(&mut self, depth: usize) -> Result<Key, Error> {
        let start = self.pos;
        let mut path = Vec::new();

        loop {
            let segment_start = self.pos;
            let segment = self.parse_key_segment()?;

            if depth.saturating_add(path.len()) > MAX_DEPTH {
                return Err(self.error(segment_start, ErrorKind::TooDeep));
            }

            path.push(segment);

            let save = self.pos;
            self.skip_ws();

            if self.peek() == Some(b'.') {
                self.bump(1);
                self.skip_ws();
            } else {
                self.pos = save;
                break;
            }
        }

        Ok(Key {
            raw: self.slice(start),
            path,
        })
    }

    fn parse_key_segment(&mut self) -> Result<Box<str>, Error> {
        let start = self.pos;

        match self.peek() {
            Some(b'"') => {
                self.bump(1);
                Ok(self.parse_basic(start, false)?.into())
            }
            Some(b'\'') => {
                self.bump(1);
                Ok(self.parse_literal(start, false)?.into())
            }
            _ => {
                while let Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-') = self.peek()
                {
                    self.bump(1);
                }

                if self.pos == start {
                    return Err(self.error_here(ErrorKind::ExpectedKey));
                }

                Ok(self.slice(start))
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<Id, Error> {
        let start = self.pos;

        if depth > MAX_DEPTH {
            return Err(self.error_here(ErrorKind::TooDeep));
        }

        let raw = match self.peek() {
            Some(b'"') => {
                let (kind, value) = if self.starts_with("\"\"\"") {
                    self.bump(3);
                    (StringKind::MultilineBasic, self.parse_basic(start, true)?)
                } else {
                    self.bump(1);
                    (StringKind::Basic, self.parse_basic(start, false)?)
                };

                Raw::String {
                    kind,
                    raw: self.slice(start),
                    value: value.into(),
                }
            }
            Some(b'\'') => {
                let (kind, value) = if self.starts_with("'''") {
                    self.bump(3);
                    (
                        StringKind::MultilineLiteral,
                        self.parse_literal(start, true)?,
                    )
                } else {
                    self.bump(1);
                    (StringKind::Literal, self.parse_literal(start, false)?)
                };

                Raw::String {
                    kind,
                    raw: self.slice(start),
                    value: value.into(),
                }
            }
            Some(b'[') => self.parse_array(depth)?,
            Some(b'{') => return self.parse_inline_table(depth),
            Some(b'+' | b'-' | b'.' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'_') => {
                self.parse_token()?
            }
            _ => return Err(self.error_here(ErrorKind::ExpectedValue)),
        };

        Ok(self.data.insert(raw))
    }

    /// Parse a bare value: a boolean, number or date.
    fn parse_token(&mut self) -> Result<Raw, Error> {
        let start = self.pos;
        self.bump_token();

        // A date followed by a space and a time is one date-time.
        if is_date(self.input.get(start..self.pos).unwrap_or_default())
            && self.peek() == Some(b' ')
            && self.peek_at(1).is_some_and(|b| b.is_ascii_digit())
            && self.peek_at(2).is_some_and(|b| b.is_ascii_digit())
            && self.peek_at(3) == Some(b':')
        {
            self.bump(1);
            self.bump_token();
        }

        let raw = self.slice(start);

        match &*raw {
            "true" => return Ok(Raw::Bool(true)),
            "false" => return Ok(Raw::Bool(false)),
            "inf" | "nan" => {}
            _ if raw.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') => {
                return Err(self.error(start, ErrorKind::ExpectedValue));
            }
            _ => {}
        }

        if is_datetime(&raw) {
            let Some(value) = datetime::parse(&raw) else {
                return Err(self.error(start, ErrorKind::InvalidDatetime));
            };

            return Ok(Raw::Datetime { raw, value });
        }

        let bytes = raw.as_bytes();
        let radix = matches!(bytes, [b'0', b'x' | b'o' | b'b', ..]);

        if !radix
            && bytes
                .iter()
                .any(|b| matches!(b, b'.' | b'e' | b'E' | b'i' | b'n'))
        {
            let Some(value) = parse_float(&raw) else {
                return Err(self.error(start, ErrorKind::InvalidFloat));
            };

            return Ok(Raw::Float { raw, value });
        }

        match parse_integer(&raw) {
            Ok(value) => Ok(Raw::Integer { raw, value }),
            Err(kind) => Err(self.error(start, kind)),
        }
    }

    fn bump_token(&mut self) {
        while let Some(b'+' | b'-' | b'.' | b':' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'_') =
            self.peek()
        {
            self.bump(1);
        }
    }

    /// Parse the rest of a basic string after its opening quotes.
    fn parse_basic(&mut self, start: usize, multiline: bool) -> Result<String, Error> {
        let mut out = String::new();

        if multiline {
            self.skip_newline();
        }

        loop {
            let Some(c) = self.rest().chars().next() else {
                return Err(self.error(start, ErrorKind::UnterminatedString));
            };

            match c {
                '"' if !multiline => {
                    self.bump(1);
                    break;
                }
                '"' if self.starts_with("\"\"\"") => {
                    self.close_multiline(b'"', &mut out)?;
                    break;
                }
                '\\' => {
                    let escape = self.pos;
                    self.bump(1);

                    if multiline && self.skip_line_ending_backslash() {
                        continue;
                    }

                    let c = self.parse_escape(escape)?;
                    out.push(c);
                }
                _ => self.string_char(c, start, multiline, &mut out)?,
            }
        }

        Ok(out)
    }

    /// Parse the rest of a literal string after its opening quotes.
    fn parse_literal(&mut self, start: usize, multiline: bool) -> Result<String, Error> {
        let mut out = String::new();

        if multiline {
            self.skip_newline();
        }

        loop {
            let Some(c) = self.rest().chars().next() else {
                return Err(self.error(start, ErrorKind::UnterminatedString));
            };

            match c {
                '\'' if !multiline => {
                    self.bump(1);
                    break;
                }
                '\'' if self.starts_with("'''") => {
                    self.close_multiline(b'\'', &mut out)?;
                    break;
                }
                _ => self.string_char(c, start, multiline, &mut out)?,
            }
        }

        Ok(out)
    }

    /// Consume one character of string content.
    fn string_char(
        &mut self,
        c: char,
        start: usize,
        multiline: bool,
        out: &mut String,
    ) -> Result<(), Error> {
        if multiline && self.starts_with("\r\n") {
            out.push_str("\r\n");
            self.bump(2);
            return Ok(());
        }

        match c {
            '\n' if multiline => {}
            '\n' => return Err(self.error(start, ErrorKind::UnterminatedString)),
            '\t' => {}
            '\0'..='\x1f' | '\x7f' => return Err(self.error_here(ErrorKind::ControlCharacter)),
            _ => {}
        }

        out.push(c);
        self.bump(c.len_utf8());
        Ok(())
    }

    /// Close a multi-line string at a run of three to five quotes, the
    /// quotes beyond three being content.
    fn close_multiline(&mut self, quote: u8, out: &mut String) -> Result<(), Error> {
        let start = self.pos;
        let mut n = 0usize;

        while self.peek() == Some(quote) {
            n = n.saturating_add(1);
            self.bump(1);
        }

        if n > 5 {
            return Err(self.error(start, ErrorKind::UnterminatedString));
        }

        for _ in 3..n {
            out.push(char::from(quote));
        }

        Ok(())
    }

    fn skip_newline(&mut self) {
        if self.peek() == Some(b'\n') {
            self.bump(1);
        } else if self.starts_with("\r\n") {
            self.bump(2);
        }
    }

    /// After a backslash in a multi-line basic string: if only whitespace
    /// remains on the line, skip it and all whitespace and newlines after.
    fn skip_line_ending_backslash(&mut self) -> bool {
        let save = self.pos;
        self.skip_ws();

        if !self.is_newline() {
            self.pos = save;
            return false;
        }

        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n')) || self.starts_with("\r\n") {
            self.bump(1);
        }

        true
    }

    /// Parse an escape after its backslash.
    fn parse_escape(&mut self, start: usize) -> Result<char, Error> {
        let c = match self.peek() {
            Some(b'b') => '\x08',
            Some(b't') => '\t',
            Some(b'n') => '\n',
            Some(b'f') => '\x0c',
            Some(b'r') => '\r',
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'u') => return self.parse_unicode(start, 4),
            Some(b'U') => return self.parse_unicode(start, 8),
            _ => {
                self.bump(1);
                return Err(self.error(start, ErrorKind::InvalidEscape));
            }
        };

        self.bump(1);
        Ok(c)
    }

    fn parse_unicode(&mut self, start: usize, len: usize) -> Result<char, Error> {
        self.bump(1);
        let digits = self.rest().get(..len);
        self.bump(len);

        digits
            .filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|d| u32::from_str_radix(d, 16).ok())
            .and_then(char::from_u32)
            .ok_or_else(|| self.error(start, ErrorKind::InvalidEscape))
    }

    fn parse_array(&mut self, depth: usize) -> Result<Raw, Error> {
        self.bump(1);
        let mut items = Vec::new();

        let trailing = loop {
            let start = self.pos;
            self.skip_trivia()?;
            let prefix = self.slice(start);

            if self.peek() == Some(b']') {
                self.bump(1);
                break prefix;
            }

            let value = self.parse_value(depth.saturating_add(1))?;

            let start = self.pos;
            self.skip_trivia()?;
            let suffix = self.slice(start);

            match self.peek() {
                Some(b',') => {
                    self.bump(1);
                    items.push(ArrayItem {
                        prefix,
                        value,
                        suffix,
                        comma: true,
                    });
                }
                Some(b']') => {
                    self.bump(1);
                    items.push(ArrayItem {
                        prefix,
                        value,
                        suffix,
                        comma: false,
                    });
                    break Box::default();
                }
                _ => return Err(self.error_here(ErrorKind::ExpectedArrayEnd)),
            }
        };

        Ok(Raw::Array { items, trailing })
    }

    fn parse_inline_table(&mut self, depth: usize) -> Result<Id, Error> {
        self.bump(1);
        // Reserved for the inline table, which its logical table refers to.
        let owner = self.data.insert(Raw::Bool(false));

        let table = self.data.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Inline { owner },
        });
        let mut items = Vec::new();

        let trailing = loop {
            let start = self.pos;
            self.skip_ws();
            let prefix = self.slice(start);

            if self.peek() == Some(b'}') {
                if items.last().is_some_and(|item: &InlineItem| item.comma) {
                    return Err(self.error_here(ErrorKind::ExpectedKey));
                }

                self.bump(1);
                break prefix;
            }

            let (Key { raw: key, path }, eq, value) =
                self.parse_key_value(table, depth.saturating_add(1))?;

            let start = self.pos;
            self.skip_ws();
            let suffix = self.slice(start);

            match self.peek() {
                Some(b',') => {
                    self.bump(1);
                    items.push(InlineItem {
                        prefix,
                        key,
                        path,
                        eq,
                        value,
                        suffix,
                        comma: true,
                    });
                }
                Some(b'}') => {
                    self.bump(1);
                    items.push(InlineItem {
                        prefix,
                        key,
                        path,
                        eq,
                        value,
                        suffix,
                        comma: false,
                    });
                    break Box::default();
                }
                _ => return Err(self.error_here(ErrorKind::ExpectedInlineTableEnd)),
            }
        };

        if let Some(raw) = self.data.get_mut(owner) {
            *raw = Raw::InlineTable {
                items,
                trailing,
                table,
            };
        }

        Ok(owner)
    }
}

/// Test if a bare token looks like a date or time.
fn is_datetime(raw: &str) -> bool {
    let b = raw.as_bytes();
    raw.contains(':')
        || matches!(
            b,
            [b'0'..=b'9', b'0'..=b'9', b'0'..=b'9', b'0'..=b'9', b'-', ..]
        )
}

/// Test if a bare token is exactly a date, like `1979-05-27`.
fn is_date(raw: &str) -> bool {
    matches!(
        raw.as_bytes(),
        [
            b'0'..=b'9',
            b'0'..=b'9',
            b'0'..=b'9',
            b'0'..=b'9',
            b'-',
            b'0'..=b'9',
            b'0'..=b'9',
            b'-',
            b'0'..=b'9',
            b'0'..=b'9'
        ]
    )
}

/// Check that `digits` are digits accepted by `is_digit` with single
/// underscores only between them.
fn valid_digits(digits: &str, is_digit: fn(u8) -> bool) -> bool {
    let b = digits.as_bytes();

    matches!(b.first(), Some(&d) if is_digit(d))
        && matches!(b.last(), Some(&d) if is_digit(d))
        && b.iter().all(|&d| d == b'_' || is_digit(d))
        && !digits.contains("__")
}

fn parse_integer(raw: &str) -> Result<i64, ErrorKind> {
    let (radix, digits, negative) = if let Some(d) = raw.strip_prefix("0x") {
        (16, d, false)
    } else if let Some(d) = raw.strip_prefix("0o") {
        (8, d, false)
    } else if let Some(d) = raw.strip_prefix("0b") {
        (2, d, false)
    } else if let Some(d) = raw.strip_prefix('-') {
        (10, d, true)
    } else {
        (10, raw.strip_prefix('+').unwrap_or(raw), false)
    };

    let is_digit: fn(u8) -> bool = match radix {
        16 => |b| b.is_ascii_hexdigit(),
        8 => |b| matches!(b, b'0'..=b'7'),
        2 => |b| matches!(b, b'0' | b'1'),
        _ => |b| b.is_ascii_digit(),
    };

    if !valid_digits(digits, is_digit)
        || (radix == 10 && digits.len() > 1 && digits.starts_with('0'))
    {
        return Err(ErrorKind::InvalidInteger);
    }

    let mut value = 0i64;

    for c in digits.chars() {
        let Some(d) = c.to_digit(radix) else {
            continue;
        };

        let d = i64::from(d);

        // Accumulate negative numbers as such so that `i64::MIN` fits.
        value = value
            .checked_mul(i64::from(radix))
            .and_then(|v| {
                if negative {
                    v.checked_sub(d)
                } else {
                    v.checked_add(d)
                }
            })
            .ok_or(ErrorKind::IntegerOverflow)?;
    }

    Ok(value)
}

fn parse_float(raw: &str) -> Option<f64> {
    let unsigned = raw
        .strip_prefix('+')
        .or_else(|| raw.strip_prefix('-'))
        .unwrap_or(raw);

    match unsigned {
        "inf" | "nan" => {
            let value = if unsigned == "inf" {
                f64::INFINITY
            } else {
                f64::NAN
            };

            return Some(if raw.starts_with('-') { -value } else { value });
        }
        _ => {}
    }

    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(n) => (unsigned.get(..n)?, Some(unsigned.get(n.checked_add(1)?..)?)),
        None => (unsigned, None),
    };

    let (int, frac) = match mantissa.split_once('.') {
        Some((int, frac)) => (int, Some(frac)),
        None => (mantissa, None),
    };

    let is_digit: fn(u8) -> bool = |b| b.is_ascii_digit();

    if !valid_digits(int, is_digit) || (int.len() > 1 && int.starts_with('0')) {
        return None;
    }

    if frac.is_some_and(|f| !valid_digits(f, is_digit)) {
        return None;
    }

    if let Some(e) = exponent {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);

        if !valid_digits(e, is_digit) {
            return None;
        }
    }

    if frac.is_none() && exponent.is_none() {
        return None;
    }

    raw.replace('_', "").parse().ok()
}
