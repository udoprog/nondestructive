use crate::toml::{Array, Datetime, Table};

/// The type of a [`Value`], with its contents.
///
/// See [`Value::as_any`].
///
/// [`Value`]: crate::toml::Value
/// [`Value::as_any`]: crate::toml::Value::as_any
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Any<'a> {
    /// A [`Table`], either a `[table]` or an inline table.
    Table(Table<'a>),
    /// An [`Array`], either an inline array or an array of tables.
    Array(Array<'a>),
    /// A string, decoded.
    String(&'a str),
    /// An integer.
    Integer(i64),
    /// A float.
    Float(f64),
    /// A boolean.
    Bool(bool),
    /// A date, time or both.
    Datetime(Datetime),
}
