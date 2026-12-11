use core::fmt;
use core::ops::Range;
use core::slice;

use crate::toml::data::{ArrayItem, Data, Id, Raw};
use crate::toml::Value;

/// An array, like `[1, 2, 3]`, or an array of tables from `[[table]]`
/// headers.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let doc = toml::from_slice("a = ['x', 'y']")?;
/// let root = doc.as_ref().as_table().context("missing root")?;
/// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
/// assert_eq!(a.get(1).and_then(|v| v.as_str()), Some("y"));
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone, Copy)]
pub struct Array<'a> {
    data: &'a Data,
    id: Id,
}

impl<'a> Array<'a> {
    #[inline]
    pub(crate) fn new(data: &'a Data, id: Id) -> Self {
        Self { data, id }
    }

    fn items(&self) -> Items<'a> {
        match self.data.get(self.id) {
            Some(Raw::Array { items, .. }) => Items::Inline(items),
            Some(Raw::TableArray(tables)) => Items::Tables(tables),
            _ => Items::Inline(&[]),
        }
    }

    /// Get the opaque [`Id`] of the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = [1, 2, 3]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
    /// assert_eq!(doc.value(a.id()).as_array().map(|a| a.len()), Some(3));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Get the byte range of the array in the text of its document as it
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
    /// let doc = toml::from_slice("a = [ 1, 2 ] # a")?;
    /// let text = doc.to_string();
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
    /// assert_eq!(a.span().map(|s| &text[s]), Some("[ 1, 2 ]"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn span(&self) -> Option<Range<usize>> {
        self.data.span(self.id)
    }

    /// Get the number of values in the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = [1, 2, 3]\n[[b]]\n[[b]]\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_array()).map(|a| a.len()), Some(3));
    /// assert_eq!(root.get("b").and_then(|v| v.as_array()).map(|a| a.len()), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.items().len()
    }

    /// Test if the array is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = []\nb = [1]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_array()).map(|a| a.is_empty()), Some(true));
    /// assert_eq!(root.get("b").and_then(|v| v.as_array()).map(|a| a.is_empty()), Some(false));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items().is_empty()
    }

    /// Get the value at the given index.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = [1, 2, 3]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
    /// assert_eq!(a.get(2).and_then(|v| v.as_i64()), Some(3));
    /// assert!(a.get(3).is_none());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn get(&self, index: usize) -> Option<Value<'a>> {
        let id = match self.items() {
            Items::Inline(items) => items.get(index)?.value,
            Items::Tables(tables) => *tables.get(index)?,
        };

        Some(Value::new(self.data, id))
    }

    /// Get the first value of the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = [1, 2, 3]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
    /// assert_eq!(a.first().and_then(|v| v.as_i64()), Some(1));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn first(&self) -> Option<Value<'a>> {
        self.get(0)
    }

    /// Get the last value of the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = [1, 2, 3]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
    /// assert_eq!(a.last().and_then(|v| v.as_i64()), Some(3));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn last(&self) -> Option<Value<'a>> {
        self.get(self.len().checked_sub(1)?)
    }

    /// Iterate over the values of the array.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[[a]]\nb = 1\n[[a]]\nb = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_array()).context("missing a")?;
    /// let values = a.iter().filter_map(|v| v.as_table()?.get("b")?.as_i64()).collect::<Vec<_>>();
    /// assert_eq!(values, [1, 2]);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn iter(&self) -> Iter<'a> {
        Iter {
            data: self.data,
            iter: match self.items() {
                Items::Inline(items) => IterInner::Inline(items.iter()),
                Items::Tables(tables) => IterInner::Tables(tables.iter()),
            },
        }
    }
}

impl<'a> IntoIterator for Array<'a> {
    type Item = Value<'a>;
    type IntoIter = Iter<'a>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &Array<'a> {
    type Item = Value<'a>;
    type IntoIter = Iter<'a>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl fmt::Debug for Array<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

#[derive(Clone, Copy)]
enum Items<'a> {
    Inline(&'a [ArrayItem]),
    Tables(&'a [Id]),
}

impl Items<'_> {
    fn len(self) -> usize {
        match self {
            Items::Inline(items) => items.len(),
            Items::Tables(tables) => tables.len(),
        }
    }

    fn is_empty(self) -> bool {
        self.len() == 0
    }
}

enum IterInner<'a> {
    Inline(slice::Iter<'a, ArrayItem>),
    Tables(slice::Iter<'a, Id>),
}

/// An iterator over the values of an [`Array`].
pub struct Iter<'a> {
    data: &'a Data,
    iter: IterInner<'a>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = Value<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let id = match &mut self.iter {
            IterInner::Inline(iter) => iter.next()?.value,
            IterInner::Tables(iter) => *iter.next()?,
        };

        Some(Value::new(self.data, id))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.iter {
            IterInner::Inline(iter) => iter.size_hint(),
            IterInner::Tables(iter) => iter.size_hint(),
        }
    }
}

impl DoubleEndedIterator for Iter<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let id = match &mut self.iter {
            IterInner::Inline(iter) => iter.next_back()?.value,
            IterInner::Tables(iter) => *iter.next_back()?,
        };

        Some(Value::new(self.data, id))
    }
}

impl ExactSizeIterator for Iter<'_> {}
