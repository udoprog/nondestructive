use core::fmt;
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
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Get the number of values in the array.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items().len()
    }

    /// Test if the array is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items().is_empty()
    }

    /// Get the value at the given index.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<Value<'a>> {
        let id = match self.items() {
            Items::Inline(items) => items.get(index)?.value,
            Items::Tables(tables) => *tables.get(index)?,
        };

        Some(Value::new(self.data, id))
    }

    /// Iterate over the values of the array.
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
