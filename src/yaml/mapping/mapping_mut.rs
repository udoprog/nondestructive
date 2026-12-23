use core::mem;

use alloc::vec::Vec;

use crate::yaml::data::{Data, Id, StringId};
use crate::yaml::raw::{self, new_bool, new_string, Raw};
use crate::yaml::{Block, Mapping, Null, Separator, StringKind, ValueMut};

/// Mutator for a mapping.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::yaml;
///
/// let mut doc = yaml::from_slice(
///     r#"
///     number1: 10
///     number2: 20
///     mapping:
///         inner: 400
///     string3: "I am a quoted string!"
///     "#
/// )?;
///
/// let mut root = doc.as_mut().into_mapping_mut().context("missing root mapping")?;
///
/// assert_eq!(root.as_ref().get("number1").and_then(|v| v.as_u32()), Some(10));
/// assert_eq!(root.as_ref().get("number2").and_then(|v| v.as_u32()), Some(20));
/// assert_eq!(root.as_ref().get("string3").and_then(|v| v.as_str()), Some("I am a quoted string!"));
///
/// let mapping = root.get_mut("mapping").and_then(|v| v.into_mapping_mut()).context("missing inner mapping")?;
/// assert_eq!(mapping.as_ref().get("inner").and_then(|v| v.as_u32()), Some(400));
///
/// root.get_mut("number2").context("missing number2")?.set_u32(30);
///
/// assert_eq!(
///     doc.to_string(),
///     r#"
///     number1: 10
///     number2: 30
///     mapping:
///         inner: 400
///     string3: "I am a quoted string!"
///     "#
/// );
/// # Ok::<_, anyhow::Error>(())
/// ```
pub struct MappingMut<'a> {
    data: &'a mut Data,
    pub(crate) id: Id,
}

macro_rules! insert_float {
    ($name:ident, $at:ident, $ty:ty, $string:literal, $lit:literal, $hint:ident) => {
        #[doc = concat!("Insert the value as a ", $string, ".")]
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::yaml;
        ///
        /// let mut doc = yaml::from_slice(
        ///     r"
        ///     number1: 10
        ///     "
        /// )?;
        ///
        /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
        #[doc = concat!("value.", stringify!($name), "(\"number2\", ", stringify!($lit), ");")]
        ///
        /// assert_eq!(
        ///     doc.to_string(),
        ///     r"
        ///     number1: 10
        #[doc = concat!("    number2: ", stringify!($lit))]
        ///     "
        /// );
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $name<K>(&mut self, key: K, value: $ty)
        where
            K: AsRef<[u8]>,
        {
            let mut buffer = ryu::Buffer::new();
            let number = self
                .data
                .insert_str(crate::yaml::value_mut::format_float(&mut buffer, value));
            let value = Raw::Number(raw::Number::new(number, crate::yaml::serde_hint::$hint));
            self.inner_insert(key.as_ref(), Separator::Auto, value);
        }

        #[doc = concat!("Insert the value as a ", $string, " at `index`, shifting later items.")]
        ///
        /// If `key` is already present in the mapping, its value is replaced in
        /// place.
        ///
        /// An `index` past the end of the mapping appends the value instead.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::yaml;
        ///
        /// let mut doc = yaml::from_slice(
        ///     r"
        ///     number1: 10
        ///     number3: 30
        ///     "
        /// )?;
        ///
        /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
        #[doc = concat!("value.", stringify!($at), "(1, \"number2\", ", stringify!($lit), ");")]
        ///
        /// assert_eq!(
        ///     doc.to_string(),
        ///     r"
        ///     number1: 10
        #[doc = concat!("    number2: ", stringify!($lit))]
        ///     number3: 30
        ///     "
        /// );
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $at<K>(&mut self, index: usize, key: K, value: $ty)
        where
            K: AsRef<[u8]>,
        {
            let mut buffer = ryu::Buffer::new();
            let number = self
                .data
                .insert_str(crate::yaml::value_mut::format_float(&mut buffer, value));
            let value = Raw::Number(raw::Number::new(number, crate::yaml::serde_hint::$hint));
            self.inner_insert_at(index, key.as_ref(), Separator::Auto, value);
        }
    };
}

