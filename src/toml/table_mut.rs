use core::fmt;
use core::ops::Range;

use crate::toml::data::{Data, Id, Raw};
use crate::toml::edit;
use crate::toml::{ArrayMut, Datetime, Entry, Error, StringKind, Table, ValueMut};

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
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        /// let mut doc = toml::from_slice("a = 1 # a\n")?;
        /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
        #[doc = concat!("root.", stringify!($name), "(\"b\", ", $lit, ");")]
        #[doc = concat!("assert_eq!(doc.to_string(), \"a = 1 # a\\nb = ", $out, "\\n\");")]
        /// # Ok::<_, anyhow::Error>(())
        /// ```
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
    ///
    /// For an inline table this is the identifier of the value which holds
    /// it, the same as [`ValueMut::id`].
    ///
    /// [`ValueMut::id`]: crate::toml::ValueMut::id
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[t]\n")?;
    /// let t = doc.as_mut().into_table_mut().and_then(|t| t.get_into_mut("t")?.into_table_mut()).context("missing t")?;
    /// let id = t.id();
    /// doc.value_mut(id).into_table_mut().context("missing t")?.insert_i64("a", 1);
    /// assert_eq!(doc.to_string(), "[t]\na = 1\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.data.value_of(self.id)
    }

    /// Coerce into an immutable [`Table`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_i64("b", 2);
    /// assert_eq!(root.as_ref().get("b").and_then(|v| v.as_i64()), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Table<'_> {
        Table::new(self.data, self.id)
    }

    /// Convert into an immutable [`Table`] with the lifetime of the
    /// document.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\n")?;
    /// let root = doc.as_mut().into_table_mut().context("missing root")?;
    /// assert_eq!(root.into_ref().get("a").and_then(|v| v.as_i64()), Some(1));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn into_ref(self) -> Table<'a> {
        Table::new(self.data, self.id)
    }

    /// Get the number of keys in the table.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\nb.c = 2\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// assert_eq!(root.len(), 2);
    /// root.insert_i64("d", 3);
    /// assert_eq!(root.len(), 3);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_ref().len()
    }

    /// Test if the table is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// assert!(root.is_empty());
    /// root.insert_bool("a", true);
    /// assert!(!root.is_empty());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_ref().is_empty()
    }

    /// Test if the table contains `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a.b = 1\n")?;
    /// let root = doc.as_mut().into_table_mut().context("missing root")?;
    /// assert!(root.contains_key("a"));
    /// assert!(!root.contains_key("b"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn contains_key<K>(&self, key: K) -> bool
    where
        K: AsRef<str>,
    {
        self.data.entry(self.id, key.as_ref()).is_some()
    }

    /// Get the byte range of `key` as it is written for this table, in the
    /// text of its document as it is currently written.
    ///
    /// See [`Table::key_span`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_i64("bc", 2);
    /// assert_eq!(root.key_span("bc"), Some(6..8));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn key_span<K>(&self, key: K) -> Option<Range<usize>>
    where
        K: AsRef<str>,
    {
        self.data.key_span(self.id, key.as_ref())
    }

    /// Get the value of `key` mutably.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1 # c\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.get_mut("a").context("missing a")?.set_bool(false);
    /// assert!(root.get_mut("b").is_none());
    /// assert_eq!(doc.to_string(), "a = false # c\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn get_mut<K>(&mut self, key: K) -> Option<ValueMut<'_>>
    where
        K: AsRef<str>,
    {
        let id = self.data.entry(self.id, key.as_ref())?;
        Some(ValueMut::new(self.data, id))
    }

    /// Convert into the value of `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[t]\na = 1\n")?;
    /// let root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// t.insert_i64("b", 2);
    /// assert_eq!(doc.to_string(), "[t]\na = 1\nb = 2\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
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

    /// Rename the key `from` to `to`, returning whether it was renamed.
    ///
    /// The entry keeps its position among the table's keys, its value and
    /// the formatting and comments around it. Only the key's segment is
    /// rewritten wherever it is written: in its key-value line, in dotted
    /// keys, inside an inline table, and in the `[header]` of the table and
    /// of its sub-tables and arrays of tables.
    ///
    /// Renaming onto a key which is already present is refused: nothing is
    /// changed and `false` is returned, as it is when `from` is missing.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice(
    ///     r#"
    /// ## Before a.
    /// [repo."~/a"] # Trailing.
    /// url = "a"
    ///
    /// [repo."~/a".env]
    /// x = 1
    ///
    /// [repo."~/c"]
    /// "#,
    /// )?;
    ///
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut repo = root.get_into_mut("repo").and_then(|v| v.into_table_mut()).context("missing repo")?;
    /// assert!(repo.rename("~/a", "~/b"));
    /// assert!(!repo.rename("~/b", "~/c"));
    /// assert!(!repo.rename("~/x", "~/y"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r#"
    /// ## Before a.
    /// [repo."~/b"] # Trailing.
    /// url = "a"
    ///
    /// [repo."~/b".env]
    /// x = 1
    ///
    /// [repo."~/c"]
    /// "#
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn rename<F, T>(&mut self, from: F, to: T) -> bool
    where
        F: AsRef<str>,
        T: AsRef<str>,
    {
        self.data.rename_key(self.id, from.as_ref(), to.as_ref())
    }

    /// Remove every key from the table.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("x = 0\n\n[t]\na = 1\nb.c = 2\n\n[t.d]\ne = 3\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.get_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?.clear();
    /// assert_eq!(doc.to_string(), "x = 0\n\n[t]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn clear(&mut self) {
        self.data.clear_table(self.id);
    }

    /// Replace the body of the table with TOML text, as rendered by
    /// [`Table::body`].
    ///
    /// The header of the table, its position in the document and the
    /// comments before it are kept, and the body becomes `text` verbatim,
    /// comments included. Headers in `text` must be of sub-tables of this
    /// table, written with their absolute paths such as `[t.sub]`. A line
    /// ending is added after `text` if it lacks one and more of the document
    /// follows.
    ///
    /// Replacing the body with the unchanged text of [`Table::body`] leaves
    /// the document byte for byte identical.
    ///
    /// The document is parsed again, so other [`Id`]s taken from it before
    /// the call no longer refer to the same values. This table refers to
    /// the new table afterwards.
    ///
    /// [`Id`]: crate::toml::Id
    ///
    /// # Errors
    ///
    /// Errors without changing the document if the table has no body of its
    /// own ([`ErrorKind::NoBody`]), such as an inline table or one defined by
    /// dotted keys, if `text` is not TOML, if it has a header which is not of
    /// a sub-table ([`ErrorKind::OutsideTable`]), or if its keys or tables
    /// conflict with the rest of the document. The span of the error is in
    /// `text`, clamped to it if the conflict is reported elsewhere.
    ///
    /// [`ErrorKind::NoBody`]: crate::toml::ErrorKind::NoBody
    /// [`ErrorKind::OutsideTable`]: crate::toml::ErrorKind::OutsideTable
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("# About t.\n[t] # header\na = 1\n\n# About u.\n[u]\n")?;
    /// let root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    ///
    /// let body = t.as_ref().body().context("missing body")?;
    /// assert_eq!(body, "a = 1\n");
    ///
    /// t.replace_body("# New keys.\nb = 2\n\n[t.sub]\nc = 3\n")?;
    /// assert_eq!(t.as_ref().get("b").and_then(|v| v.as_i64()), Some(2));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     "# About t.\n[t] # header\n# New keys.\nb = 2\n\n[t.sub]\nc = 3\n\n# About u.\n[u]\n"
    /// );
    ///
    /// let root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// let error = t.replace_body("[u]\n").unwrap_err();
    /// assert_eq!(*error.kind(), toml::ErrorKind::OutsideTable);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn replace_body(&mut self, text: &str) -> Result<(), Error> {
        self.id = self.data.replace_body(self.id, text)?;
        Ok(())
    }

    /// Remove the entry at `key` and return it with all the text written for
    /// it, to be inserted elsewhere with [`TableMut::insert_entry`].
    ///
    /// The entry holds what [`TableMut::remove`] removes: the key-value
    /// lines written for it in the section of this table, such as a plain
    /// key, an inline table or dotted keys, and the `[header]` sections of
    /// it and its sub-tables, with the comments before each of them and
    /// their trailing comments. The paths in the keys and headers are
    /// rewritten for where the entry is inserted, and the rest of its text
    /// is kept verbatim.
    ///
    /// Comments directly before the first line of the document go with the
    /// entry if that line is its.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice(
    ///     r#"[repo."~/a"]
    /// url = "a"
    ///
    /// ## About b.
    /// [repo."~/b"] # b
    /// url = "b"
    ///
    /// [repo."~/b".env]
    /// x = 1
    /// "#,
    /// )?;
    ///
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut repo = root.get_into_mut("repo").and_then(|v| v.into_table_mut()).context("missing repo")?;
    /// let entry = repo.take_entry("~/b").context("missing ~/b")?;
    /// assert!(repo.take_entry("~/b").is_none());
    ///
    /// repo.insert_entry_at(0, "~/c", &entry)?;
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     &r#"
    /// ## About b.
    /// [repo."~/c"] # b
    /// url = "b"
    ///
    /// [repo."~/c".env]
    /// x = 1
    ///
    /// [repo."~/a"]
    /// url = "a"
    /// "#[1..]
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn take_entry<K>(&mut self, key: K) -> Option<Entry>
    where
        K: AsRef<str>,
    {
        self.data.take_entry(self.id, key.as_ref())
    }

    /// Insert an entry taken with [`TableMut::take_entry`] or
    /// [`Table::copy_entry`] at `key`, from this or another document.
    ///
    /// Anything at `key` is removed first. The entry's key-value lines are
    /// written where [`TableMut::insert_string`] writes a line, and its
    /// `[header]` sections where [`TableMut::insert_table`] writes a header.
    /// The paths in its keys and headers become the path to `key`, and the
    /// rest of its text, comments included, is kept. Line endings are made
    /// those of this document.
    ///
    /// Into an inline table, the entry's lines are written as items of the
    /// inline table, without their comments. An entry without any text,
    /// like an empty implicit table, is inserted with
    /// [`TableMut::insert_implicit_table`].
    ///
    /// The document is parsed again, so other [`Id`]s taken from it before
    /// the call no longer refer to the same values. This table refers to
    /// the new table afterwards.
    ///
    /// [`Id`]: crate::toml::Id
    ///
    /// # Errors
    ///
    /// Errors without changing the document if the entry has `[header]`
    /// sections and this is an inline table
    /// ([`ErrorKind::InlineHeaders`]), if this table is no longer in the
    /// document ([`ErrorKind::RemovedTable`]), or if the result does not
    /// parse, such as when a table elsewhere conflicts with it. The span of
    /// a parse error is empty.
    ///
    /// [`ErrorKind::InlineHeaders`]: crate::toml::ErrorKind::InlineHeaders
    /// [`ErrorKind::RemovedTable`]: crate::toml::ErrorKind::RemovedTable
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut from = toml::from_slice("# About a.\na = 1 # a\nb = 2\n")?;
    /// let mut root = from.as_mut().into_table_mut().context("missing root")?;
    /// let entry = root.take_entry("a").context("missing a")?;
    /// assert_eq!(from.to_string(), "b = 2\n");
    ///
    /// let mut to = toml::from_slice("[t]\r\nx = 1\r\n\r\n[u]\r\n")?;
    /// let root = to.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// t.insert_entry("a", &entry)?;
    /// t.insert_bool("y", true);
    /// assert_eq!(to.to_string(), "[t]\r\nx = 1\r\n# About a.\r\na = 1 # a\r\ny = true\r\n\r\n[u]\r\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_entry<K>(&mut self, key: K, entry: &Entry) -> Result<(), Error>
    where
        K: AsRef<str>,
    {
        self.insert_entry_at(usize::MAX, key, entry)
    }

    /// Insert an entry at `index` of the table's keys, or at the end if
    /// `index` is past it.
    ///
    /// See [`TableMut::insert_entry`].
    ///
    /// # Errors
    ///
    /// As [`TableMut::insert_entry`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let from = toml::from_slice("a = 1 # a\n")?;
    /// let entry = from.as_ref().as_table().and_then(|t| t.copy_entry("a")).context("missing a")?;
    ///
    /// let mut to = toml::from_slice("t = { x = 1, z = 3 }\n")?;
    /// let root = to.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// t.insert_entry_at(1, "y", &entry)?;
    /// assert_eq!(to.to_string(), "t = { x = 1, y = 1, z = 3 }\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_entry_at<K>(&mut self, index: usize, key: K, entry: &Entry) -> Result<(), Error>
    where
        K: AsRef<str>,
    {
        self.id = self
            .data
            .insert_entry(self.id, index, key.as_ref(), entry)?;
        Ok(())
    }

    insert! {
        /// Insert a basic string.
        insert_string, insert_string_at, &str, edit::new_string, "\"x\"", "\\\"x\\\""
    }

    /// Insert a string written as `kind`, returning the kind it is written
    /// as.
    ///
    /// A string which `kind` cannot hold is written as another, see
    /// [`ValueMut::set_string_kind`]. An existing value written as text is
    /// replaced where it is, anything else at `key` is removed first.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml::{self, StringKind};
    ///
    /// let mut doc = toml::from_slice("a = 1 # a\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// assert_eq!(root.insert_string_with("b", r"C:\x", StringKind::Literal), StringKind::Literal);
    /// assert_eq!(root.insert_string_with("c", "it's", StringKind::Literal), StringKind::Basic);
    /// assert_eq!(doc.to_string(), "a = 1 # a\nb = 'C:\\x'\nc = \"it's\"\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string_with<K, S>(&mut self, key: K, string: S, kind: StringKind) -> StringKind
    where
        K: AsRef<str>,
        S: AsRef<str>,
    {
        self.insert_string_with_at(usize::MAX, key, string, kind)
    }

    /// Like [`TableMut::insert_string_with`], but inserts at `index` of the
    /// table's keys, or at the end if `index` is past it.
    ///
    /// See [`TableMut::insert_string_at`] for where it is written.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml::{self, StringKind};
    ///
    /// let mut doc = toml::from_slice("a = 1\nc = 3 # c\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_string_with_at(1, "b", "x", StringKind::Literal);
    /// assert_eq!(doc.to_string(), "a = 1\nb = 'x'\nc = 3 # c\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string_with_at<K, S>(
        &mut self,
        index: usize,
        key: K,
        string: S,
        kind: StringKind,
    ) -> StringKind
    where
        K: AsRef<str>,
        S: AsRef<str>,
    {
        let key = key.as_ref();
        let existing = self.data.entry(self.id, key);
        let (raw, kind) = self.data.new_string_kind(existing, string.as_ref(), kind);
        self.data.insert_value(self.id, index, key, raw);
        kind
    }

    insert! {
        /// Insert a boolean.
        insert_bool, insert_bool_at, bool, Raw::Bool, "true", "true"
    }

    insert! {
        /// Insert an integer.
        insert_i64, insert_i64_at, i64, edit::new_integer, "2", "2"
    }

    insert! {
        /// Insert an 8-bit signed integer.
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
        /// Insert an 8-bit unsigned integer.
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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1979-05-27\n")?;
    /// let a = doc.as_ref().as_table().and_then(|t| t.get("a")?.as_datetime()).context("missing a")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_datetime("b", a);
    /// assert_eq!(doc.to_string(), "a = 1979-05-27\nb = 1979-05-27\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 07:32:00\n")?;
    /// let a = doc.as_ref().as_table().and_then(|t| t.get("a")?.as_datetime()).context("missing a")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_datetime_at(0, "b", a);
    /// assert_eq!(doc.to_string(), "b = 07:32:00\na = 07:32:00\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_datetime_at<K>(&mut self, index: usize, key: K, value: Datetime)
    where
        K: AsRef<str>,
    {
        if let Some(raw) = edit::new_datetime(value) {
            self.data.insert_value(self.id, index, key.as_ref(), raw);
        }
    }

    /// Insert an empty inline array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[package]\nname = \"foo\"\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut package = root.get_mut("package").and_then(|v| v.into_table_mut()).context("missing package")?;
    /// let mut authors = package.insert_array("authors");
    /// authors.push_string("me");
    /// assert_eq!(doc.to_string(), "[package]\nname = \"foo\"\nauthors = [\"me\"]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\nc = 3\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_array_at(1, "b").push_i64(2);
    /// assert_eq!(doc.to_string(), "a = 1\nb = [2]\nc = 3\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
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

    /// Insert an empty array of tables, whose tables are written with
    /// `[[header]]`s. In an inline table, an inline array is inserted
    /// instead.
    ///
    /// Anything at `key` is removed first. An array of tables is only written
    /// through the tables in it, see [`ArrayMut::push_table`], so one which
    /// stays empty is gone once the document is parsed again.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[package]\nname = \"foo\"\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut bin = root.insert_table_array("bin");
    /// bin.push_table().insert_string("name", "a");
    /// bin.push_table().insert_string("name", "b");
    /// assert_eq!(
    ///     doc.to_string(),
    ///     "[package]\nname = \"foo\"\n\n[[bin]]\nname = \"a\"\n\n[[bin]]\nname = \"b\"\n"
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_table_array<K>(&mut self, key: K) -> ArrayMut<'_>
    where
        K: AsRef<str>,
    {
        self.insert_table_array_at(usize::MAX, key)
    }

    /// Insert an empty array of tables at `index` of the table's keys, or at
    /// the end if `index` is past it.
    ///
    /// See [`TableMut::insert_table_array`], and
    /// [`TableMut::insert_table_at`] for where its headers are written.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[a]\n\n[c]\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_table_array_at(1, "b").push_table().insert_i64("x", 1);
    /// assert_eq!(doc.to_string(), "[a]\n\n[[b]]\nx = 1\n\n[c]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_table_array_at<K>(&mut self, index: usize, key: K) -> ArrayMut<'_>
    where
        K: AsRef<str>,
    {
        let id = self
            .data
            .insert_table_array(self.id, index, key.as_ref())
            .unwrap_or(Id::DANGLING);

        ArrayMut::new(self.data, id)
    }

    /// Insert an empty implicit table: one without text of its own, which
    /// is written only through what is inserted into it, like the `repo`
    /// table of a document with a `[repo."~/b"]` header but no `[repo]`.
    ///
    /// Sub-tables inserted with [`TableMut::insert_table`] get headers with
    /// the full path, and no header is written for the implicit table
    /// itself. Once a key is inserted into it, which needs a section of its
    /// own, it gets its `[header]`, written before the first header of its
    /// sub-tables. An implicit table inside an inline table is written as
    /// dotted keys.
    ///
    /// Anything at `key` is removed first. An implicit table which stays
    /// empty is not written at all, so it is gone once the document is
    /// parsed again.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("# Config.\nname = \"x\"\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut repo = root.insert_implicit_table("repo");
    /// repo.insert_table("~/b").insert_string("url", "b");
    /// assert_eq!(doc.to_string(), "# Config.\nname = \"x\"\n\n[repo.\"~/b\"]\nurl = \"b\"\n");
    ///
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// let mut repo = root.get_into_mut("repo").and_then(|v| v.into_table_mut()).context("missing repo")?;
    /// repo.insert_bool("default", true);
    /// assert_eq!(
    ///     doc.to_string(),
    ///     "# Config.\nname = \"x\"\n\n[repo]\ndefault = true\n\n[repo.\"~/b\"]\nurl = \"b\"\n"
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_implicit_table<K>(&mut self, key: K) -> TableMut<'_>
    where
        K: AsRef<str>,
    {
        self.insert_implicit_table_at(usize::MAX, key)
    }

    /// Insert an empty implicit table at `index` of the table's keys, or at
    /// the end if `index` is past it.
    ///
    /// See [`TableMut::insert_implicit_table`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("[a]\n\n[c]\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_implicit_table_at(1, "b").insert_table("x");
    /// assert_eq!(root.as_ref().iter().map(|(k, _)| k).collect::<Vec<_>>(), ["a", "b", "c"]);
    /// assert_eq!(doc.to_string(), "[a]\n\n[b.x]\n\n[c]\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_implicit_table_at<K>(&mut self, index: usize, key: K) -> TableMut<'_>
    where
        K: AsRef<str>,
    {
        let id = self
            .data
            .insert_implicit_table(self.id, index, key.as_ref())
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
