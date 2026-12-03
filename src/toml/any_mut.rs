use crate::toml::{ArrayMut, Id, TableMut, ValueMut};

/// The type of a [`ValueMut`], with its contents.
///
/// See [`ValueMut::into_any_mut`].
#[derive(Debug)]
#[non_exhaustive]
pub enum AnyMut<'a> {
    /// A string, number, boolean or date.
    Scalar(ValueMut<'a>),
    /// A [`TableMut`], either a `[table]` or an inline table.
    Table(TableMut<'a>),
    /// An [`ArrayMut`], either an inline array or an array of tables.
    Array(ArrayMut<'a>),
}

impl AnyMut<'_> {
    /// Get the opaque [`Id`] of the value.
    #[must_use]
    pub fn id(&self) -> Id {
        match self {
            AnyMut::Scalar(v) => v.id(),
            AnyMut::Table(v) => v.id(),
            AnyMut::Array(v) => v.id(),
        }
    }
}
