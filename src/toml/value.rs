use core::fmt;

use crate::toml::data::{Data, Id, Raw, StringKind};
use crate::toml::{Any, Array, Datetime, Table};

/// A value inside of a [`Document`].
///
/// [`Document`]: crate::toml::Document
#[derive(Clone, Copy)]
pub struct Value<'a> {
    data: &'a Data,
    id: Id,
}

impl<'a> Value<'a> {
    #[inline]
    pub(crate) fn new(data: &'a Data, id: Id) -> Self {
        Self { data, id }
    }

    #[inline]
    fn raw(&self) -> Option<&'a Raw> {
        self.data.get(self.id)
    }

    /// Get the opaque [`Id`] of the value.
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Discriminate the value by type.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 1.5")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert!(matches!(root.get("a").map(|v| v.as_any()), Some(toml::Any::Float(1.5))));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_any(&self) -> Any<'a> {
        match self.raw() {
            Some(Raw::InlineTable { table, .. }) => Any::Table(Table::new(self.data, *table)),
            // A missing value is seen as an empty table.
            Some(Raw::Table { .. }) | None => Any::Table(Table::new(self.data, self.id)),
            Some(Raw::String { value, .. }) => Any::String(value),
            Some(Raw::Integer { value, .. }) => Any::Integer(*value),
            Some(Raw::Float { value, .. }) => Any::Float(*value),
            Some(Raw::Bool(b)) => Any::Bool(*b),
            Some(Raw::Datetime { value, .. }) => Any::Datetime(*value),
            Some(Raw::Array { .. } | Raw::TableArray(..)) => {
                Any::Array(Array::new(self.data, self.id))
            }
        }
    }

    /// Get the value as a [`Table`], either a `[table]` or an inline table.
    #[must_use]
    pub fn as_table(&self) -> Option<Table<'a>> {
        match self.raw()? {
            Raw::Table { .. } => Some(Table::new(self.data, self.id)),
            Raw::InlineTable { table, .. } => Some(Table::new(self.data, *table)),
            _ => None,
        }
    }

    /// Get the value as an [`Array`], either an inline array or an array of
    /// tables.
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
    /// assert_eq!(a.iter().filter_map(|v| v.as_i64()).sum::<i64>(), 6);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_array(&self) -> Option<Array<'a>> {
        match self.raw()? {
            Raw::Array { .. } | Raw::TableArray(..) => Some(Array::new(self.data, self.id)),
            _ => None,
        }
    }

    /// Get the decoded value of a string.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice(r#"a = "tab\there""#)?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_str()), Some("tab\there"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_str(&self) -> Option<&'a str> {
        match self.raw()? {
            Raw::String { value, .. } => Some(value),
            _ => None,
        }
    }

    /// Get the [`StringKind`] of a string.
    #[must_use]
    pub fn string_kind(&self) -> Option<StringKind> {
        match self.raw()? {
            Raw::String { kind, .. } => Some(*kind),
            _ => None,
        }
    }

    /// Get the value as a boolean.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self.raw()? {
            Raw::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Get the value of an integer.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self.raw()? {
            Raw::Integer { value, .. } => Some(*value),
            _ => None,
        }
    }

    /// Get the value of a non-negative integer.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        u64::try_from(self.as_i64()?).ok()
    }

    /// Get the value of a float.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self.raw()? {
            Raw::Float { value, .. } => Some(*value),
            _ => None,
        }
    }

    /// Get the value of a date, time or date-time.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 07:32:00.5")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let time = root.get("a").and_then(|v| v.as_datetime()?.time).context("missing time")?;
    /// assert_eq!((time.hour, time.nanosecond), (7, 500_000_000));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_datetime(&self) -> Option<Datetime> {
        match self.raw()? {
            Raw::Datetime { value, .. } => Some(*value),
            _ => None,
        }
    }
}

/// Writes the value as it appears in the source. A `[table]` or an array of
/// tables has no text of its own and is written as nothing.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let doc = toml::from_slice("a = [ 1, { b = 0x2a } ] # c")?;
/// let root = doc.as_ref().as_table().context("missing root")?;
/// assert_eq!(root.get("a").context("missing a")?.to_string(), "[ 1, { b = 0x2a } ]");
/// # Ok::<_, anyhow::Error>(())
/// ```
impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.data.write(self.id, f)
    }
}

impl fmt::Debug for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.as_any(), f)
    }
}