macro_rules! insert_number {
    ($name:ident, $at:ident, $ty:ty, $string:literal, $lit:literal, $hint:ident) => {
        #[doc = concat!("Insert the value as a ", $string, ".")]
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::yaml;
        ///
        /// let mut doc = yaml::from_slice(
        ///     r"
        ///     number1: 10
        ///     "
        /// )?;
        ///
        /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
        ///
        #[doc = concat!("value.", stringify!($name), "(\"number2\", ", stringify!($lit), ");")]
        ///
        /// assert_eq!(
        ///     doc.to_string(),
        ///     r"
        ///     number1: 10
        #[doc = concat!("    number2: ", stringify!($lit))]
        ///     "
        /// );
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $name<K>(&mut self, key: K, value: $ty)
        where
            K: AsRef<[u8]>,
        {
            let mut buffer = itoa::Buffer::new();
            let number = self.data.insert_str(buffer.format(value));
            let value = Raw::Number(raw::Number::new(number, crate::yaml::serde_hint::$hint));
            self.inner_insert(key.as_ref(), Separator::Auto, value);
        }

        #[doc = concat!("Insert the value as a ", $string, " at `index`, shifting later items.")]
        ///
        /// If `key` is already present in the mapping, its value is replaced in
        /// place.
        ///
        /// An `index` past the end of the mapping appends the value instead.
        ///
        /// # Examples
        ///
        /// ```
        /// use anyhow::Context;
        /// use nondestructive::yaml;
        ///
        /// let mut doc = yaml::from_slice(
        ///     r"
        ///     number1: 10
        ///     number3: 30
        ///     "
        /// )?;
        ///
        /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
        ///
        #[doc = concat!("value.", stringify!($at), "(1, \"number2\", ", stringify!($lit), ");")]
        ///
        /// assert_eq!(
        ///     doc.to_string(),
        ///     r"
        ///     number1: 10
        #[doc = concat!("    number2: ", stringify!($lit))]
        ///     number3: 30
        ///     "
        /// );
        /// # Ok::<_, anyhow::Error>(())
        /// ```
        pub fn $at<K>(&mut self, index: usize, key: K, value: $ty)
        where
            K: AsRef<[u8]>,
        {
            let mut buffer = itoa::Buffer::new();
            let number = self.data.insert_str(buffer.format(value));
            let value = Raw::Number(raw::Number::new(number, crate::yaml::serde_hint::$hint));
            self.inner_insert_at(index, key.as_ref(), Separator::Auto, value);
        }
    };
}

impl<'a> MappingMut<'a> {
    pub(crate) fn new(data: &'a mut Data, id: Id) -> Self {
        Self { data, id }
    }

    /// Drop the trailing `,` once there is no item for it to follow.
    fn reset_trailing(&mut self) {
        let Some(mapping) = self.data.mapping_mut(self.id) else {
            return;
        };

        if let raw::MappingKind::Inline { trailing, .. } = &mut mapping.kind {
            *trailing &= !mapping.items.is_empty();
        }
    }

    /// The prefix of an item on a line of its own.
    fn make_prefix(&mut self) -> StringId {
        let mut out = Vec::new();
        let indent = self.data.mapping(self.id).indent;
        self.data.push_line(&mut out, indent);
        self.data.insert_str(out)
    }

