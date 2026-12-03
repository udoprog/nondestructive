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
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Get the number of keys in the table.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Test if the table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    /// Get the value of the given key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Value<'a>> {
        let (_, id) = self.entries().iter().find(|(k, _)| **k == *key)?;
        Some(Value::new(self.data, *id))
    }

    /// Iterate over the keys and values of the table, in the order they were
    /// defined.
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
