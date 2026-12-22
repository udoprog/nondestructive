use core::fmt;
use core::ops::Range;
use core::slice;

use alloc::boxed::Box;
use alloc::string::String;

use crate::toml::data::{Data, Id, Raw};
use crate::toml::{Entry, Value};

/// A table, from a `[table]` header, dotted keys or an inline table.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let doc = toml::from_slice("a.b = 1\na.c = 2\n")?;
/// let root = doc.as_ref().as_table().context("missing root")?;
/// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
///
/// let keys = a.iter().map(|(k, _)| k).collect::<Vec<_>>();
/// assert_eq!(keys, ["b", "c"]);
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone, Copy)]
pub struct Table<'a> {
    data: &'a Data,
    id: Id,
}

impl<'a> Table<'a> {
    #[inline]
    pub(crate) fn new(data: &'a Data, id: Id) -> Self {
        Self { data, id }
    }

    fn entries(&self) -> &'a [(Box<str>, Id)] {
        match self.data.get(self.id) {
            Some(Raw::Table { entries, .. }) => entries,
            _ => &[],
        }
    }

    /// Get the opaque [`Id`] of the table.
    ///
    /// For an inline table this is the identifier of the value which holds
    /// it, the same as [`Value::id`].
    ///
    /// [`Value::id`]: crate::toml::Value::id
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[a]\nb = 1\nc = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert_eq!(doc.value(a.id()).as_table().map(|t| t.len()), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.data.value_of(self.id)
    }

    /// Get the byte range of the table in the text of its document as it
    /// is currently written.
    ///
    /// See [`Document::span`] for what a span covers.
    ///
    /// [`Document::span`]: crate::toml::Document::span
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("x = 1\n\n[a]\nb = 1 # b\n")?;
    /// let text = doc.to_string();
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert_eq!(a.span().map(|s| &text[s]), Some("[a]\nb = 1"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn span(&self) -> Option<Range<usize>> {
        self.data.span(self.id)
    }

    /// Get the number of keys in the table.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[a]\nb = 1\nc = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert_eq!(a.len(), 2);
    /// assert_eq!(root.len(), 1);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Test if the table is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = {}\nb = { c = 1 }")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_table()).map(|t| t.is_empty()), Some(true));
    /// assert_eq!(root.get("b").and_then(|v| v.as_table()).map(|t| t.is_empty()), Some(false));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    /// Get the value of the given key.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[a]\nb = 1\nc = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert_eq!(a.get("c").and_then(|v| v.as_i64()), Some(2));
    /// assert!(a.get("d").is_none());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Value<'a>> {
        let (_, id) = self.entries().iter().find(|(k, _)| **k == *key)?;
        Some(Value::new(self.data, *id))
    }

    /// Test if the table contains the given key.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[a]\nb = 1\nc = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert!(a.contains_key("b"));
    /// assert!(!a.contains_key("d"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Get the byte range of `key` as it is written for this table, in the
    /// text of its document as it is currently written.
    ///
    /// The span covers the one segment of the key which names `key`, quotes
    /// included: `b` in `a.b = 1` for the table `a`, or in the header
    /// `[a.b]`. Where the key is written several times, such as by dotted
    /// keys or the headers of an array of tables, the first is used.
    ///
    /// Returns `None` if the table has no such key.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a.\"b c\" = 1\nd = { e = 2 }\n")?;
    /// let text = doc.to_string();
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert_eq!(a.key_span("b c").map(|s| &text[s]), Some("\"b c\""));
    /// let d = root.get("d").and_then(|v| v.as_table()).context("missing d")?;
    /// assert_eq!(d.key_span("e").map(|s| &text[s]), Some("e"));
    /// assert_eq!(d.key_span("f"), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn key_span(&self, key: &str) -> Option<Range<usize>> {
        self.data.key_span(self.id, key)
    }

    /// Render the body of the table as standalone TOML text.
    ///
    /// The body of a `[header]` table, or of an element of an array of
    /// tables, is everything after the line of its header: its keys with
    /// the comments and blank lines between them, and the sections of its
    /// sub-tables which directly follow it. Sub-table headers keep their
    /// absolute paths, such as `[t.sub]`, so the body reads exactly as it is
    /// written in the document. The header line itself and the comments
    /// before it are not part of the body, and neither are the comments
    /// directly before the next header which is not of a sub-table, with no
    /// blank line between them and it, together with the blank lines before
    /// them. A sub-table written after an unrelated table is not part of the
    /// body.
    ///
    /// The body of the root table is everything before the first header.
    ///
    /// Returns `None` for inline tables and tables defined through dotted
    /// keys or sub-table headers, which have no body of their own.
    ///
    /// The body can be replaced with [`TableMut::replace_body`], and
    /// replacing it with its unchanged text leaves the document as it was.
    ///
    /// [`TableMut::replace_body`]: crate::toml::TableMut::replace_body
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice(
    ///     r##"
    /// ## The root.
    /// a = 1
    ///
    /// ## About t.
    /// [t] # header
    /// b = 2 # b
    ///
    /// [t.sub]
    /// c = 3
    ///
    /// ## About u.
    /// [u]
    /// d = 4
    /// "##,
    /// )?;
    ///
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.body().as_deref(), Some("\n# The root.\na = 1\n"));
    ///
    /// let t = root.get("t").and_then(|v| v.as_table()).context("missing t")?;
    /// assert_eq!(t.body().as_deref(), Some("b = 2 # b\n\n[t.sub]\nc = 3\n"));
    ///
    /// let u = root.get("u").and_then(|v| v.as_table()).context("missing u")?;
    /// assert_eq!(u.body().as_deref(), Some("d = 4\n"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn body(&self) -> Option<String> {
        Some(self.data.body(self.id)?.as_str().into())
    }

    /// Copy the entry at `key` with all the text written for it, to be
    /// inserted elsewhere with [`TableMut::insert_entry`].
    ///
    /// See [`TableMut::take_entry`] for what the entry holds.
    ///
    /// [`TableMut::insert_entry`]: crate::toml::TableMut::insert_entry
    /// [`TableMut::take_entry`]: crate::toml::TableMut::take_entry
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let from = toml::from_slice("# About a.\na = { b = 1 } # a\n")?;
    /// let entry = from.as_ref().as_table().and_then(|t| t.copy_entry("a")).context("missing a")?;
    ///
    /// let mut to = toml::from_slice("[t]\nx = 1\n")?;
    /// let root = to.as_mut().into_table_mut().context("missing root")?;
    /// let mut t = root.get_into_mut("t").and_then(|v| v.into_table_mut()).context("missing t")?;
    /// t.insert_entry("c", &entry)?;
    /// assert_eq!(to.to_string(), "[t]\nx = 1\n# About a.\nc = { b = 1 } # a\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn copy_entry(&self, key: &str) -> Option<Entry> {
        self.data.copy_entry(self.id, key)
    }

    /// Iterate over the keys and values of the table, in the order they were
    /// defined.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[a]\nb = 1\nc = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// let entries = a.iter().map(|(k, v)| (k, v.as_i64())).collect::<Vec<_>>();
    /// assert_eq!(entries, [("b", Some(1)), ("c", Some(2))]);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn iter(&self) -> Iter<'a> {
        Iter {
            data: self.data,
            iter: self.entries().iter(),
        }
    }
}

impl<'a> IntoIterator for Table<'a> {
    type Item = (&'a str, Value<'a>);
    type IntoIter = Iter<'a>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &Table<'a> {
    type Item = (&'a str, Value<'a>);
    type IntoIter = Iter<'a>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl fmt::Debug for Table<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// An iterator over the keys and values of a [`Table`].
pub struct Iter<'a> {
    data: &'a Data,
    iter: slice::Iter<'a, (Box<str>, Id)>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a str, Value<'a>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (key, id) = self.iter.next()?;
        Some((key, Value::new(self.data, *id)))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let (key, id) = self.iter.next_back()?;
        Some((key, Value::new(self.data, *id)))
    }
}

impl ExactSizeIterator for Iter<'_> {}
