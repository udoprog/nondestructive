use core::fmt;

use alloc::vec;
use alloc::vec::Vec;

use bstr::{BStr, ByteSlice};
#[cfg(feature = "serde-edits")]
use serde::{Deserialize, Serialize};

use crate::yaml::data::{Data, Id};
use crate::yaml::raw::{self, Raw};
use crate::yaml::sink::FmtSink;
use crate::yaml::{Any, Mapping, Number, Sequence, String};

/// The kind of a multiline string.
#[derive(Default, Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Chomp {
    /// This is the `-` chomping indicator, which strips the final line break.
    Strip,
    /// This is the default chomping indicator, which keeps a single final line
    /// break.
    #[default]
    Clip,
    /// This is the `+` chomping indicator, which keeps all final line breaks as
    /// part of the content.
    Keep,
}

impl Chomp {
    pub(crate) fn as_byte(self) -> Option<u8> {
        match self {
            Chomp::Strip => Some(b'-'),
            Chomp::Clip => None,
            Chomp::Keep => Some(b'+'),
        }
    }
}

/// The kind of a string.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum StringKind {
    /// A bare string, without any escaping.
    Bare,
    /// A single-quoted string.
    ///
    /// ```yaml
    /// 'Hello World'
    /// ```
    Single,
    /// A double-quoted string.
    ///
    /// ```yaml
    /// "Hello\nWorld"
    /// ```
    Double,
}

/// The kind of a block.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Block {
    /// The literal `|` block, with a chomping mode as indicated by [`Chomp`].
    ///
    /// ```yaml
    /// |
    ///   Hello
    ///   World
    /// ```
    Literal(Chomp),
    /// The folded `>` block, with a chomping mode as indicated by [`Chomp`].
    /// Line breaks are converted into a single `' '` space.
    ///
    /// ```yaml
    /// >
    ///   Hello
    ///   World
    /// ```
    Folded(Chomp),
}

/// Separator to use when separating the value from its key or sequence marker.
///
/// ```yaml
/// -   hello
/// - world
/// ```
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Separator<'a> {
    /// Automatically figure out which separator to use.
    ///
    /// In a mapping this is `" "`. In a sequence it is the spacing before the
    /// value of a neighbouring item, without any anchor, tag or comment: the
    /// last item when pushing, and the one at the index when inserting. Without
    /// such spacing it is `" "` in a block sequence and nothing in a flow
    /// sequence.
    Auto,
    /// A custom separator.
    ///
    /// # Legal separators
    ///
    /// The only legal separator in YAML is spaces, but this can technically
    /// contain anything and will be literally embedded in the generated YAML.
    /// It is up to the caller to ensure nothing but spaces is used or suffer
    /// the consequences.
    Custom(&'a str),
}

/// The kind of a null value.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Encode, musli_core02::Decode),
    musli(crate = musli_core02)
)]
#[non_exhaustive]
pub enum Null {
    /// A keyword `null` value.
    Keyword,
    /// A tilde `~` null value.
    Tilde,
    /// An empty null value.
    Empty,
}

/// A value inside of the document.
///
/// # Examples
///
/// ```
/// use nondestructive::yaml;
///
/// let doc = yaml::from_slice("string")?;
/// assert_eq!(doc.as_ref().as_str(), Some("string"));
///
/// let doc = yaml::from_slice("\"a double-quoted string\"")?;
/// assert_eq!(doc.as_ref().as_str(), Some("a double-quoted string"));
///
/// let doc = yaml::from_slice("'a single-quoted string'")?;
/// assert_eq!(doc.as_ref().as_str(), Some("a single-quoted string"));
///
/// let doc = yaml::from_slice("'It''s a bargain!'")?;
/// assert_eq!(doc.as_ref().as_str(), Some("It's a bargain!"));
///
/// # Ok::<_, anyhow::Error>(())
/// ```
///
/// [`Value`] is [`Copy`], since it only borrows from the document:
///
/// ```
/// use nondestructive::yaml;
///
/// let doc = yaml::from_slice("42")?;
/// let a = doc.as_ref();
/// let b = a;
/// assert_eq!(a.as_u32(), b.as_u32());
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone, Copy)]
pub struct Value<'a> {
    pub(crate) data: &'a Data,
    pub(crate) id: Id,
}

