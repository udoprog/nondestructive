use core::fmt;

use crate::toml::data::{Data, Id, Raw};
use crate::toml::edit;
use crate::toml::{ArrayMut, Datetime, Table, ValueMut};

/// A mutable table, from a `[table]` header, dotted keys or an inline table.
///
/// New keys are written in the section the table's keys are written in:
/// after its header, as dotted keys where the table is defined by them, or
/// inside the braces of an inline table. Formatting and comments elsewhere
/// are kept.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let mut doc = toml::from_slice(
///     r#"
/// [package]
/// name = "foo" # The name.
/// edition = "2018"
///
/// [dependencies]
/// "#,
/// )?;
///
/// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
/// let mut package = root.get_mut("package").and_then(|v| v.into_table_mut()).context("missing package")?;
/// package.insert_string("version", "0.1.0");
/// package.remove("edition");
///
/// assert_eq!(
///     doc.to_string(),
///     r#"
/// [package]
/// name = "foo" # The name.
/// version = "0.1.0"
///
/// [dependencies]
/// "#
/// );
/// # Ok::<_, anyhow::Error>(())
/// ```
pub struct TableMut<'a> {
    data: &'a mut Data,
    id: Id,
}

macro_rules! insert {
    ($(#[$meta:meta])* $name:ident, $at:ident, $ty:ty, $raw:expr, $lit:literal, $out:literal) => {
        $(#[$meta])*
        ///
        /// An existing value written as text is replaced where it is,
        /// anything else at `key` is removed first.
        pub fn $name<K>(&mut self, key: K, value: $ty)
        where
            K: AsRef<str>,
        {
            self.$at(usize::MAX, key, value);
        }

        #[doc = concat!("Like [`TableMut::", stringify!($name), "`], but inserts at `index` of the")]
        /// table's keys, or at the end if `index` is past it.
        /// The line is written before the first line of the key
        /// at `index` when that key is written in the same section.
        ///
        /// An existing value written as text is replaced where it is,
        /// anything else at `key` is removed first.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("a = 1\nc = 3 # c\n")?;
        /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
        #[doc = concat!("root.", stringify!($at), "(1, \"b\", ", $lit, ");")]
        /// assert_eq!(root.as_ref().iter().map(|(k, _)| k).collect::<Vec<_>>(), ["a", "b", "c"]);
        #[doc = concat!("assert_eq!(doc.to_string(), \"a = 1\\nb = ", $out, "\\nc = 3 # c\\n\");")]
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $at<K>(&mut self, index: usize, key: K, value: $ty)
        where
            K: AsRef<str>,
        {
            let raw = $raw(value);
            self.data.insert_value(self.id, index, key.as_ref(), raw);
        }
    };
}

impl<'a> TableMut<'a> {
    #[inline]
    pub(crate) fn new(data: &'a mut Data, id: Id) -> Self {
        Self { data, id }
    }

    /// Get the opaque [`Id`] of the table.
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Coerce into an immutable [`Table`].
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Table<'_> {
        Table::new(self.data, self.id)
    }

    /// Convert into an immutable [`Table`] with the lifetime of the
    /// document.
    #[must_use]
    #[inline]
    pub fn into_ref(self) -> Table<'a> {
        Table::new(self.data, self.id)
    }

    /// Get the number of keys in the table.
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_ref().len()
    }

    /// Test if the table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_ref().is_empty()
    }

    /// Test if the table contains `key`.
    #[must_use]
    pub fn contains_key<K>(&self, key: K) -> bool
    where
        K: AsRef<str>,
    {
        self.data.entry(self.id, key.as_ref()).is_some()
    }

    /// Get the value of `key` mutably.
    #[must_use]
    pub fn get_mut<K>(&mut self, key: K) -> Option<ValueMut<'_>>
    where
        K: AsRef<str>,
    {
        let id = self.data.entry(self.id, key.as_ref())?;
        Some(ValueMut::new(self.data, id))
    }

    /// Convert into the value of `key`.
    #[must_use]
    pub fn get_into_mut<K>(self, key: K) -> Option<ValueMut<'a>>
    where
        K: AsRef<str>,
    {
        let id = self.data.entry(self.id, key.as_ref())?;
        Some(ValueMut::new(self.data, id))
    }

    /// Remove `key` with all the lines, headers and sub-tables written for
    /// it, returning whether it was present.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a.b = 1\nc = 2\na.d = 3\n\n[a.e]\nf = 4\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// assert!(root.remove("a"));
    /// assert!(!root.remove("a"));
    /// assert_eq!(doc.to_string(), "c = 2\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn remove<K>(&mut self, key: K) -> bool
    where
        K: AsRef<str>,
    {
        self.data.remove_key(self.id, key.as_ref())
    }

    /// Remove every key from the table.
    pub fn clear(&mut self) {
        self.data.clear_table(self.id);
    }

    insert! {
        /// Insert a basic string.
        insert_string, insert_string_at, &str, edit::new_string, "\"x\"", "\\\"x\\\""
    }

    insert! {
        /// Insert a boolean.
        insert_bool, insert_bool_at, bool, Raw::Bool, "true", "true"
    }

    insert! {
        /// Insert an integer.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("[a]\nx.y = 1 # c\n")?;
        /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
        /// let mut a = root.get_mut("a").and_then(|v| v.into_table_mut()).context("missing a")?;
        /// let mut x = a.get_into_mut("x").and_then(|v| v.into_table_mut()).context("missing x")?;
        /// x.insert_i64("z", 2);
        /// assert_eq!(doc.to_string(), "[a]\nx.y = 1 # c\nx.z = 2\n");
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        insert_i64, insert_i64_at, i64, edit::new_integer, "2", "2"
    }

    insert! {
        /// Insert a 8-bit signed integer.
        insert_i8, insert_i8_at, i8, edit::new_int, "-2", "-2"
    }

    insert! {
        /// Insert a 16-bit signed integer.
        insert_i16, insert_i16_at, i16, edit::new_int, "-2", "-2"
    }

    insert! {
        /// Insert a 32-bit signed integer.
        insert_i32, insert_i32_at, i32, edit::new_int, "-2", "-2"
    }

    insert! {
        /// Insert a 8-bit unsigned integer.
        insert_u8, insert_u8_at, u8, edit::new_int, "2", "2"
    }

    insert! {
        /// Insert a 16-bit unsigned integer.
        insert_u16, insert_u16_at, u16, edit::new_int, "2", "2"
    }

    insert! {
        /// Insert a 32-bit unsigned integer.
        insert_u32, insert_u32_at, u32, edit::new_int, "2", "2"
    }

    insert! {
        /// Insert a float.
        insert_f64, insert_f64_at, f64, edit::new_float, "2.5", "2.5"
    }

    insert! {
        /// Insert a 32-bit float, written with the shortest text that reads
        /// back as the same `f32`.
        insert_f32, insert_f32_at, f32, edit::new_f32, "0.1", "0.1"
    }

    /// Insert a date, time or date-time. Does nothing if it is none of the
    /// kinds TOML has, such as an offset without a time.
    pub fn insert_datetime<K>(&mut self, key: K, value: Datetime)
    where
        K: AsRef<str>,
    {
        self.insert_datetime_at(usize::MAX, key, value);
    }

    /// Insert a date, time or date-time at `index`, or at the end if
    /// `index` is past it. Does nothing if it is none of the kinds TOML has.
    ///
    /// See [`TableMut::insert_string_at`] for where it is written.
    pub fn insert_datetime_at<K>(&mut self, index: usize, key: K, value: Datetime)
    where
        K: AsRef<str>,
    {
        if let Some(raw) = edit::new_datetime(value) {
            self.data.insert_value(self.id, index, key.as_ref(), raw);
        }
    }

    /// Insert an empty inline array.
    pub fn insert_array<K>(&mut self, key: K) -> ArrayMut<'_>
    where
        K: AsRef<str>,
    {
        self.insert_array_at(usize::MAX, key)
    }

    /// Insert an empty inline array at `index`, or at the end if `index` is
    /// past it.
    ///
    /// See [`TableMut::insert_string_at`] for where it is written.
    pub fn insert_array_at<K>(&mut self, index: usize, key: K) -> ArrayMut<'_>
    where
        K: AsRef<str>,
    {
        let id = self
            .data
            .insert_value(self.id, index, key.as_ref(), edit::new_array())
            .unwrap_or(Id::DANGLING);

        ArrayMut::new(self.data, id)
    }

    /// Insert an empty inline table.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut b = root.insert_inline_table("b");
    /// b.insert_bool("c", true);
    /// b.insert_string("d", "x");
    /// assert_eq!(doc.to_string(), "a = 1\nb = { c = true, d = \"x\" }\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_inline_table<K>(&mut self, key: K) -> TableMut<'_>
    where
        K: AsRef<str>,
    {
        self.insert_inline_table_at(usize::MAX, key)
    }

    /// Insert an empty inline table at `index`, or at the end if `index` is
    /// past it.
    ///
    /// See [`TableMut::insert_string_at`] for where it is written.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("t = { a = 1, c = 3 }\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// t.insert_inline_table_at(1, "b").insert_i64("x", 2);
    /// assert_eq!(doc.to_string(), "t = { a = 1, b = { x = 2 }, c = 3 }\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_inline_table_at<K>(&mut self, index: usize, key: K) -> TableMut<'_>
    where
        K: AsRef<str>,
    {
        let raw = self.data.new_inline_table();

        let id = match self.data.insert_value(self.id, index, key.as_ref(), raw) {
            Some(id) => match self.data.get(id) {
                Some(Raw::InlineTable { table, .. }) => *table,
                _ => id,
            },
            None => Id::DANGLING,
        };

        TableMut::new(self.data, id)
    }

    /// Insert an empty table with a `[header]`, after the sections of this
    /// table and its sub-tables. In an inline table, an inline table is
    /// inserted instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[package]\nname = \"foo\"\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut deps = root.insert_table("dependencies");
    /// deps.insert_string("serde", "1.0");
    /// assert_eq!(doc.to_string(), "[package]\nname = \"foo\"\n\n[dependencies]\nserde = \"1.0\"\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_table<K>(&mut self, key: K) -> TableMut<'_>
    where
        K: AsRef<str>,
    {
        self.insert_table_at(usize::MAX, key)
    }

    /// Insert an empty table with a `[header]` at `index` of the table's
    /// keys, or at the end if `index` is past it. In an inline table, an
    /// inline table is inserted instead.
    ///
    /// The header is written before the first header written for the keys
    /// from `index` on, else after the sections of this table and its
    /// sub-tables. Keys written as lines in the table's own section always
    /// come before its headers in the file.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[package]\nname = \"foo\"\n\n[dependencies]\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_table_at(1, "features").insert_bool("default", true);
    /// assert_eq!(
    ///     doc.to_string(),
    ///     "[package]\nname = \"foo\"\n\n[features]\ndefault = true\n\n[dependencies]\n"
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_table_at<K>(&mut self, index: usize, key: K) -> TableMut<'_>
    where
        K: AsRef<str>,
    {
        let id = self
            .data
            .insert_table(self.id, index, key.as_ref())
            .unwrap_or(Id::DANGLING);

        TableMut::new(self.data, id)
    }
}

impl fmt::Debug for TableMut<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_ref().fmt(f)
    }
}