    /// Insert a value into the mapping.
    fn inner_insert(&mut self, key: &[u8], separator: Separator<'_>, value: Raw) -> Id {
        if !self.data.contains(self.id) {
            return self.id;
        }

        let key = self.data.insert_str(key);

        if let Some(id) = self
            .data
            .mapping(self.id)
            .items
            .iter()
            .map(|id| self.data.mapping_item(*id))
            .find(|item| item.key.id == key)
            .map(|item| item.value)
        {
            self.data.set_value(id, value);
            return id;
        }

        let flow = self.data.is_flow(self.id);
        let kind = raw::key_kind(self.data.str(key), flow);
        let key = raw::String::new(kind, key, key);

        let mapping = self.data.mapping(self.id);

        let flow_suffix = match mapping.kind {
            raw::MappingKind::Inline { suffix, .. } => Some(suffix),
            raw::MappingKind::Pair => Some(self.data.insert_str("")),
            raw::MappingKind::Mapping => None,
        };

        let mapping = self.data.mapping(self.id);

        let item_prefix = if let Some(suffix) = flow_suffix {
            let (first, last) = (
                mapping.items.first().copied(),
                mapping.items.last().copied(),
            );

            if let Some(last) = last {
                self.data.before_separator(last);
            }

            self.data.flow_item_prefix(first, last, suffix)
        } else {
            let (last, indent) = (mapping.items.last().copied(), mapping.indent);
            self.data.append_prefix(last, indent)
        };

        let item_id = self
            .data
            .insert(Raw::Null(raw::Null::Empty), item_prefix, Some(self.id));

        let value_prefix = match separator {
            Separator::Auto => self.data.insert_str(" "),
            Separator::Custom(separator) => self.data.insert_str(separator),
        };

        let value = if flow {
            self.data.flow_value(value)
        } else {
            value
        };

        let value = self.data.insert(value, value_prefix, Some(item_id));

        let separator_prefix = self.data.insert_str("");
        self.data.replace(
            item_id,
            Raw::MappingItem(raw::MappingItem {
                key,
                value,
                separator_prefix,
                key_only: false,
                key_node: None,
            }),
        );

        if let Some(mapping) = self.data.mapping_mut(self.id) {
            mapping.items.push(item_id);
        }

        value
    }

    /// Insert a value at `index`, keeping the formatting of the surrounding
    /// items.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place. Otherwise, the new item copies the line break and indentation
    /// (block) or the separators (flow) of its neighbours, while comments stay
    /// with the item they precede.
    fn inner_insert_at(
        &mut self,
        index: usize,
        key: &[u8],
        separator: Separator<'_>,
        value: Raw,
    ) -> Id {
        if !self.data.contains(self.id) {
            return self.id;
        }

        // An index at or past the end appends.
        let Some(at) = self.data.mapping(self.id).items.get(index).copied() else {
            return self.inner_insert(key, separator, value);
        };

        let key = self.data.insert_str(key);

        if let Some(id) = self
            .data
            .mapping(self.id)
            .items
            .iter()
            .map(|id| self.data.mapping_item(*id))
            .find(|item| item.key.id == key)
            .map(|item| item.value)
        {
            self.data.set_value(id, value);
            return id;
        }

        let flow = self.data.is_flow(self.id);
        let kind = raw::key_kind(self.data.str(key), flow);
        let key = raw::String::new(kind, key, key);

        let mapping = self.data.mapping(self.id);
        let before = index
            .checked_sub(1)
            .and_then(|i| mapping.items.get(i).copied());
        let after = mapping.items.get(1).copied();
        let kind = mapping.kind.clone();
        let at_prefix = self.data.layout(at).prefix;

        let (item_prefix, separator_prefix) = match kind {
            raw::MappingKind::Mapping => {
                let item_prefix = if let Some(before) = before {
                    match self.data.split_item_prefix(before, at) {
                        Some(prefix) => prefix,
                        None => self.make_prefix(),
                    }
                } else {
                    let line =
                        after.and_then(|n| self.data.line_prefix(self.data.layout(n).prefix));

                    let line = match line {
                        Some(line) => line,
                        None => self.make_prefix(),
                    };

                    self.data.set_prefix(at, line);
                    at_prefix
                };

                (item_prefix, self.data.insert_str(""))
            }
            raw::MappingKind::Pair => {
                // The pair gets braces, so its text no longer ends where the
                // value of its item does.
                self.data.before_separator(at);
                let suffix = self.data.insert_str("");
                self.flow_insert_prefixes(at, before, after, false, suffix)
            }
            raw::MappingKind::Inline { trailing, suffix } => {
                self.flow_insert_prefixes(at, before, after, trailing, suffix)
            }
        };

        let value_prefix = match separator {
            Separator::Auto => self.data.insert_str(" "),
            Separator::Custom(separator) => self.data.insert_str(separator),
        };

        let item_id = self
            .data
            .insert(Raw::Null(raw::Null::Empty), item_prefix, Some(self.id));
        let value = if flow {
            self.data.flow_value(value)
        } else {
            value
        };

        let value = self.data.insert(value, value_prefix, Some(item_id));

        self.data.replace(
            item_id,
            Raw::MappingItem(raw::MappingItem {
                key,
                value,
                separator_prefix,
                key_only: false,
                key_node: None,
            }),
        );

        if let Some(mapping) = self.data.mapping_mut(self.id) {
            mapping
                .items
                .insert(index.min(mapping.items.len()), item_id);
        }

        value
    }

