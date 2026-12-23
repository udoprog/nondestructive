//! Errors associated with processing YAML.

use core::fmt;
use core::ops::Range;

/// An error raised by the YAML module.
#[derive(Debug)]
pub struct Error {
    span: Range<usize>,
    kind: ErrorKind,
}

impl Error {
    /// Construct a new error.
    #[inline]
    pub(crate) const fn new(span: Range<usize>, kind: ErrorKind) -> Self {
        Self { span, kind }
    }

    /// Get the range of the input span.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "[1, 2]\n3\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(error.span(), 7..9);
    /// assert_eq!(&INPUT[error.span()], "3\n");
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
    /// use nondestructive::yaml;
    ///
    /// let error = yaml::from_slice("[1, 2]\n3\n").unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::ExpectedEof);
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
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Expect end of file.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r"
    /// {hello: world}
    /// 42
    /// ";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::ExpectedEof);
    /// assert_eq!(&INPUT[error.span()], "42\n");
    /// ```
    ExpectedEof,
    /// Expected a document end (`...`) or start (`---`) marker before the next
    /// document of a stream.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "--- [a]\nb\n";
    ///
    /// let error = yaml::stream_from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::ExpectedDocumentEnd);
    /// assert_eq!(&INPUT[error.span()], "b\n");
    /// ```
    ExpectedDocumentEnd,
    /// Bad a sequence terminator.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r"[Aristotle, # this is a comment";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadSequenceTerminator);
    /// assert_eq!(&INPUT[error.span()], " # this is a comment");
    /// ```
    BadSequenceTerminator,
    /// Bad mapping separator.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "{name: Aristotle, # this is a comment\n, age: 42}";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadMappingSeparator);
    /// assert_eq!(&INPUT[error.span()], " # this is a comment\n");
    /// ```
    ///
    /// Missing terminator in a non-inline mapping:
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r"
    /// name: Aristotle
    /// age # end";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadMappingSeparator);
    /// assert_eq!(&INPUT[error.span()], "age");
    /// ```
    BadMappingSeparator,
    /// Bad a mapping terminator.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r"{name: Aristotle, # this is a comment";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadMappingTerminator);
    /// assert_eq!(&INPUT[error.span()], " # this is a comment");
    /// ```
    BadMappingTerminator,
    /// Not a valid escape sequence.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r#""hello \o1u world""#;
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadEscape);
    /// assert_eq!(&INPUT[error.span()], "\\o");
    /// ```
    BadEscape,
    /// Bad hex escape.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r#""hello \x1u world""#;
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadHexEscape);
    /// assert_eq!(&INPUT[error.span()], "\\x1u");
    /// ```
    BadHexEscape,
    /// Bad unicode escape.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = r#""hello \ud800 world""#;
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadUnicodeEscape);
    /// assert_eq!(&INPUT[error.span()], "\\ud800");
    /// ```
    BadUnicodeEscape,
    /// A quoted string which is not closed before the end of input. The span
    /// covers the string from its opening quote.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "greeting: 'hello world";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::UnterminatedString);
    /// assert_eq!(&INPUT[error.span()], "'hello world");
    /// ```
    UnterminatedString,
    /// A tag uses a named handle (`!name!`) which no `%TAG` directive of its
    /// document declares. The span covers the handle.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "%TAG !e! tag:example.com,2000:\n--- !e!a 1\n--- !e!b 2\n";
    ///
    /// let error = yaml::stream_from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::UndeclaredTagHandle);
    /// assert_eq!(&INPUT[error.span()], "!e!");
    /// ```
    UndeclaredTagHandle,
    /// A line is not indented enough for the node it continues, or a block
    /// collection is indented with tabs. The span covers the offending
    /// indentation.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: \"a\n\tb\"\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadIndentation);
    /// assert_eq!(&INPUT[error.span()], "\t");
    /// ```
    BadIndentation,
    /// A block collection starts on the line of a mapping key, a node's
    /// properties or a `---` marker, where only a scalar or a flow collection
    /// may follow. The span covers the start of the collection.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: - a\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::UnexpectedBlockCollection);
    /// assert_eq!(&INPUT[error.span()], "- a");
    /// ```
    UnexpectedBlockCollection,
    /// An indicator appears where it may not start a node, such as an empty
    /// entry in a flow sequence or a plain scalar starting with `,`. The span
    /// covers the indicator.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "[a, , b]\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::UnexpectedIndicator);
    /// assert_eq!(&INPUT[error.span()], ",");
    /// ```
    UnexpectedIndicator,
    /// A comment is not separated by whitespace from the text before it.
    /// The span covers the `#`.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: \"value\"# comment\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadComment);
    /// assert_eq!(&INPUT[error.span()], "#");
    /// ```
    BadComment,
    /// The header of a block scalar is malformed: a bad indentation or
    /// chomping indicator, or text after it. The span covers the header.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: |0\n  text\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadBlockScalarHeader);
    /// assert_eq!(&INPUT[error.span()], "|0");
    /// ```
    BadBlockScalarHeader,
    /// A `%YAML` directive is malformed or repeated. The span covers the
    /// directive's line.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "%YAML 1.2 extra\n---\na\n";
    ///
    /// let error = yaml::stream_from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::BadDirective);
    /// assert_eq!(&INPUT[error.span()], "%YAML 1.2 extra");
    /// ```
    BadDirective,
    /// Directives are not followed by a `---` marker. The span covers the
    /// directives.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "%YAML 1.2\n...\n";
    ///
    /// let error = yaml::stream_from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::ExpectedDocumentStart);
    /// assert_eq!(&INPUT[error.span()], "%YAML 1.2\n");
    /// ```
    ExpectedDocumentStart,
    /// A `---` or `...` marker appears inside a quoted scalar or a flow
    /// collection. The span covers the marker.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: [a,\n---\n]\n";
    ///
    /// let error = yaml::stream_from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::UnexpectedDocumentMarker);
    /// assert_eq!(&INPUT[error.span()], "---");
    /// ```
    UnexpectedDocumentMarker,
    /// A node has two anchors or two tags. The span covers the second one.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: &a\n  &b value\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::DuplicateProperty);
    /// assert_eq!(&INPUT[error.span()], "&b");
    /// ```
    DuplicateProperty,
    /// An alias has an anchor or a tag, which it may not have. The span covers
    /// the alias.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "key: &a *b\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::AliasWithProperties);
    /// assert_eq!(&INPUT[error.span()], "*b");
    /// ```
    AliasWithProperties,
    /// An implicit key spans several lines. The span covers the key.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// const INPUT: &str = "\"a\nb\": c\n";
    ///
    /// let error = yaml::from_slice(INPUT).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::MultilineImplicitKey);
    /// assert_eq!(&INPUT[error.span()], "\"a\nb\"");
    /// ```
    MultilineImplicitKey,
    /// Values nested too deeply: a value may be inside of at most 128 mappings
    /// and sequences, counting the root. The span covers the start of the
    /// collection whose values are too deep.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// let input = "[".repeat(129) + "1" + &"]".repeat(129);
    ///
    /// let error = yaml::from_slice(&input).unwrap_err();
    /// assert_eq!(*error.kind(), yaml::ErrorKind::TooDeep);
    /// assert_eq!(error.span(), 128..129);
    /// ```
    TooDeep,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::ExpectedEof => write!(f, "expected end-of-file"),
            ErrorKind::ExpectedDocumentEnd => write!(f, "expected document end"),
            ErrorKind::BadSequenceTerminator => write!(f, "bad sequence terminator"),
            ErrorKind::BadMappingSeparator => write!(f, "bad mapping separator"),
            ErrorKind::BadMappingTerminator => write!(f, "bad mapping terminator"),
            ErrorKind::BadEscape => write!(f, "bad escape"),
            ErrorKind::BadHexEscape => write!(f, "bad hex escape"),
            ErrorKind::BadUnicodeEscape => write!(f, "bad unicode escape"),
            ErrorKind::UnterminatedString => write!(f, "unterminated string"),
            ErrorKind::UndeclaredTagHandle => write!(f, "undeclared tag handle"),
            ErrorKind::BadIndentation => write!(f, "bad indentation"),
            ErrorKind::UnexpectedBlockCollection => write!(f, "unexpected block collection"),
            ErrorKind::UnexpectedIndicator => write!(f, "unexpected indicator"),
            ErrorKind::BadComment => write!(f, "comment not preceded by whitespace"),
            ErrorKind::BadBlockScalarHeader => write!(f, "bad block scalar header"),
            ErrorKind::BadDirective => write!(f, "bad directive"),
            ErrorKind::ExpectedDocumentStart => write!(f, "expected document start"),
            ErrorKind::UnexpectedDocumentMarker => write!(f, "unexpected document marker"),
            ErrorKind::DuplicateProperty => write!(f, "duplicate node property"),
            ErrorKind::AliasWithProperties => write!(f, "alias with properties"),
            ErrorKind::MultilineImplicitKey => write!(f, "multi-line implicit key"),
            ErrorKind::TooDeep => write!(f, "values nested too deeply"),
        }
    }
}
