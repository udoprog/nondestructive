use core::fmt;

use crate::toml::data::{Data, Id, Raw};
use crate::toml::edit;
use crate::toml::{Array, Datetime, StringKind, TableMut, ValueMut};

/// A mutable array, either an inline array or an array of tables.
///
/// Values are pushed into an inline array with the separators of its last
/// item, so one-line and multi-line arrays keep their style. An array of
/// tables only takes tables, through [`ArrayMut::push_table`] and
/// [`ArrayMut::insert_table`].
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let mut doc = toml::from_slice("a = [\n  1,\n  2, # two\n]\n")?;
/// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
/// let mut a = root.get_mut("a").and_then(|v| v.into_array_mut()).context("missing a")?;
/// a.push_i64(3);
/// a.remove(0);
/// assert_eq!(doc.to_string(), "a = [\n  2, # two\n  3,\n]\n");
/// # Ok::<_, anyhow::Error>(())
/// ```
pub struct ArrayMut<'a> {
    data: &'a mut Data,
    id: Id,
}

macro_rules! push {
    ($(#[$meta:meta])* $push:ident, $insert:ident, $ty:ty, $raw:expr, $lit:literal, $out:literal) => {
        $(#[$meta])*
        ///
        /// Does nothing to an array of tables.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("a = [1]")?;
        /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
        #[doc = concat!("a.", stringify!($push), "(", $lit, ");")]
        #[doc = concat!("assert_eq!(doc.to_string(), \"a = [1, ", $out, "]\");")]
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $push(&mut self, value: $ty) {
            self.data.insert_element(self.id, usize::MAX, $raw(value));
        }

        $(#[$meta])*
        /// Inserts at `index`, or at the end if `index` is past it.
        ///
        /// Does nothing to an array of tables.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("a = [1]")?;
        /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
        #[doc = concat!("a.", stringify!($insert), "(0, ", $lit, ");")]
        #[doc = concat!("assert_eq!(doc.to_string(), \"a = [", $out, ", 1]\");")]
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $insert(&mut self, index: usize, value: $ty) {
            self.data.insert_element(self.id, index, $raw(value));
        }
    };
}

impl<'a> ArrayMut<'a> {
    #[inline]
    pub(crate) fn new(data: &'a mut Data, id: Id) -> Self {
        Self { data, id }
    }

    /// Get the opaque [`Id`] of the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// let id = a.id();
    /// a.push_i64(2);
    /// assert_eq!(doc.value(id).as_array().map(|a| a.len()), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Coerce into an immutable [`Array`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.push_i64(2);
    /// assert_eq!(a.as_ref().get(1).and_then(|v| v.as_i64()), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Array<'_> {
        Array::new(self.data, self.id)
    }

    /// Convert into an immutable [`Array`] with the lifetime of the
    /// document.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, 2]")?;
    /// let a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// assert_eq!(a.into_ref().iter().filter_map(|v| v.as_i64()).collect::<Vec<_>>(), [1, 2]);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn into_ref(self) -> Array<'a> {
        Array::new(self.data, self.id)
    }

    /// Get the number of values in the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, 2]")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// assert_eq!(a.len(), 2);
    /// a.push_i64(3);
    /// assert_eq!(a.len(), 3);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_ref().len()
    }

    /// Test if the array is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = []")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// assert!(a.is_empty());
    /// a.push_i64(1);
    /// assert!(!a.is_empty());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_ref().is_empty()
    }

    /// Get the value at `index` mutably.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, 2] # c\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.get_mut(1).context("missing 1")?.set_string("x");
    /// assert!(a.get_mut(2).is_none());
    /// assert_eq!(doc.to_string(), "a = [1, \"x\"] # c\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn get_mut(&mut self, index: usize) -> Option<ValueMut<'_>> {
        let id = self.as_ref().get(index)?.id();
        Some(ValueMut::new(self.data, id))
    }

    /// Convert into the value at `index`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, [2]]\n")?;
    /// let a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// let mut inner = a.get_into_mut(1).and_then(|v| v.into_array_mut()).context("missing 1")?;
    /// inner.push_i64(3);
    /// assert_eq!(doc.to_string(), "a = [1, [2, 3]]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn get_into_mut(self, index: usize) -> Option<ValueMut<'a>> {
        let id = self.as_ref().get(index)?.id();
        Some(ValueMut::new(self.data, id))
    }

    /// Remove the value at `index`, returning whether there was one. The
    /// table of an array of tables is removed with its header, section and
    /// sub-tables.
    ///
    /// The comments directly above a value of an inline array, and the one
    /// after it on its line, are removed with it.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[[t]]\nx = 1\n\n[[t]]\nx = 2\n")?;
    /// let mut t = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("t")?.into_array_mut()).context("missing t")?;
    /// assert!(t.remove(0));
    /// assert!(!t.remove(1));
    /// assert_eq!(doc.to_string(), "[[t]]\nx = 2\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn remove(&mut self, index: usize) -> bool {
        self.data.remove_element(self.id, index)
    }

    /// Remove every value.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, 2, 3] # c\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.clear();
    /// assert_eq!(doc.to_string(), "a = [] # c\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn clear(&mut self) {
        while self.data.remove_element(self.id, 0) {}
    }

    /// Push a basic string.
    ///
    /// Does nothing to an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = ['x']")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.push_string("y");
    /// assert_eq!(doc.to_string(), "a = ['x', \"y\"]");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn push_string<S>(&mut self, string: S)
    where
        S: AsRef<str>,
    {
        self.insert_string(usize::MAX, string);
    }

    /// Insert a basic string at `index`, or at the end if `index` is past
    /// it.
    ///
    /// Does nothing to an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = ['x']")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.insert_string(0, "w");
    /// assert_eq!(doc.to_string(), "a = [\"w\", 'x']");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string<S>(&mut self, index: usize, string: S)
    where
        S: AsRef<str>,
    {
        let raw = edit::new_string(string.as_ref());
        self.data.insert_element(self.id, index, raw);
    }

    /// Push a string written as `kind`, returning the kind it is written as.
    ///
    /// A string which `kind` cannot hold is written as another, see
    /// [`ValueMut::set_string_kind`]. Does nothing to an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml::{self, StringKind};
    ///
    /// let mut doc = toml::from_slice("a = ['x']")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// assert_eq!(a.push_string_with("y", StringKind::Literal), StringKind::Literal);
    /// assert_eq!(a.push_string_with("it's", StringKind::Literal), StringKind::Basic);
    /// assert_eq!(doc.to_string(), "a = ['x', 'y', \"it's\"]");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn push_string_with<S>(&mut self, string: S, kind: StringKind) -> StringKind
    where
        S: AsRef<str>,
    {
        self.insert_string_with(usize::MAX, string, kind)
    }

    /// Like [`ArrayMut::push_string_with`], but inserts at `index`, or at the
    /// end if `index` is past it.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml::{self, StringKind};
    ///
    /// let mut doc = toml::from_slice("a = ['x']")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.insert_string_with(0, "w", StringKind::Literal);
    /// assert_eq!(doc.to_string(), "a = ['w', 'x']");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string_with<S>(&mut self, index: usize, string: S, kind: StringKind) -> StringKind
    where
        S: AsRef<str>,
    {
        let (raw, kind) = self.data.new_string_kind(None, string.as_ref(), kind);
        self.data.insert_element(self.id, index, raw);
        kind
    }

    push! {
        /// Push a boolean.
        push_bool, insert_bool, bool, Raw::Bool, "true", "true"
    }

    push! {
        /// Push an integer.
        push_i64, insert_i64, i64, edit::new_integer, "-2", "-2"
    }

    push! {
        /// Push an 8-bit signed integer.
        push_i8, insert_i8, i8, edit::new_int, "-2", "-2"
    }

    push! {
        /// Push a 16-bit signed integer.
        push_i16, insert_i16, i16, edit::new_int, "-2", "-2"
    }

    push! {
        /// Push a 32-bit signed integer.
        push_i32, insert_i32, i32, edit::new_int, "-2", "-2"
    }

    push! {
        /// Push an 8-bit unsigned integer.
        push_u8, insert_u8, u8, edit::new_int, "2", "2"
    }

    push! {
        /// Push a 16-bit unsigned integer.
        push_u16, insert_u16, u16, edit::new_int, "2", "2"
    }

    push! {
        /// Push a 32-bit unsigned integer.
        push_u32, insert_u32, u32, edit::new_int, "2", "2"
    }

    push! {
        /// Push a float.
        push_f64, insert_f64, f64, edit::new_float, "2.5", "2.5"
    }

    push! {
        /// Push a 32-bit float, written with the shortest text that reads
        /// back as the same `f32`.
        push_f32, insert_f32, f32, edit::new_f32, "0.1", "0.1"
    }

    /// Push a date, time or date-time. Does nothing if it is none of the
    /// kinds TOML has, or to an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = []\nb = 07:32:00\n")?;
    /// let b = doc.as_ref().as_table().and_then(|t| t.get("b")?.as_datetime()).context("missing b")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.push_datetime(b);
    /// assert_eq!(doc.to_string(), "a = [07:32:00]\nb = 07:32:00\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn push_datetime(&mut self, value: Datetime) {
        self.insert_datetime(usize::MAX, value);
    }

    /// Insert a date, time or date-time at `index`, or at the end if `index`
    /// is past it. Does nothing if it is none of the kinds TOML has, or to
    /// an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]\nb = 1979-05-27\n")?;
    /// let b = doc.as_ref().as_table().and_then(|t| t.get("b")?.as_datetime()).context("missing b")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.insert_datetime(0, b);
    /// assert_eq!(doc.to_string(), "a = [1979-05-27, 1]\nb = 1979-05-27\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_datetime(&mut self, index: usize, value: Datetime) {
        if let Some(raw) = edit::new_datetime(value) {
            self.data.insert_element(self.id, index, raw);
        }
    }

    /// Push an empty inline array.
    ///
    /// Does nothing to an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// let mut inner = a.push_array();
    /// inner.push_i64(2);
    /// inner.push_i64(3);
    /// assert_eq!(doc.to_string(), "a = [1, [2, 3]]");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn push_array(&mut self) -> ArrayMut<'_> {
        self.insert_array(usize::MAX)
    }

    /// Insert an empty inline array at `index`, or at the end if `index` is
    /// past it.
    ///
    /// Does nothing to an array of tables.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1, 3]\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut a = root.get_mut("a").and_then(|v| v.into_array_mut()).context("missing a")?;
    /// a.insert_array(1).push_i64(2);
    /// assert_eq!(doc.to_string(), "a = [1, [2], 3]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_array(&mut self, index: usize) -> ArrayMut<'_> {
        let id = self
            .data
            .insert_element(self.id, index, edit::new_array())
            .unwrap_or(Id::DANGLING);

        ArrayMut::new(self.data, id)
    }

    /// Push an empty inline table.
    ///
    /// Does nothing to an array of tables; see [`ArrayMut::push_table`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [{ x = 1 }]\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.push_inline_table().insert_i64("x", 2);
    /// assert_eq!(doc.to_string(), "a = [{ x = 1 }, { x = 2 }]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn push_inline_table(&mut self) -> TableMut<'_> {
        self.insert_inline_table(usize::MAX)
    }

    /// Insert an empty inline table at `index`, or at the end if `index` is
    /// past it.
    ///
    /// Does nothing to an array of tables; see [`ArrayMut::insert_table`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [\n  1,\n]\n")?;
    /// let mut a = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("a")?.into_array_mut()).context("missing a")?;
    /// a.insert_inline_table(0).insert_bool("b", true);
    /// assert_eq!(doc.to_string(), "a = [\n  { b = true },\n  1,\n]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_inline_table(&mut self, index: usize) -> TableMut<'_> {
        let id = match self.data.get(self.id) {
            Some(Raw::Array { .. }) => self.data.insert_table_element(self.id, index),
            _ => None,
        };

        let id = id.unwrap_or(Id::DANGLING);

        TableMut::new(self.data, id)
    }

    /// Push an empty table: a new `[[header]]` section after the last table
    /// of an array of tables, or an inline table into an inline array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[[bin]]\nname = \"a\"\n\n[bin.extra]\nx = 1\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut bin = root.get_mut("bin").and_then(|v| v.into_array_mut()).context("missing bin")?;
    /// bin.push_table().insert_string("name", "b");
    /// assert_eq!(doc.to_string(), "[[bin]]\nname = \"a\"\n\n[bin.extra]\nx = 1\n\n[[bin]]\nname = \"b\"\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn push_table(&mut self) -> TableMut<'_> {
        self.insert_table(usize::MAX)
    }

    /// Insert an empty table at `index`, or at the end if `index` is past
    /// it: a new `[[header]]` section before the one of the table at
    /// `index` in an array of tables, or an inline table into an inline
    /// array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[[bin]]\nname = \"a\"\n\n[[bin]]\nname = \"c\"\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut bin = root.get_mut("bin").and_then(|v| v.into_array_mut()).context("missing bin")?;
    /// bin.insert_table(1).insert_string("name", "b");
    /// assert_eq!(
    ///     doc.to_string(),
    ///     "[[bin]]\nname = \"a\"\n\n[[bin]]\nname = \"b\"\n\n[[bin]]\nname = \"c\"\n"
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_table(&mut self, index: usize) -> TableMut<'_> {
        let id = self
            .data
            .insert_table_element(self.id, index)
            .unwrap_or(Id::DANGLING);

        TableMut::new(self.data, id)
    }
}

impl fmt::Debug for ArrayMut<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_ref().fmt(f)
    }
}
