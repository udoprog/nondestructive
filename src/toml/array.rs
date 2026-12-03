use core::fmt;
use core::slice;

use crate::toml::data::{ArrayItem, Data, Id, Raw};
use crate::toml::Value;

/// An array, like `[1, 2, 3]`.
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

    fn items(&self) -> &'a [ArrayItem] {
        match self.data.get(self.id) {
            Some(Raw::Array { items, .. }) => items,
            _ => &[],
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
        let item = self.items().get(index)?;
        Some(Value::new(self.data, item.value))
    }

    /// Iterate over the values of the array.
    #[must_use]
    pub fn iter(&self) -> Iter<'a> {
        Iter {
            data: self.data,
            iter: self.items().iter(),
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

/// An iterator over the values of an [`Array`].
pub struct Iter<'a> {
    data: &'a Data,
    iter: slice::Iter<'a, ArrayItem>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = Value<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let item = self.iter.next()?;
        Some(Value::new(self.data, item.value))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let item = self.iter.next_back()?;
        Some(Value::new(self.data, item.value))
    }
}

impl ExactSizeIterator for Iter<'_> {}
