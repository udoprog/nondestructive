use core::fmt;
use core::ops::Range;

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

macro_rules! as_integer {
    ($name:ident, $ty:ty, $desc:literal, $ok:literal $(, $bad:literal)?) => {
        #[doc = concat!("Get the value of an integer as ", $desc, ", or `None` if it is out of range.")]
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::toml;
        ///
        #[doc = concat!("let doc = toml::from_slice(\"a = ", $ok, $("\\nb = ", $bad,)? "\")?;")]
        /// let root = doc.as_ref().as_table().context("missing root")?;
        #[doc = concat!("assert_eq!(root.get(\"a\").and_then(|v| v.", stringify!($name), "()), Some(", $ok, "));")]
        $(
        #[doc = concat!("assert_eq!(root.get(\"b\").and_then(|v| v.", stringify!($name), "()), None); // ", $bad, " is out of range")]
        )?
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        #[must_use]
        pub fn $name(&self) -> Option<$ty> {
            <$ty>::try_from(self.as_i64()?).ok()
        }
    };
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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 1")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").context("missing a")?;
    /// assert_eq!(doc.value(a.id()).as_i64(), Some(1));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Get the byte range of the value in the text of its document as it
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
    /// let doc = toml::from_slice("a = { b = [1, 2] }")?;
    /// let text = doc.to_string();
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let b = root.get("a").and_then(|v| v.as_table()?.get("b")).context("missing b")?;
    /// assert_eq!(b.span().map(|s| &text[s]), Some("[1, 2]"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn span(&self) -> Option<Range<usize>> {
        self.data.span(self.id)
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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[a]\nb = 1\nc = { d = 2 }\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let a = root.get("a").and_then(|v| v.as_table()).context("missing a")?;
    /// assert_eq!(a.get("b").and_then(|v| v.as_i64()), Some(1));
    /// let c = a.get("c").and_then(|v| v.as_table()).context("missing c")?;
    /// assert_eq!(c.get("d").and_then(|v| v.as_i64()), Some(2));
    /// assert!(a.get("b").and_then(|v| v.as_table()).is_none());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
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
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 'x'\nb = \"x\"\nc = 1")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.string_kind()), Some(toml::StringKind::Literal));
    /// assert_eq!(root.get("b").and_then(|v| v.string_kind()), Some(toml::StringKind::Basic));
    /// assert_eq!(root.get("c").and_then(|v| v.string_kind()), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn string_kind(&self) -> Option<StringKind> {
        match self.raw()? {
            Raw::String { kind, .. } => Some(*kind),
            _ => None,
        }
    }

    /// Get the value as a boolean.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = true\nb = 'true'")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_bool()), Some(true));
    /// assert_eq!(root.get("b").and_then(|v| v.as_bool()), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self.raw()? {
            Raw::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Get the value of an integer.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 0x10\nb = -1_000\nc = 1.0")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_i64()), Some(16));
    /// assert_eq!(root.get("b").and_then(|v| v.as_i64()), Some(-1000));
    /// assert_eq!(root.get("c").and_then(|v| v.as_i64()), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self.raw()? {
            Raw::Integer { value, .. } => Some(*value),
            _ => None,
        }
    }

    /// Get the value of a non-negative integer.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 42\nb = -1")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_u64()), Some(42));
    /// assert_eq!(root.get("b").and_then(|v| v.as_u64()), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        u64::try_from(self.as_i64()?).ok()
    }

    as_integer!(as_i8, i8, "an `i8`", "-128", "128");
    as_integer!(as_i16, i16, "an `i16`", "-32768", "32768");
    as_integer!(as_i32, i32, "an `i32`", "-2147483648", "2147483648");
    as_integer!(as_i128, i128, "an `i128`", "-9223372036854775808");
    as_integer!(as_u8, u8, "a `u8`", "255", "256");
    as_integer!(as_u16, u16, "a `u16`", "65535", "65536");
    as_integer!(as_u32, u32, "a `u32`", "4294967295", "-1");
    as_integer!(as_u128, u128, "a `u128`", "9223372036854775807", "-1");

    /// Get the value of a float.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 6.25e-1\nb = nan\nc = 1")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_f64()), Some(0.625));
    /// assert!(root.get("b").and_then(|v| v.as_f64()).is_some_and(f64::is_nan));
    /// assert_eq!(root.get("c").and_then(|v| v.as_f64()), None);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self.raw()? {
            Raw::Float { value, .. } => Some(*value),
            _ => None,
        }
    }

    /// Get the value of a float rounded to the nearest `f32`, or `None` if
    /// it is finite but out of the range of an `f32`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 0.1\nb = 1e300\nc = -inf")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// assert_eq!(root.get("a").and_then(|v| v.as_f32()), Some(0.1));
    /// assert_eq!(root.get("b").and_then(|v| v.as_f32()), None);
    /// assert_eq!(root.get("c").and_then(|v| v.as_f32()), Some(f32::NEG_INFINITY));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_f32(&self) -> Option<f32> {
        let value = self.as_f64()?;
        // Rounds to nearest, which is how a float literal becomes an `f32`.
        #[allow(clippy::cast_possible_truncation)]
        let out = value as f32;

        if out.is_infinite() && value.is_finite() {
            return None;
        }

        Some(out)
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