macro_rules! as_number {
    ($name:ident, $ty:ty, $doc:literal, $lit:literal) => {
        #[doc = concat!("Try and get the value as a ", $doc, ".")]
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::yaml;
        ///
        #[doc = concat!("let doc = yaml::from_slice(\"", stringify!($lit), "\")?;")]
        #[doc = concat!("let value = doc.as_ref().", stringify!($name), "();")]
        #[doc = concat!("assert_eq!(value, Some(", stringify!($lit), "));")]
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        #[must_use]
        pub fn $name(&self) -> Option<$ty> {
            match self.data.raw(self.id) {
                Raw::Number(raw) => crate::yaml::number::parse(self.data.str(raw.string)),
                _ => None,
            }
        }
    };
}

impl<'a> Value<'a> {
    pub(crate) fn new(data: &'a Data, id: Id) -> Self {
        Self { data, id }
    }

    /// Coerce into [`Any`] to help discriminate the value type, ensuring the
    /// returned value has the lifetime `'a`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("Hello World")?;
    ///
    /// assert!(matches!(doc.as_ref().into_any(), yaml::Any::String(..)));
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     number2: 20
    ///     "
    /// )?;
    ///
    /// assert!(matches!(doc.as_ref().into_any(), yaml::Any::Mapping(..)));
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     - 10
    ///     - 20
    ///     "
    /// )?;
    ///
    /// assert!(matches!(doc.as_ref().into_any(), yaml::Any::Sequence(..)));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn into_any(self) -> Any<'a> {
        match self.data.raw(self.id) {
            Raw::Null(..) => Any::Null,
            Raw::Boolean(bool) => Any::Bool(bool.value),
            Raw::Number(number) => Any::Number(Number::new(self.data, number)),
            Raw::String(string) => Any::String(String::new(self.data, string)),
            Raw::Mapping(..) => Any::Mapping(Mapping::new(self.data, self.id)),
            Raw::Sequence(..) => Any::Sequence(Sequence::new(self.data, self.id)),
            _ => Any::Raw(self),
        }
    }

    /// Coerce into [`Any`] to help discriminate the value type borrowing from
    /// self.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("Hello World")?;
    ///
    /// assert!(matches!(doc.as_ref().as_any(), yaml::Any::String(..)));
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     number2: 20
    ///     "
    /// )?;
    ///
    /// assert!(matches!(doc.as_ref().as_any(), yaml::Any::Mapping(..)));
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     - 10
    ///     - 20
    ///     "
    /// )?;
    ///
    /// assert!(matches!(doc.as_ref().as_any(), yaml::Any::Sequence(..)));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_any(&self) -> Any<'_> {
        match self.data.raw(self.id) {
            Raw::Null(..) => Any::Null,
            Raw::Boolean(bool) => Any::Bool(bool.value),
            Raw::Number(number) => Any::Number(Number::new(self.data, number)),
            Raw::String(string) => Any::String(String::new(self.data, string)),
            Raw::Mapping(..) => Any::Mapping(Mapping::new(self.data, self.id)),
            Raw::Sequence(..) => Any::Sequence(Sequence::new(self.data, self.id)),
            _ => Any::Raw(Value::new(self.data, self.id)),
        }
    }

    /// Get the opaque [`Id`] associated with this value.
    ///
    /// This can be used through [`Document::value`] to look up the same value
    /// again.
    ///
    /// [`Document::value`]: crate::yaml::Document::value
    ///
    /// # Panics
    ///
    /// Values constructed from identifiers might cause panics if used
    /// incorrectly, such as when it refers to a value which has been deleted.
    ///
    /// ```should_panic
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     first: 32
    ///     second: [1, 2, 3]
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing mapping")?;
    /// let second = root.get("second").context("missing second")?;
    /// let id = second.id();
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing mapping")?;
    /// assert!(root.remove("second"));
    ///
    /// // This will panic:
    /// let _ = doc.value(id).as_mapping();
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     first: 32
    ///     second: [1, 2, 3]
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing mapping")?;
    /// let second = root.get("second").context("missing second")?;
    /// let id = second.id();
    ///
    /// // Reference the same value again using the id.
    /// assert_eq!(doc.value(id).to_string(), "[1, 2, 3]");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Get the value as a [`BStr`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    /// use bstr::BStr;
    ///
    /// let doc = yaml::from_slice("string")?;
    /// assert_eq!(doc.as_ref().as_str(), Some("string"));
    ///
    /// let doc = yaml::from_slice(
    ///     r#"
    ///     - It's the same string!
    ///     - "It's the same string!"
    ///     - 'It''s the same string!'
    ///     "#
    /// )?;
    ///
    /// let array = doc.as_ref().as_sequence().context("expected sequence")?;
    ///
    /// for item in array {
    ///     assert_eq!(item.as_bstr(), Some(BStr::new("It's the same string!")));
    /// }
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_bstr(&self) -> Option<&'a BStr> {
        match self.data.raw(self.id) {
            Raw::String(raw) => Some(self.data.str(raw.id)),
            _ => None,
        }
    }

    /// Get the value as a [`str`]. This might fail if the underlying string is
    /// not valid UTF-8.
    ///
    /// See [`Value::as_bstr`] for an alternative.
    ///
    /// # Escape sequences and unicode
    ///
    /// YAML supports a variety of escape sequences which will be handled by
    /// this parser.
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("フェリスと言います！")?;
    /// assert_eq!(doc.as_ref().as_str(), Some("フェリスと言います！"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("\"hello \\x20 world\"")?;
    /// assert_eq!(doc.as_ref().as_str(), Some("hello \x20 world"));
    /// assert_eq!(doc.to_string(), "\"hello \\x20 world\"");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    ///
    /// # Examples
    ///
    /// Some simple primitive strings:
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("string")?;
    /// assert_eq!(doc.as_ref().as_str(), Some("string"));
    ///
    /// let doc = yaml::from_slice("key::value")?;
    /// assert_eq!(doc.as_ref().as_str(), Some("key::value"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    ///
    /// An array exemplifying different string escapes:
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice(
    ///     r#"
    ///     - It's the same string!
    ///     - "It's the same string!"
    ///     - 'It''s the same string!'
    ///     "#
    /// )?;
    ///
    /// let array = doc.as_ref().as_sequence().context("expected sequence")?;
    ///
    /// for item in array {
    ///     assert_eq!(item.as_str(), Some("It's the same string!"));
    /// }
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_str(&self) -> Option<&'a str> {
        match self.data.raw(self.id) {
            Raw::String(raw) => self.data.str(raw.id).to_str().ok(),
            _ => None,
        }
    }

    /// Get the anchor of the value, without its leading `&`.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("&a !!int 42")?;
    /// let value = doc.as_ref();
    /// assert_eq!(value.anchor(), Some("a".into()));
    /// assert_eq!(value.tag(), Some("!!int".into()));
    /// assert_eq!(value.as_u32(), Some(42));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn anchor(&self) -> Option<&'a BStr> {
        self.anchor_of(self.id)
    }

    /// Get the tag of the value as written, such as `!!str`, `!local` or
    /// `!<tag:yaml.org,2002:str>`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("[!!str 42, !local x, !<tag:yaml.org,2002:str> y, z]")?;
    /// let sequence = doc.as_ref().as_sequence().context("not a sequence")?;
    ///
    /// let tags = sequence.iter().map(|v| v.tag()).collect::<Vec<_>>();
    /// assert_eq!(tags, [Some("!!str".into()), Some("!local".into()), Some("!<tag:yaml.org,2002:str>".into()), None]);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn tag(&self) -> Option<&'a BStr> {
        raw::properties(self.data.prefix(self.id))
            .tag
            .map(BStr::new)
    }

    /// Get the name of the anchor this value refers to if it is an alias, such
    /// as `a` for `*a`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("[&a 1, *a]")?;
    /// let alias = doc.as_ref().as_sequence().and_then(|s| s.get(1)).context("missing")?;
    /// assert_eq!(alias.alias(), Some("a".into()));
    /// assert_eq!(alias.resolve_alias().and_then(|v| v.as_u32()), Some(1));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn alias(&self) -> Option<&'a BStr> {
        match self.data.raw(self.id) {
            Raw::Alias(raw) => Some(self.data.str(raw.name)),
            _ => None,
        }
    }

    /// Find the value an alias refers to: the last value before it with the
    /// same anchor which does not contain it.
    ///
    /// Returns `None` if this is not an alias or the anchor is not found.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     base: &a 1
    ///     other: &a 2
    ///     copy: *a
    ///     missing: *b
    ///     plain: 3
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("not a mapping")?;
    ///
    /// // The last anchor before the alias wins.
    /// let copy = root.get("copy").and_then(|v| v.resolve_alias());
    /// assert_eq!(copy.and_then(|v| v.as_u32()), Some(2));
    ///
    /// assert!(root.get("missing").and_then(|v| v.resolve_alias()).is_none());
    /// assert!(root.get("plain").and_then(|v| v.resolve_alias()).is_none());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn resolve_alias(&self) -> Option<Value<'a>> {
        let name = self.alias()?;

        let mut ancestors = Vec::new();
        let mut root = self.id;

        while let Some(parent) = self.data.layout(root).parent {
            ancestors.push(parent);
            root = parent;
        }

        let mut found = None;
        let mut stack = vec![root];

        while let Some(id) = stack.pop() {
            if id == self.id {
                break;
            }

            if !ancestors.contains(&id) && self.anchor_of(id) == Some(name) {
                found = Some(id);
            }

            match self.data.raw(id) {
                Raw::Mapping(raw) => stack.extend(raw.items.iter().rev()),
                Raw::Sequence(raw) => stack.extend(raw.items.iter().rev()),
                Raw::MappingItem(raw) => {
                    stack.push(raw.value);
                    stack.extend(raw.key_node);
                }
                Raw::SequenceItem(raw) => stack.push(raw.value),
                _ => {}
            }
        }

        Some(Value::new(self.data, found?))
    }

    fn anchor_of(&self, id: Id) -> Option<&'a BStr> {
        raw::properties(self.data.prefix(id)).anchor.map(BStr::new)
    }

    /// Test if the value is null, such as `null`, `~` or an empty value.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("[null, ~, 'null']")?;
    /// let sequence = doc.as_ref().as_sequence().context("not a sequence")?;
    ///
    /// let nulls = sequence.iter().map(|v| v.is_null()).collect::<Vec<_>>();
    /// assert_eq!(nulls, [true, true, false]);
    ///
    /// let doc = yaml::from_slice("empty:")?;
    /// let empty = doc.as_ref().as_mapping().and_then(|m| m.get("empty"));
    /// assert!(empty.is_some_and(|v| v.is_null()));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn is_null(&self) -> bool {
        matches!(self.data.raw(self.id), Raw::Null(..))
    }

    /// Get the value as a boolean.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("true")?;
    /// assert_eq!(doc.as_ref().as_bool(), Some(true));
    ///
    /// let doc = yaml::from_slice("string")?;
    /// assert_eq!(doc.as_ref().as_bool(), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self.data.raw(self.id) {
            Raw::Boolean(bool) => Some(bool.value),
            _ => None,
        }
    }

    /// Get the value as a [`Mapping`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    ///
    /// assert_eq!(root.get("number1").and_then(|v| v.as_u32()), Some(10));
    /// assert_eq!(root.get("number2").and_then(|v| v.as_u32()), Some(20));
    ///
    /// let mapping = root.get("mapping").and_then(|v| v.as_mapping()).context("missing inner mapping")?;
    /// assert_eq!(mapping.get("inner").and_then(|v| v.as_u32()), Some(400));
    ///
    /// assert_eq!(root.get("string3").and_then(|v| v.as_str()), Some("I am a quoted string!"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_mapping(&self) -> Option<Mapping<'a>> {
        match self.data.raw(self.id) {
            Raw::Mapping(..) => Some(Mapping::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Get the value as a [`Sequence`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     - one
    ///     - two
    ///     - three
    ///     ",
    /// )?;
    ///
    /// let root = doc.as_ref().as_sequence().context("missing root sequence")?;
    ///
    /// assert_eq!(root.get(0).and_then(|v| v.as_str()), Some("one"));
    /// assert_eq!(root.get(1).and_then(|v| v.as_str()), Some("two"));
    /// assert_eq!(root.get(2).and_then(|v| v.as_str()), Some("three"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_sequence(&self) -> Option<Sequence<'a>> {
        match self.data.raw(self.id) {
            Raw::Sequence(..) => Some(Sequence::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Get the value as a [`Number`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("42")?;
    /// let doc = doc.as_ref();
    ///
    /// assert!(matches!(doc.as_number(), Some(..)));
    ///
    /// // The number borrows from the document, not from the value.
    /// fn number(value: yaml::Value<'_>) -> Option<yaml::Number<'_>> {
    ///     value.as_number()
    /// }
    ///
    /// assert_eq!(number(doc).and_then(|n| n.as_u32()), Some(42));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_number(&self) -> Option<Number<'a>> {
        match self.data.raw(self.id) {
            Raw::Number(raw) => Some(Number::new(self.data, raw)),
            _ => None,
        }
    }

    /// Convert the value into a [`Number`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("42")?;
    ///
    /// assert!(matches!(doc.as_ref().into_number(), Some(..)));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn into_number(self) -> Option<Number<'a>> {
        match self.data.raw(self.id) {
            Raw::Number(raw) => Some(Number::new(self.data, raw)),
            _ => None,
        }
    }

    as_number!(as_f32, f32, "32-bit float", 10.42);
    as_number!(as_f64, f64, "64-bit float", 10.42);
    as_number!(as_u8, u8, "8-bit unsigned integer", 42);
    as_number!(as_i8, i8, "8-bit signed integer", -42);
    as_number!(as_u16, u16, "16-bit unsigned integer", 42);
    as_number!(as_i16, i16, "16-bit signed integer", -42);
    as_number!(as_u32, u32, "32-bit unsigned integer", 42);
    as_number!(as_i32, i32, "32-bit signed integer", -42);
    as_number!(as_u64, u64, "64-bit unsigned integer", 42);
    as_number!(as_i64, i64, "64-bit signed integer", -42);
    as_number!(as_u128, u128, "128-bit unsigned integer", 42);
    as_number!(as_i128, i128, "128-bit signed integer", -42);
}

impl fmt::Display for Value<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.data
            .raw(self.id)
            .write(self.data, &mut FmtSink(f), None)
    }
}

impl fmt::Debug for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct Display<'a, 'b>(&'a Value<'b>);

        impl fmt::Debug for Display<'_, '_> {
            #[inline]
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0
                    .data
                    .raw(self.0.id)
                    .write(self.0.data, &mut FmtSink(f), Some(self.0.id))
            }
        }

        f.debug_tuple("Value").field(&Display(self)).finish()
    }
}
