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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = [1]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let id = root.get("a").context("missing a")?.id();
    /// assert_eq!(doc.value_mut(id).into_any_mut().id(), id);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn id(&self) -> Id {
        match self {
            AnyMut::Scalar(v) => v.id(),
            AnyMut::Table(v) => v.id(),
            AnyMut::Array(v) => v.id(),
        }
    }
}
