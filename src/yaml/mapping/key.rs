use core::fmt;

use bstr::BStr;

use crate::yaml::data::Data;
use crate::yaml::raw;
use crate::yaml::Value;

/// The key of a mapping entry, as given by [`Mapping::entries`].
///
/// [`Mapping::entries`]: crate::yaml::Mapping::entries
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::yaml;
///
/// let doc = yaml::from_slice("&a one: 1\n*a : 2\n? [x, y]\n: 3\n")?;
/// let root = doc.as_ref().as_mapping().context("missing mapping")?;
/// let keys = root.entries().map(|(key, _)| key).collect::<Vec<_>>();
///
/// assert_eq!(keys[0].as_bstr(), "one");
/// assert_eq!(keys[0].as_value().and_then(|v| v.anchor()), Some("a".into()));
///
/// let alias = keys[1].as_value().context("missing key node")?;
/// assert_eq!(alias.resolve_alias().and_then(|v| v.as_str()), Some("one"));
///
/// let sequence = keys[2].as_value().and_then(|v| v.as_sequence()).context("missing key")?;
/// assert!(sequence.iter().filter_map(|v| v.as_str()).eq(["x", "y"]));
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone, Copy)]
pub struct Key<'a> {
    data: &'a Data,
    item: &'a raw::MappingItem,
}

impl<'a> Key<'a> {
    pub(crate) fn new(data: &'a Data, item: &'a raw::MappingItem) -> Self {
        Self { data, item }
    }

    /// The key as text, which is what [`Mapping::get`] looks it up by.
    ///
    /// [`Mapping::get`]: crate::yaml::Mapping::get
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("{first: 1, 'second': 2}")?;
    /// let mapping = doc.as_ref().as_mapping().context("not a mapping")?;
    ///
    /// let keys = mapping.entries().map(|(k, _)| k.as_bstr()).collect::<Vec<_>>();
    /// assert_eq!(keys, ["first", "second"]);
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_bstr(&self) -> &'a BStr {
        self.data.str(self.item.key.id)
    }

    /// The key as a value, giving access to its properties, the anchor an
    /// alias key names and keys which are collections.
    ///
    /// This is `None` for a key which is only text: an implicit key such as
    /// `key: value` without properties.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("plain: 1\n&a anchored: 2\n")?;
    /// let mapping = doc.as_ref().as_mapping().context("not a mapping")?;
    /// let mut entries = mapping.entries();
    ///
    /// let (plain, _) = entries.next().context("missing plain")?;
    /// assert!(plain.as_value().is_none());
    ///
    /// let (anchored, _) = entries.next().context("missing anchored")?;
    /// let key = anchored.as_value().context("missing key value")?;
    /// assert_eq!(key.anchor(), Some("a".into()));
    /// assert_eq!(key.as_str(), Some("anchored"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn as_value(&self) -> Option<Value<'a>> {
        Some(Value::new(self.data, self.item.key_node?))
    }
}

impl fmt::Display for Key<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_bstr().fmt(f)
    }
}

impl fmt::Debug for Key<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_bstr().fmt(f)
    }
}
