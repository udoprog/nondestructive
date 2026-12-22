use core::fmt;

use crate::toml::data::{Data, Id, Raw, StringKind};
use crate::toml::edit;
use crate::toml::parsing::Parser;
use crate::toml::{AnyMut, ArrayMut, Datetime, Error, TableMut, Value};

/// A mutable value inside of a [`Document`].
///
/// [`Document`]: crate::toml::Document
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let mut doc = toml::from_slice("name = 'old' # The name.\n")?;
/// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
/// root.get_mut("name").context("missing name")?.set_string("new");
/// assert_eq!(doc.to_string(), "name = \"new\" # The name.\n");
/// # Ok::<_, anyhow::Error>(())
/// ```
pub struct ValueMut<'a> {
    data: &'a mut Data,
    id: Id,
}

macro_rules! set {
    ($(#[$meta:meta])* $name:ident, $ty:ty, $raw:expr, $lit:literal, $out:literal) => {
        $(#[$meta])*
        ///
        /// A table written with headers or dotted keys is replaced by a
        /// key-value pair in its parent's section. The root table and the
        /// tables of an array of tables are left unchanged.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("a = 'x' # c\n")?;
        /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
        #[doc = concat!("a.", stringify!($name), "(", $lit, ");")]
        #[doc = concat!("assert_eq!(doc.to_string(), \"a = ", $out, " # c\\n\");")]
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $name(&mut self, value: $ty) {
            let raw = $raw(value);
            self.id = self.data.set(self.id, raw);
        }
    };
}

impl<'a> ValueMut<'a> {
    #[inline]
    pub(crate) fn new(data: &'a mut Data, id: Id) -> Self {
        Self { data, id }
    }

    /// Get the opaque [`Id`] of the value.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// let id = a.id();
    /// a.set_i64(2);
    /// assert_eq!(doc.value(id).as_i64(), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Coerce into an immutable [`Value`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// a.set_i64(2);
    /// assert_eq!(a.as_ref().as_i64(), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Value<'_> {
        Value::new(self.data, self.id)
    }

    /// Convert into an immutable [`Value`] with the lifetime of the
    /// document.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 'x'")?;
    /// let a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// assert_eq!(a.into_ref().as_str(), Some("x"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn into_ref(self) -> Value<'a> {
        Value::new(self.data, self.id)
    }

    /// Discriminate the value by type.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1")?;
    /// assert!(matches!(doc.as_mut().into_any_mut(), toml::AnyMut::Table(..)));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn into_any_mut(self) -> AnyMut<'a> {
        match self.data.get(self.id) {
            Some(Raw::Table { .. } | Raw::InlineTable { .. }) | None => {
                AnyMut::Table(self.into_table_or_empty())
            }
            Some(Raw::Array { .. } | Raw::TableArray(..)) => {
                AnyMut::Array(ArrayMut::new(self.data, self.id))
            }
            Some(..) => AnyMut::Scalar(self),
        }
    }

    fn table_id(&self) -> Option<Id> {
        match self.data.get(self.id)? {
            Raw::Table { .. } => Some(self.id),
            Raw::InlineTable { table, .. } => Some(*table),
            _ => None,
        }
    }

    fn into_table_or_empty(self) -> TableMut<'a> {
        let id = self.table_id().unwrap_or(Id::DANGLING);
        TableMut::new(self.data, id)
    }

    /// Get the value as a mutable [`TableMut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[t]\na = 1\n")?;
    /// let mut root = doc.as_mut();
    /// root.as_table_mut().context("missing root")?.get_mut("t").and_then(|t| t.into_table_mut()).context("missing t")?.insert_i64("b", 2);
    /// assert_eq!(doc.to_string(), "[t]\na = 1\nb = 2\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_table_mut(&mut self) -> Option<TableMut<'_>> {
        let id = self.table_id()?;
        Some(TableMut::new(self.data, id))
    }

    /// Convert the value into a mutable [`TableMut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("t = { a = 1 }\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// t.insert_i64("b", 2);
    /// assert_eq!(doc.to_string(), "t = { a = 1, b = 2 }\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn into_table_mut(self) -> Option<TableMut<'a>> {
        let id = self.table_id()?;
        Some(TableMut::new(self.data, id))
    }

    /// Get the value as a mutable [`ArrayMut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// a.as_array_mut().context("not an array")?.push_i64(2);
    /// assert_eq!(doc.to_string(), "a = [1, 2]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_array_mut(&mut self) -> Option<ArrayMut<'_>> {
        match self.data.get(self.id)? {
            Raw::Array { .. } | Raw::TableArray(..) => Some(ArrayMut::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Convert the value into a mutable [`ArrayMut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]\n")?;
    /// let a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// let mut array = a.into_array_mut().context("not an array")?;
    /// array.insert_i64(0, 0);
    /// assert_eq!(doc.to_string(), "a = [0, 1]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn into_array_mut(self) -> Option<ArrayMut<'a>> {
        match self.data.get(self.id)? {
            Raw::Array { .. } | Raw::TableArray(..) => Some(ArrayMut::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Set the value to a basic string.
    ///
    /// To keep how a string is written, such as a `"""` multi-line string,
    /// use [`ValueMut::set_string_kind`] with its
    /// [`Value::string_kind`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, 2]")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// a.set_string("tab\there");
    /// assert_eq!(doc.to_string(), "a = \"tab\\there\"");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn set_string<S>(&mut self, string: S)
    where
        S: AsRef<str>,
    {
        let raw = edit::new_string(string.as_ref());
        self.id = self.data.set(self.id, raw);
    }

    /// Set the value to a string written as `kind`, returning the kind it
    /// is written as.
    ///
    /// A string which a literal string cannot hold, such as one with a `'`
    /// or a newline, is written as a basic string instead. One which a
    /// multi-line literal string cannot hold, such as one with `'''`, is
    /// written as a multi-line basic string. A multi-line string keeps the
    /// newline after its opening quotes if the value had one.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = \"\"\"\nold text\n\"\"\" # c\nb = 1\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// let kind = a.as_ref().string_kind().context("not a string")?;
    /// assert_eq!(a.set_string_kind("new text\n", kind), kind);
    /// assert_eq!(doc.to_string(), "a = \"\"\"\nnew text\n\"\"\" # c\nb = 1\n");
    ///
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// assert_eq!(a.set_string_kind("it's", toml::StringKind::Literal), toml::StringKind::Basic);
    /// assert_eq!(doc.to_string(), "a = \"it's\" # c\nb = 1\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn set_string_kind<S>(&mut self, string: S, kind: StringKind) -> StringKind
    where
        S: AsRef<str>,
    {
        let lead = match self.data.get(self.id) {
            Some(Raw::String {
                kind: StringKind::MultilineBasic | StringKind::MultilineLiteral,
                raw,
                ..
            }) => match raw.get(3..) {
                Some(rest) if rest.starts_with('\n') => Some("\n"),
                Some(rest) if rest.starts_with("\r\n") => Some("\r\n"),
                _ => None,
            },
            _ => None,
        };

        let raw = edit::new_string_kind(string.as_ref(), kind, lead, self.data.newline());

        let kind = match &raw {
            Raw::String { kind, .. } => *kind,
            _ => StringKind::Basic,
        };

        self.id = self.data.set(self.id, raw);
        kind
    }

    /// Replace the value with the TOML value `text`, written as it is.
    ///
    /// `text` is exactly one value of any type, without whitespace or
    /// comments around it. On errors the document is left unchanged.
    ///
    /// A table written with headers or dotted keys is replaced by a
    /// key-value pair in its parent's section. The root table and the
    /// tables of an array of tables are left unchanged.
    ///
    /// # Errors
    ///
    /// Errors if `text` is not a single TOML value, with a span into `text`.
    /// This includes [`ErrorKind::TooDeep`] if values in it would be nested
    /// too deeply where it is placed.
    ///
    /// [`ErrorKind::TooDeep`]: crate::toml::ErrorKind::TooDeep
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1 # c\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// a.set_raw("{ b = [0x10, 'x'] }")?;
    /// assert_eq!(doc.to_string(), "a = { b = [0x10, 'x'] } # c\n");
    ///
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// let error = a.set_raw("1 2").unwrap_err();
    /// assert_eq!(*error.kind(), toml::ErrorKind::ExpectedEnd);
    /// assert_eq!(doc.to_string(), "a = { b = [0x10, 'x'] } # c\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn set_raw(&mut self, text: &str) -> Result<(), Error> {
        let depth = self.data.depth_of(self.id);
        let id = Parser::parse_value_into(text, self.data, depth)?;

        if let Some(raw) = self.data.get_mut(id) {
            let raw = core::mem::replace(raw, Raw::Bool(false));
            self.id = self.data.set(self.id, raw);
        }

        Ok(())
    }

    set! {
        /// Set the value to a boolean.
        set_bool, bool, Raw::Bool, "true", "true"
    }

    set! {
        /// Set the value to an integer.
        set_i64, i64, edit::new_integer, "-2", "-2"
    }

    set! {
        /// Set the value to an 8-bit signed integer.
        set_i8, i8, edit::new_int, "-2", "-2"
    }

    set! {
        /// Set the value to a 16-bit signed integer.
        set_i16, i16, edit::new_int, "-2", "-2"
    }

    set! {
        /// Set the value to a 32-bit signed integer.
        set_i32, i32, edit::new_int, "-2", "-2"
    }

    set! {
        /// Set the value to an 8-bit unsigned integer.
        set_u8, u8, edit::new_int, "2", "2"
    }

    set! {
        /// Set the value to a 16-bit unsigned integer.
        set_u16, u16, edit::new_int, "2", "2"
    }

    set! {
        /// Set the value to a 32-bit unsigned integer.
        set_u32, u32, edit::new_int, "42", "42"
    }

    set! {
        /// Set the value to a float.
        set_f64, f64, edit::new_float, "2.5", "2.5"
    }

    set! {
        /// Set the value to a 32-bit float, written with the shortest text
        /// that reads back as the same `f32`.
        set_f32, f32, edit::new_f32, "0.1", "0.1"
    }

    /// Set the value to a date, time or date-time. Does nothing if it is
    /// none of the kinds TOML has, such as an offset without a time.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1 # c\nb = 2000-01-01\n")?;
    /// let b = doc.as_ref().as_table().and_then(|t| t.get("b")?.as_datetime()).context("missing b")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// a.set_datetime(b);
    /// assert_eq!(doc.to_string(), "a = 2000-01-01 # c\nb = 2000-01-01\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn set_datetime(&mut self, value: Datetime) {
        if let Some(raw) = edit::new_datetime(value) {
            self.id = self.data.set(self.id, raw);
        }
    }

    /// Replace the value with an empty inline array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1 # one\n")?;
    /// let a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// let mut array = a.make_array();
    /// array.push_i64(1);
    /// array.push_i64(2);
    /// assert_eq!(doc.to_string(), "a = [1, 2] # one\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use = "the new array should be used"]
    pub fn make_array(mut self) -> ArrayMut<'a> {
        self.id = self.data.set(self.id, edit::new_array());
        ArrayMut::new(self.data, self.id)
    }

    /// Replace the value with an empty inline table.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1 # one\n")?;
    /// let a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
    /// let mut table = a.make_inline_table();
    /// table.insert_string("b", "x");
    /// assert_eq!(doc.to_string(), "a = { b = \"x\" } # one\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use = "the new table should be used"]
    pub fn make_inline_table(mut self) -> TableMut<'a> {
        let raw = self.data.new_inline_table();
        self.id = self.data.set(self.id, raw);
        self.into_table_or_empty()
    }
}

impl fmt::Debug for ValueMut<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_ref().fmt(f)
    }
}
