use core::fmt;

use crate::toml::data::{Data, Id, Raw};
use crate::toml::edit;
use crate::toml::{AnyMut, ArrayMut, Datetime, TableMut, Value};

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
    ($(#[$meta:meta])* $name:ident, $ty:ty, $raw:expr) => {
        $(#[$meta])*
        ///
        /// A table written with headers or dotted keys is replaced by a
        /// key-value pair in its parent's section. The root table and the
        /// tables of an array of tables are left unchanged.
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
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Coerce into an immutable [`Value`].
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Value<'_> {
        Value::new(self.data, self.id)
    }

    /// Convert into an immutable [`Value`] with the lifetime of the
    /// document.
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
    #[must_use]
    pub fn as_table_mut(&mut self) -> Option<TableMut<'_>> {
        let id = self.table_id()?;
        Some(TableMut::new(self.data, id))
    }

    /// Convert the value into a mutable [`TableMut`].
    #[must_use]
    pub fn into_table_mut(self) -> Option<TableMut<'a>> {
        let id = self.table_id()?;
        Some(TableMut::new(self.data, id))
    }

    /// Get the value as a mutable [`ArrayMut`].
    #[must_use]
    pub fn as_array_mut(&mut self) -> Option<ArrayMut<'_>> {
        match self.data.get(self.id)? {
            Raw::Array { .. } | Raw::TableArray(..) => Some(ArrayMut::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Convert the value into a mutable [`ArrayMut`].
    #[must_use]
    pub fn into_array_mut(self) -> Option<ArrayMut<'a>> {
        match self.data.get(self.id)? {
            Raw::Array { .. } | Raw::TableArray(..) => Some(ArrayMut::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Set the value to a basic string.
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

    set! {
        /// Set the value to a boolean.
        set_bool, bool, Raw::Bool
    }

    set! {
        /// Set the value to an integer.
        set_i64, i64, edit::new_integer
    }

    set! {
        /// Set the value to a 8-bit signed integer.
        set_i8, i8, edit::new_int
    }

    set! {
        /// Set the value to a 16-bit signed integer.
        set_i16, i16, edit::new_int
    }

    set! {
        /// Set the value to a 32-bit signed integer.
        set_i32, i32, edit::new_int
    }

    set! {
        /// Set the value to a 8-bit unsigned integer.
        set_u8, u8, edit::new_int
    }

    set! {
        /// Set the value to a 16-bit unsigned integer.
        set_u16, u16, edit::new_int
    }

    set! {
        /// Set the value to a 32-bit unsigned integer.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("a = 'x' # c\n")?;
        /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")).context("missing a")?;
        /// a.set_u32(42);
        /// assert_eq!(a.as_ref().as_u32(), Some(42));
        /// assert_eq!(doc.to_string(), "a = 42 # c\n");
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        set_u32, u32, edit::new_int
    }

    set! {
        /// Set the value to a float.
        set_f64, f64, edit::new_float
    }

    set! {
        /// Set the value to a 32-bit float, written with the shortest text
        /// that reads back as the same `f32`.
        set_f32, f32, edit::new_f32
    }

    /// Set the value to a date, time or date-time. Does nothing if it is
    /// none of the kinds TOML has, such as an offset without a time.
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
