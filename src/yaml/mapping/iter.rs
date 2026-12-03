use core::slice;

use bstr::BStr;

use crate::yaml::data::{Data, Id};
use crate::yaml::mapping::Key;
use crate::yaml::Value;

/// An immutable iterator over a [`Mapping`][crate::yaml::Mapping].
///
/// See [`Mapping::iter`][crate::yaml::Mapping::iter].
pub struct Iter<'a> {
    data: &'a Data,
    iter: slice::Iter<'a, Id>,
}

impl<'a> Iter<'a> {
    #[inline]
    pub(crate) fn new(data: &'a Data, slice: &'a [Id]) -> Self {
        Self {
            data,
            iter: slice.iter(),
        }
    }
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a BStr, Value<'a>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let item = self.data.mapping_item(*self.iter.next()?);
        let key = self.data.str(item.key.id);
        let value = Value::new(self.data, item.value);
        Some((key, value))
    }

    #[inline]
    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        let item = self.data.mapping_item(*self.iter.nth(n)?);
        let key = self.data.str(item.key.id);
        let value = Value::new(self.data, item.value);
        Some((key, value))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let item = self.data.mapping_item(*self.iter.next_back()?);
        let key = self.data.str(item.key.id);
        let value = Value::new(self.data, item.value);
        Some((key, value))
    }

    #[inline]
    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        let item = self.data.mapping_item(*self.iter.nth_back(n)?);
        let key = self.data.str(item.key.id);
        let value = Value::new(self.data, item.value);
        Some((key, value))
    }
}

impl ExactSizeIterator for Iter<'_> {}

/// An immutable iterator over the entries of a [`Mapping`][crate::yaml::Mapping].
///
/// See [`Mapping::entries`][crate::yaml::Mapping::entries].
pub struct Entries<'a> {
    data: &'a Data,
    iter: slice::Iter<'a, Id>,
}

impl<'a> Entries<'a> {
    #[inline]
    pub(crate) fn new(data: &'a Data, slice: &'a [Id]) -> Self {
        Self {
            data,
            iter: slice.iter(),
        }
    }

    fn entry(&self, id: Id) -> (Key<'a>, Value<'a>) {
        let item = self.data.mapping_item(id);
        (Key::new(self.data, item), Value::new(self.data, item.value))
    }
}

impl<'a> Iterator for Entries<'a> {
    type Item = (Key<'a>, Value<'a>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let id = *self.iter.next()?;
        Some(self.entry(id))
    }

    #[inline]
    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        let id = *self.iter.nth(n)?;
        Some(self.entry(id))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl DoubleEndedIterator for Entries<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let id = *self.iter.next_back()?;
        Some(self.entry(id))
    }

    #[inline]
    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        let id = *self.iter.nth_back(n)?;
        Some(self.entry(id))
    }
}

impl ExactSizeIterator for Entries<'_> {}
