use core::fmt;
use core::slice;

use alloc::boxed::Box;

use crate::toml::data::{Data, Id, Raw};
use crate::toml::Value;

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
        self.id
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