    /// The item and separator prefixes of an item inserted before `at` in a
    /// flow mapping.
    fn flow_insert_prefixes(
        &mut self,
        at: Id,
        before: Option<Id>,
        after: Option<Id>,
        trailing: bool,
        suffix: StringId,
    ) -> (StringId, StringId) {
        let at_prefix = self.data.layout(at).prefix;

        // An item followed by a `,` whose separator the new item copies.
        let followed = match before {
            Some(before) => Some(before),
            None if after.is_some() || trailing => Some(at),
            None => None,
        };

        let item_prefix = if let Some(before) = before {
            let prefix = self.data.split_item_prefix(before, at);
            prefix.unwrap_or(at_prefix)
        } else {
            let prefix = self
                .data
                .flow_item_prefix(Some(at), after.or(Some(at)), suffix);
            self.data.set_prefix(at, prefix);
            at_prefix
        };

        let separator_prefix = followed
            .map(|id| self.data.mapping_item(id).separator_prefix)
            .filter(|&id| self.data.str(id).iter().all(|&b| matches!(b, b' ' | b'\t')));

        let separator_prefix = match separator_prefix {
            Some(separator_prefix) => separator_prefix,
            None => self.data.insert_str(""),
        };

        (item_prefix, separator_prefix)
    }

    /// Coerce a mutable mapping as an immutable [Mapping].
    ///
    /// This is useful to be able to directly use methods only available on
    /// [Mapping].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let mut root = doc.as_mut();
    /// let root = root.as_mapping_mut().context("missing root mapping")?;
    /// let root = root.as_ref();
    ///
    /// assert_eq!(root.get("number1").and_then(|v| v.as_u32()), Some(10));
    /// assert_eq!(root.get("number2").and_then(|v| v.as_u32()), Some(20));
    /// assert_eq!(root.get("string3").and_then(|v| v.as_str()), Some("I am a quoted string!"));
    ///
    /// let mapping = root.get("mapping").and_then(|v| v.as_mapping()).context("missing inner mapping")?;
    /// assert_eq!(mapping.get("inner").and_then(|v| v.as_u32()), Some(400));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Mapping<'_> {
        Mapping::new(self.data, self.id)
    }

    /// Coerce a mutable mapping into an immutable [Mapping] with the lifetime
    /// of the current reference.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let mut root = doc.as_mut();
    /// let root = root.as_mapping_mut().map(|m| m.into_ref()).context("missing root mapping")?;
    ///
    /// assert_eq!(root.get("number1").and_then(|v| v.as_u32()), Some(10));
    /// assert_eq!(root.get("number2").and_then(|v| v.as_u32()), Some(20));
    /// assert_eq!(root.get("string3").and_then(|v| v.as_str()), Some("I am a quoted string!"));
    ///
    /// let mapping = root.get("mapping").and_then(|v| v.as_mapping()).context("missing inner mapping")?;
    /// assert_eq!(mapping.get("inner").and_then(|v| v.as_u32()), Some(400));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn into_ref(self) -> Mapping<'a> {
        Mapping::new(self.data, self.id)
    }

    /// Get a value mutably from the mapping.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing root mapping")?;
    /// root.get_mut("number2").context("missing number2")?.set_u32(30);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r#"
    ///     number1: 10
    ///     number2: 30
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn get_mut<K>(&mut self, key: K) -> Option<ValueMut<'_>>
    where
        K: AsRef<[u8]>,
    {
        let key = key.as_ref();

        for item in &self.data.mapping(self.id).items {
            let item = self.data.mapping_item(*item);

            if self.data.str(item.key.id) == key {
                return Some(ValueMut::new(self.data, item.value));
            }
        }

        None
    }

    /// Get a value mutably from the mutable mapping with the lifetime of the
    /// current reference.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let mut root = doc.as_mut();
    /// let mut value = root.as_mapping_mut().and_then(|v| v.get_into_mut("number2")).context("missing value")?;
    /// value.set_u32(30);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r#"
    ///     number1: 10
    ///     number2: 30
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn get_into_mut<K>(self, key: K) -> Option<ValueMut<'a>>
    where
        K: AsRef<[u8]>,
    {
        let key = key.as_ref();

        for item in &self.data.mapping(self.id).items {
            let item = self.data.mapping_item(*item);

            if self.data.str(item.key.id) == key {
                return Some(ValueMut::new(self.data, item.value));
            }
        }

        None
    }

    /// Test if the mapping contains the given key.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice("{one: 1}")?;
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing root mapping")?;
    /// assert!(!root.contains_key("two"));
    ///
    /// root.insert_u32("two", 2);
    /// assert!(root.contains_key("one"));
    /// assert!(root.contains_key("two"));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn contains_key<K>(&self, key: K) -> bool
    where
        K: AsRef<[u8]>,
    {
        self.as_ref().contains_key(key)
    }

    /// Remove the given value from the mapping, returning a boolean indicating if
    /// it existed in the mapping or not.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let mut root = doc.as_mut();
    /// let mut root = root.as_mapping_mut().context("missing root mapping")?;
    ///
    /// assert!(!root.remove("no such key"));
    /// assert!(root.remove("mapping"));
    /// assert!(!root.remove("mapping"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     string3: "I am a quoted string!"
    ///     "#
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn remove<K>(&mut self, key: K) -> bool
    where
        K: AsRef<[u8]>,
    {
        let key = key.as_ref();

        let mut index = None;

        for (i, item) in self.data.mapping(self.id).items.iter().enumerate() {
            let item = self.data.mapping_item(*item);

            if self.data.str(item.key.id) == key {
                index = Some(i);
                break;
            }
        }

        let Some(index) = index else {
            return false;
        };

        let mapping = self.data.mapping(self.id);
        let before = index.checked_sub(1);
        let before = before.and_then(|n| mapping.items.get(n).copied());
        let after = mapping.items.get(index.saturating_add(1)).copied();

        let Some(&item) = mapping.items.get(index) else {
            return false;
        };

        if !mapping.is_flow() {
            self.data.remove_gaps(item, before, after);
        } else if let (None, Some(after)) = (before, after) {
            self.data.take_first_prefix(item, after);
        }

        if let Some(mapping) = self.data.mapping_mut(self.id) {
            mapping.items.retain(|&id| id != item);
        }

        self.data.drop(item);
        self.reset_trailing();
        self.data.settle_root(self.id);
        true
    }

    /// Clear all the elements in a mapping.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r#"
    ///     number1: 10
    ///     number2: 20
    ///     mapping:
    ///         inner: 400
    ///     string3: "I am a quoted string!"
    ///     "#
    /// )?;
    ///
    /// let mut root = doc.as_mut();
    /// let mut root = root.as_mapping_mut().context("missing root mapping")?;
    ///
    /// root.clear();
    ///
    /// assert_eq!(doc.to_string(), "\n    \n    ");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn clear(&mut self) {
        self.data.clear_rest(self.id);
        let items = self
            .data
            .mapping_mut(self.id)
            .map(|raw| mem::take(&mut raw.items));

        for item in items.unwrap_or_default() {
            self.data.drop(item);
        }

        self.reset_trailing();
        self.data.settle_root(self.id);
    }

    /// Insert a new null value and return a [`ValueMut`] to the newly inserted
    /// value.
    ///
    /// This allows for setting a custom [`Separator`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     one: 1
    ///     two: 2
    ///     ",
    /// )?;
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing root mapping")?;
    /// root.insert("three", yaml::Separator::Custom("   ")).set_u32(3);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     one: 1
    ///     two: 2
    ///     three:   3
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert<K>(&mut self, key: K, separator: Separator<'_>) -> ValueMut<'_>
    where
        K: AsRef<[u8]>,
    {
        let value = self.inner_insert(key.as_ref(), separator, Raw::Null(raw::Null::Empty));
        ValueMut::new(self.data, value)
    }

    /// Insert a new null value at `index`, shifting later items, and return a
    /// [`ValueMut`] to the newly inserted value.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// This allows for setting a custom [`Separator`].
    ///
    /// An `index` past the end of the mapping appends the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     one: 1
    ///     three: 3
    ///     ",
    /// )?;
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing root mapping")?;
    /// root.insert_at(1, "two", yaml::Separator::Custom("   ")).set_u32(2);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     one: 1
    ///     two:   2
    ///     three: 3
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_at<K>(&mut self, index: usize, key: K, separator: Separator<'_>) -> ValueMut<'_>
    where
        K: AsRef<[u8]>,
    {
        let value =
            self.inner_insert_at(index, key.as_ref(), separator, Raw::Null(raw::Null::Empty));
        ValueMut::new(self.data, value)
    }

    /// Insert a string.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     "
    /// )?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_string("string2", "hello");
    ///
    /// assert_eq! (
    ///     doc.to_string(),
    ///     r"
    ///     number1: 10
    ///     string2: hello
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string<K, S>(&mut self, key: K, string: S)
    where
        K: AsRef<[u8]>,
        S: AsRef<str>,
    {
        let flow = self.data.is_flow(self.id);
        let string = new_string(self.data, string, flow);
        self.inner_insert(key.as_ref(), Separator::Auto, string);
    }

    /// Insert a string at `index`, shifting later items.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// An `index` past the end of the mapping appends the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     number3: 30
    ///     "
    /// )?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_string_at(1, "string2", "hello");
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     number1: 10
    ///     string2: hello
    ///     number3: 30
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string_at<K, S>(&mut self, index: usize, key: K, string: S)
    where
        K: AsRef<[u8]>,
        S: AsRef<str>,
    {
        let flow = self.data.is_flow(self.id);
        let string = new_string(self.data, string, flow);
        self.inner_insert_at(index, key.as_ref(), Separator::Auto, string);
    }

    /// Insert a string with a custom [`StringKind`].
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     "
    /// )?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_string_with("string2", "hello", yaml::StringKind::Double);
    /// value.insert_string_with("string3", "it's", yaml::StringKind::Single);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r#"
    ///     number1: 10
    ///     string2: "hello"
    ///     string3: 'it''s'
    ///     "#
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string_with<K, S>(&mut self, key: K, string: S, kind: StringKind)
    where
        K: AsRef<[u8]>,
        S: AsRef<str>,
    {
        let string = raw::new_string_with(self.data, string, kind);
        self.inner_insert(key.as_ref(), Separator::Auto, string);
    }

    /// Insert a string with a custom [`StringKind`] at `index`, shifting later
    /// items.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// An `index` past the end of the mapping appends the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice("{a: 1, c: 3}")?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_string_with_at(1, "b", "two", yaml::StringKind::Single);
    ///
    /// assert_eq!(doc.to_string(), "{a: 1, b: 'two', c: 3}");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_string_with_at<K, S>(&mut self, index: usize, key: K, string: S, kind: StringKind)
    where
        K: AsRef<[u8]>,
        S: AsRef<str>,
    {
        let string = raw::new_string_with(self.data, string, kind);
        self.inner_insert_at(index, key.as_ref(), Separator::Auto, string);
    }

    /// Insert a value as a literal or folded block.
    ///
    /// This takes an iterator, which will be used to construct the block. The
    /// underlying value type produced is in fact a string, and can be read
    /// through methods such as [`Value::as_str`][crate::yaml::Value::as_str].
    ///
    /// Each item is one line of the block, and an item containing line breaks
    /// becomes several lines. The value is what a YAML parser reads from the
    /// written block: folded lines are joined by spaces, and trailing empty
    /// lines are dropped unless the block uses
    /// [`Chomp::Keep`][crate::yaml::Chomp::Keep]. If the first non-empty line
    /// starts with whitespace, an indentation indicator such as `|2` is written
    /// so that the whitespace stays part of the value.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     string
    ///     "
    /// )?;
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.clear();
    /// mapping.insert_block("key", ["foo", "bar", "baz"], yaml::Block::Literal(yaml::Chomp::Clip));
    /// assert_eq!(mapping.as_ref().get("key").and_then(|v| v.as_str()), Some("foo\nbar\nbaz\n"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     key: |
    ///       foo
    ///       bar
    ///       baz
    ///     "
    /// );
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.clear();
    /// mapping.insert_block("key", ["foo", "bar", "baz"], yaml::Block::Literal(yaml::Chomp::Keep));
    /// assert_eq!(mapping.as_ref().get("key").and_then(|v| v.as_str()), Some("foo\nbar\nbaz\n"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     key: |+
    ///       foo
    ///       bar
    ///       baz
    ///     "
    /// );
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.clear();
    /// mapping.insert_block("key", ["foo", "bar", "baz"], yaml::Block::Literal(yaml::Chomp::Strip));
    /// assert_eq!(mapping.as_ref().get("key").and_then(|v| v.as_str()), Some("foo\nbar\nbaz"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     key: |-
    ///       foo
    ///       bar
    ///       baz
    ///     "
    /// );
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.clear();
    /// mapping.insert_block("key", ["foo", "bar", "baz"], yaml::Block::Folded(yaml::Chomp::Clip));
    /// assert_eq!(mapping.as_ref().get("key").and_then(|v| v.as_str()), Some("foo bar baz\n"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     key: >
    ///       foo
    ///       bar
    ///       baz
    ///     "
    /// );
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.clear();
    /// mapping.insert_block("key", ["foo", "bar", "baz"], yaml::Block::Folded(yaml::Chomp::Keep));
    /// assert_eq!(mapping.as_ref().get("key").and_then(|v| v.as_str()), Some("foo bar baz\n"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     key: >+
    ///       foo
    ///       bar
    ///       baz
    ///     "
    /// );
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.clear();
    /// mapping.insert_block("key", ["foo", "bar", "baz"], yaml::Block::Folded(yaml::Chomp::Strip));
    /// assert_eq!(mapping.as_ref().get("key").and_then(|v| v.as_str()), Some("foo bar baz"));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     key: >-
    ///       foo
    ///       bar
    ///       baz
    ///     "
    /// );
    ///
    /// let mut doc = yaml::from_slice("key: value\n")?;
    /// let mut mapping = doc.as_mut().into_mapping_mut().context("missing mapping")?;
    /// mapping.insert_block("block", ["  indented\nnext", ""], yaml::Block::Literal(yaml::Chomp::Clip));
    /// assert_eq!(mapping.as_ref().get("block").and_then(|v| v.as_str()), Some("  indented\nnext\n"));
    /// assert_eq!(doc.to_string(), "key: value\nblock: |2\n    indented\n  next\n\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_block<K, I>(&mut self, key: K, iter: I, block: Block)
    where
        K: AsRef<[u8]>,
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let value = raw::new_block(self.data, self.id, iter, block);
        let id = self.inner_insert(key.as_ref(), Separator::Auto, value);
        raw::settle_block(self.data, id);
    }

    /// Insert a value as a literal or folded block at `index`, shifting later
    /// items.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// See [`MappingMut::insert_block`] for details on how the block is
    /// constructed.
    ///
    /// An `index` past the end of the mapping appends the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice("first: 1\nthird: 3\n")?;
    /// let mut mapping = doc.as_mut().into_mapping_mut().context("missing mapping")?;
    /// mapping.insert_block_at(1, "second", ["foo", "bar"], yaml::Block::Literal(yaml::Chomp::Clip));
    /// assert_eq!(doc.to_string(), "first: 1\nsecond: |\n  foo\n  bar\nthird: 3\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_block_at<K, I>(&mut self, index: usize, key: K, iter: I, block: Block)
    where
        K: AsRef<[u8]>,
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let value = raw::new_block(self.data, self.id, iter, block);
        let id = self.inner_insert_at(index, key.as_ref(), Separator::Auto, value);
        raw::settle_block(self.data, id);
    }

    /// Insert a bool.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     "
    /// )?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_bool("bool2", true);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     number1: 10
    ///     bool2: true
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_bool<K>(&mut self, key: K, value: bool)
    where
        K: AsRef<[u8]>,
    {
        let value = new_bool(self.data, value);
        self.inner_insert(key.as_ref(), Separator::Auto, value);
    }

    /// Insert a bool at `index`, shifting later items.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// An `index` past the end of the mapping appends the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     number3: 30
    ///     "
    /// )?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_bool_at(1, "bool2", true);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     number1: 10
    ///     bool2: true
    ///     number3: 30
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_bool_at<K>(&mut self, index: usize, key: K, value: bool)
    where
        K: AsRef<[u8]>,
    {
        let value = new_bool(self.data, value);
        self.inner_insert_at(index, key.as_ref(), Separator::Auto, value);
    }

    /// Insert a null value of the given kind.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     number1: 10
    ///     "
    /// )?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_null("keyword", yaml::Null::Keyword);
    /// value.insert_null("tilde", yaml::Null::Tilde);
    ///
    /// assert!(value.as_ref().get("tilde").is_some_and(|v| v.is_null()));
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     number1: 10
    ///     keyword: null
    ///     tilde: ~
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_null<K>(&mut self, key: K, kind: Null)
    where
        K: AsRef<[u8]>,
    {
        let value = raw::new_null(self.data, kind);
        self.inner_insert(key.as_ref(), Separator::Auto, value);
    }

    /// Insert a null value of the given kind at `index`, shifting later items.
    ///
    /// If `key` is already present in the mapping, its value is replaced in
    /// place.
    ///
    /// An `index` past the end of the mapping appends the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice("{a: 1, c: 3}")?;
    ///
    /// let mut value = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    /// value.insert_null_at(1, "b", yaml::Null::Keyword);
    ///
    /// assert_eq!(doc.to_string(), "{a: 1, b: null, c: 3}");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn insert_null_at<K>(&mut self, index: usize, key: K, kind: Null)
    where
        K: AsRef<[u8]>,
    {
        let value = raw::new_null(self.data, kind);
        self.inner_insert_at(index, key.as_ref(), Separator::Auto, value);
    }

    insert_float!(insert_f32, insert_f32_at, f32, "32-bit float", 10.42, F32);
    insert_float!(insert_f64, insert_f64_at, f64, "64-bit float", 10.42, F64);
    insert_number!(
        insert_u8,
        insert_u8_at,
        u8,
        "8-bit unsigned integer",
        42,
        U8
    );
    insert_number!(insert_i8, insert_i8_at, i8, "8-bit signed integer", -42, I8);
    insert_number!(
        insert_u16,
        insert_u16_at,
        u16,
        "16-bit unsigned integer",
        42,
        U16
    );
    insert_number!(
        insert_i16,
        insert_i16_at,
        i16,
        "16-bit signed integer",
        -42,
        I16
    );
    insert_number!(
        insert_u32,
        insert_u32_at,
        u32,
        "32-bit unsigned integer",
        42,
        U32
    );
    insert_number!(
        insert_i32,
        insert_i32_at,
        i32,
        "32-bit signed integer",
        -42,
        I32
    );
    insert_number!(
        insert_u64,
        insert_u64_at,
        u64,
        "64-bit unsigned integer",
        42,
        U64
    );
    insert_number!(
        insert_i64,
        insert_i64_at,
        i64,
        "64-bit signed integer",
        -42,
        I64
    );
    insert_number!(
        insert_u128,
        insert_u128_at,
        u128,
        "128-bit unsigned integer",
        42,
        U128
    );
    insert_number!(
        insert_i128,
        insert_i128_at,
        i128,
        "128-bit signed integer",
        -42,
        I128
    );
}

/// Formats the same as the immutable view of the mapping.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::yaml;
///
/// let mut doc = yaml::from_slice("{one: 1}")?;
/// let mut root = doc.as_mut();
/// let root = root.as_mapping_mut().context("missing root mapping")?;
/// assert_eq!(format!("{root:?}"), "{\"one\": Value( 1)}");
/// # Ok::<_, anyhow::Error>(())
/// ```
impl core::fmt::Debug for MappingMut<'_> {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(&self.as_ref(), f)
    }
}
