//! Errors associated with processing TOML.

use core::fmt;
use core::ops::Range;

/// An error raised by the TOML module.
#[derive(Debug)]
pub struct Error {
    span: Range<usize>,
    kind: ErrorKind,
}

impl Error {
    #[inline]
    pub(crate) const fn new(span: Range<usize>, kind: ErrorKind) -> Self {
        Self { span, kind }
    }

    /// Get the range of the input span.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let error = toml::from_slice("a = 1 b = 2\n").unwrap_err();
    /// assert_eq!(error.span(), 6..6);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    /// Get the kind of an error.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let error = toml::from_slice("a = 1 b = 2\n").unwrap_err();
    /// assert_eq!(*error.kind(), toml::ErrorKind::ExpectedNewline);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn kind(&self) -> &ErrorKind {
        &self.kind
    }
}

impl fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (at {}-{})",
            self.kind, self.span.start, self.span.end
        )
    }
}

impl core::error::Error for Error {}

/// The kind of an [`Error`].
///
/// # Examples
///
/// ```
/// use nondestructive::toml;
///
/// const INPUT: &str = "a = 1 b = 2\n";
///
/// let error = toml::from_slice(INPUT).unwrap_err();
/// assert_eq!(*error.kind(), toml::ErrorKind::ExpectedNewline);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The input is not valid UTF-8.
    InvalidUtf8,
    /// Expected a key.
    ExpectedKey,
    /// Expected `=` after a key.
    ExpectedEq,
    /// Expected a value.
    ExpectedValue,
    /// Expected a newline or the end of input after a key-value pair or a
    /// table header.
    ExpectedNewline,
    /// Expected `]` closing a table header.
    ExpectedTableHeaderEnd,
    /// Expected `,` or `]` in an array.
    ExpectedArrayEnd,
    /// Expected `,` or `}` in an inline table.
    ExpectedInlineTableEnd,
    /// A string is missing its closing quote.
    UnterminatedString,
    /// An invalid escape sequence in a basic string.
    InvalidEscape,
    /// A control character which is not allowed where it appears.
    ControlCharacter,
    /// An invalid integer.
    InvalidInteger,
    /// An integer which does not fit in 64 bits.
    IntegerOverflow,
    /// An invalid float.
    InvalidFloat,
    /// A key is defined as a table, but already holds a value which is not a
    /// table.
    NotATable,
    /// Values nested too deeply: a value may be inside of at most 128 tables
    /// and arrays, not counting the root table.
    ///
    /// The tables made by dotted keys and by `[header]`s count, and so do
    /// arrays of tables.
    TooDeep,
    /// An invalid date or time.
    InvalidDatetime,
    /// A key is defined more than once, or a table defined elsewhere, such
    /// as an inline table or a `[header]` table, is extended through dotted
    /// keys.
    DuplicateKey,
    /// A `[header]` defines a table which is already defined.
    DuplicateTable,
    /// A table has no body of its own to replace, such as an inline table
    /// or a table defined by dotted keys.
    ///
    /// See [`TableMut::replace_body`][crate::toml::TableMut::replace_body].
    NoBody,
    /// A `[header]` in the new body of a table is not of one of its
    /// sub-tables.
    ///
    /// See [`TableMut::replace_body`][crate::toml::TableMut::replace_body].
    OutsideTable,
    /// An entry written with `[header]` tables cannot be inserted into an
    /// inline table.
    ///
    /// See [`TableMut::insert_entry`][crate::toml::TableMut::insert_entry].
    InlineHeaders,
    /// The table to insert an entry into is no longer in the document.
    ///
    /// See [`TableMut::insert_entry`][crate::toml::TableMut::insert_entry].
    RemovedTable,
    /// Text follows a value which should be all there is.
    ///
    /// See [`ValueMut::set_raw`][crate::toml::ValueMut::set_raw].
    ExpectedEnd,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            ErrorKind::InvalidUtf8 => "invalid UTF-8",
            ErrorKind::ExpectedKey => "expected a key",
            ErrorKind::ExpectedEq => "expected `=`",
            ErrorKind::ExpectedValue => "expected a value",
            ErrorKind::ExpectedNewline => "expected a newline",
            ErrorKind::ExpectedTableHeaderEnd => "expected `]`",
            ErrorKind::ExpectedArrayEnd => "expected `,` or `]`",
            ErrorKind::ExpectedInlineTableEnd => "expected `,` or `}`",
            ErrorKind::UnterminatedString => "unterminated string",
            ErrorKind::InvalidEscape => "invalid escape sequence",
            ErrorKind::ControlCharacter => "control character not allowed here",
            ErrorKind::InvalidInteger => "invalid integer",
            ErrorKind::IntegerOverflow => "integer out of range",
            ErrorKind::InvalidFloat => "invalid float",
            ErrorKind::NotATable => "key already holds a value which is not a table",
            ErrorKind::TooDeep => "values nested too deeply",
            ErrorKind::InvalidDatetime => "invalid date or time",
            ErrorKind::DuplicateKey => "key is already defined",
            ErrorKind::DuplicateTable => "table is already defined",
            ErrorKind::NoBody => "table has no body of its own",
            ErrorKind::OutsideTable => "header is not of a sub-table of the table",
            ErrorKind::InlineHeaders => {
                "tables with headers cannot be inserted into an inline table"
            }
            ErrorKind::RemovedTable => "table is no longer in the document",
            ErrorKind::ExpectedEnd => "expected the end of the value",
        };

        f.write_str(s)
    }
}
