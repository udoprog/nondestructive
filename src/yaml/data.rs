use core::fmt;
use core::hash::Hash;
use core::mem;
use core::num::NonZeroUsize;

use alloc::boxed::Box;
use alloc::vec::Vec;

use std::collections::hash_map::{self, HashMap};

use bstr::BStr;
#[cfg(feature = "serde-edits")]
use serde::{Deserialize, Serialize};
use twox_hash::XxHash3_128;

use crate::yaml::raw;

/// The unique hash of a string.
///
/// Serializes as a lowercase hex string in human-readable formats, so that it
/// can be used as a map key in formats like JSON, and as bytes otherwise.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub(crate) struct StringId([u8; 16]);

#[cfg(feature = "serde-edits")]
impl Serialize for StringId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if serializer.is_human_readable() {
            serializer.collect_str(&Hex(&self.0))
        } else {
            serializer.serialize_bytes(&self.0)
        }
    }
}

#[cfg(feature = "serde-edits")]
impl<'de> Deserialize<'de> for StringId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{Error, SeqAccess, Unexpected, Visitor};

        struct StringIdVisitor;

        impl<'de> Visitor<'de> for StringIdVisitor {
            type Value = StringId;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string id as 32 hex digits or 16 bytes")
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: Error,
            {
                fn digit(b: u8) -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                }

                let invalid = || E::invalid_value(Unexpected::Str(v), &self);

                if v.len() != 32 {
                    return Err(invalid());
                }

                let mut out = [0u8; 16];

                for (o, pair) in out.iter_mut().zip(v.as_bytes().chunks_exact(2)) {
                    let &[hi, lo] = pair else {
                        return Err(invalid());
                    };

                    let (Some(hi), Some(lo)) = (digit(hi), digit(lo)) else {
                        return Err(invalid());
                    };

                    *o = (hi << 4) | lo;
                }

                Ok(StringId(out))
            }

            fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
            where
                E: Error,
            {
                match <[u8; 16]>::try_from(v) {
                    Ok(bytes) => Ok(StringId(bytes)),
                    Err(..) => Err(E::invalid_length(v.len(), &self)),
                }
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = [0u8; 16];

                for (n, o) in out.iter_mut().enumerate() {
                    *o = seq
                        .next_element()?
                        .ok_or_else(|| A::Error::invalid_length(n, &self))?;
                }

                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(A::Error::invalid_length(17, &self));
                }

                Ok(StringId(out))
            }
        }

        if deserializer.is_human_readable() {
            deserializer.deserialize_str(StringIdVisitor)
        } else {
            deserializer.deserialize_bytes(StringIdVisitor)
        }
    }
}

#[cfg(feature = "musli02")]
impl<M> musli_core02::Encode<M> for StringId {
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: musli_core02::Encoder<Mode = M>,
    {
        encoder.encode_array(&self.0)
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

#[cfg(feature = "musli02")]
impl<'de, M, A> musli_core02::Decode<'de, M, A> for StringId
where
    A: musli_core02::Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: musli_core02::Decoder<'de, Mode = M, Allocator = A>,
    {
        Ok(StringId(decoder.decode_array()?))
    }
}

impl fmt::Display for StringId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", Hex(&self.0))
    }
}

impl fmt::Debug for StringId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("StringId").field(&Hex(&self.0)).finish()
    }
}

struct Hex<'a>(&'a [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }

        Ok(())
    }
}

impl fmt::Debug for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// An opaque identifier for a value inside of a [`Document`].
///
/// Is constructed through [`Value::id`], [`Mapping::id`], or [`Sequence::id`] and can
/// be converted into a [`Value`] again through [`Document::value`] or
/// [`Document::value_mut`].
///
/// [`Value::id`]: crate::yaml::Value::id
/// [`Mapping::id`]: crate::yaml::Mapping::id
/// [`Sequence::id`]: crate::yaml::Sequence::id
/// [`Value`]: crate::yaml::Value
/// [`Document`]: crate::yaml::Document
/// [`Document::value`]: crate::yaml::Document::value
/// [`Document::value_mut`]: crate::yaml::Document::value_mut
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde-edits", serde(transparent))]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Encode, musli_core02::Decode),
    musli(crate = musli_core02, transparent)
)]
#[repr(transparent)]
pub struct Id(NonZeroUsize);

impl Id {
    /// An identifier which no value has.
    const MISSING: Self = Self(NonZeroUsize::MAX);

    #[inline]
    fn get(self) -> usize {
        self.0.get().wrapping_sub(1)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}", self.get())
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Encode, musli_core02::Decode),
    musli(crate = musli_core02)
)]
pub(crate) struct Entry {
    raw: raw::Raw,
    layout: raw::Layout,
}

/// Read in place of a value which does not exist.
static MISSING: Entry = Entry {
    raw: raw::Raw::Null(raw::Null::Empty),
    layout: raw::Layout {
        prefix: StringId([0; 16]),
        parent: None,
    },
};

static MISSING_SEQUENCE: raw::Sequence = raw::Sequence {
    indent: 0,
    kind: raw::SequenceKind::Mapping,
    items: Vec::new(),
};

static MISSING_MAPPING: raw::Mapping = raw::Mapping {
    indent: 0,
    kind: raw::MappingKind::Mapping,
    items: Vec::new(),
};

static MISSING_SEQUENCE_ITEM: raw::SequenceItem = raw::SequenceItem {
    value: Id::MISSING,
    separator_prefix: StringId([0; 16]),
};

static MISSING_MAPPING_ITEM: raw::MappingItem = raw::MappingItem {
    key: raw::String {
        kind: raw::RawStringKind::Bare,
        id: StringId([0; 16]),
        original: StringId([0; 16]),
    },
    value: Id::MISSING,
    separator_prefix: StringId([0; 16]),
    key_only: false,
    key_node: None,
};

/// The values of a document and the text they are written as.
///
/// An [`Id`] can be of a value which has been removed. Reading it gives an
/// empty null without a parent, and changing it does nothing.
#[derive(Clone, Default)]
#[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Encode, musli_core02::Decode),
    musli(crate = musli_core02)
)]
pub(crate) struct Data {
    #[cfg_attr(feature = "musli02", musli(with = musli02::strings))]
    strings: HashMap<StringId, Box<[u8]>>,
    #[cfg_attr(
        feature = "serde-edits",
        serde(deserialize_with = "deserialize_entries")
    )]
    #[cfg_attr(feature = "musli02", musli(with = musli02::entries))]
    slab: slab::Slab<Entry>,
    /// Whitespace and comments after the root value, empty if unset.
    suffix: Option<StringId>,
    /// The document starts with a byte order mark. It is kept apart from the
    /// prefix of the root value, since it is neither text nor indentation.
    #[cfg_attr(feature = "serde-edits", serde(default))]
    #[cfg_attr(feature = "musli02", musli(default))]
    pub(crate) bom: bool,
    /// The first line of the document ends in `\r\n`.
    #[cfg_attr(feature = "serde-edits", serde(default))]
    #[cfg_attr(feature = "musli02", musli(default))]
    pub(crate) crlf: bool,
}

impl Data {
    /// Get a string.
    #[inline]
    #[must_use]
    pub(crate) fn str(&self, id: StringId) -> &BStr {
        BStr::new(self.strings.get(&id).map_or(&[][..], |string| &**string))
    }

    /// Insert a string into the string cache.
    pub(crate) fn insert_str<B>(&mut self, string: B) -> StringId
    where
        B: AsRef<[u8]>,
    {
        let id = StringId(XxHash3_128::oneshot(string.as_ref()).to_le_bytes());

        if let hash_map::Entry::Vacant(e) = self.strings.entry(id) {
            e.insert(string.as_ref().into());
        }

        id
    }

    /// The text following the root value.
    #[inline]
    pub(crate) fn suffix(&self) -> &BStr {
        match self.suffix {
            Some(id) => self.str(id),
            None => BStr::new(""),
        }
    }

    /// Set the text following the root value.
    #[inline]
    pub(crate) fn set_suffix(&mut self, suffix: StringId) {
        self.suffix = Some(suffix);
    }

    #[inline]
    fn entry(&self, id: Id) -> &Entry {
        self.slab.get(id.get()).unwrap_or(&MISSING)
    }

    /// Test if the value `id` exists.
    #[inline]
    pub(crate) fn contains(&self, id: Id) -> bool {
        self.slab.contains(id.get())
    }

    /// Fit an identifier from outside of the document, which can be of
    /// something other than a value once its value has been removed.
    pub(crate) fn value_id(&self, id: Id) -> Id {
        match self.raw(id) {
            raw::Raw::MappingItem(..) | raw::Raw::SequenceItem(..) => Id::MISSING,
            _ => id,
        }
    }

    #[inline]
    pub(crate) fn layout(&self, id: Id) -> &raw::Layout {
        &self.entry(id).layout
    }

    #[inline]
    pub(crate) fn prefix(&self, id: Id) -> &BStr {
        self.str(self.layout(id).prefix)
    }

    /// Test whether `id` is a flow collection or nested inside one.
    pub(crate) fn is_flow(&self, id: Id) -> bool {
        let mut current = Some(id);

        while let Some(id) = current {
            let (raw, layout) = self.pair(id);

            match raw {
                raw::Raw::Mapping(raw::Mapping {
                    kind: raw::MappingKind::Inline { .. } | raw::MappingKind::Pair,
                    ..
                })
                | raw::Raw::Sequence(raw::Sequence {
                    kind: raw::SequenceKind::Inline { .. },
                    ..
                }) => return true,
                _ => current = layout.parent,
            }
        }

        false
    }

    #[inline]
    pub(crate) fn pair(&self, id: Id) -> (&raw::Raw, &raw::Layout) {
        let entry = self.entry(id);
        (&entry.raw, &entry.layout)
    }

    #[inline]
    pub(crate) fn raw(&self, id: Id) -> &raw::Raw {
        &self.entry(id).raw
    }

    #[inline]
    pub(crate) fn sequence(&self, id: Id) -> &raw::Sequence {
        match self.raw(id) {
            raw::Raw::Sequence(raw) => raw,
            _ => &MISSING_SEQUENCE,
        }
    }

    #[inline]
    pub(crate) fn sequence_mut(&mut self, id: Id) -> Option<&mut raw::Sequence> {
        match &mut self.slab.get_mut(id.get())?.raw {
            raw::Raw::Sequence(raw) => Some(raw),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn mapping(&self, id: Id) -> &raw::Mapping {
        match self.raw(id) {
            raw::Raw::Mapping(raw) => raw,
            _ => &MISSING_MAPPING,
        }
    }

    #[inline]
    pub(crate) fn mapping_mut(&mut self, id: Id) -> Option<&mut raw::Mapping> {
        match &mut self.slab.get_mut(id.get())?.raw {
            raw::Raw::Mapping(raw) => Some(raw),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn sequence_item(&self, id: Id) -> &raw::SequenceItem {
        match self.raw(id) {
            raw::Raw::SequenceItem(raw) => raw,
            _ => &MISSING_SEQUENCE_ITEM,
        }
    }

    #[inline]
    pub(crate) fn mapping_item(&self, id: Id) -> &raw::MappingItem {
        match self.raw(id) {
            raw::Raw::MappingItem(raw) => raw,
            _ => &MISSING_MAPPING_ITEM,
        }
    }

    /// Test if a string exists.
    #[cfg(any(feature = "serde-edits", feature = "musli02"))]
    pub(crate) fn has_str(&self, id: StringId) -> bool {
        self.strings.contains_key(&id)
    }

    /// Test if the string of the suffix exists.
    #[cfg(any(feature = "serde-edits", feature = "musli02"))]
    pub(crate) fn has_suffix(&self) -> bool {
        self.suffix.is_none_or(|id| self.has_str(id))
    }

    /// An upper bound for the length of a line in the document.
    #[cfg(any(feature = "serde-edits", feature = "musli02"))]
    pub(crate) fn text_len(&self) -> usize {
        let strings = self.strings.values().map(|string| string.len());

        // Equal prefixes are stored once.
        let entries = self
            .slab
            .iter()
            .map(|(_, entry)| self.str(entry.layout.prefix).len().saturating_add(8));

        strings.chain(entries).fold(0, usize::saturating_add)
    }

    /// Remove every value which is not in `ids`.
    #[cfg(any(feature = "serde-edits", feature = "musli02"))]
    pub(crate) fn retain(&mut self, ids: &std::collections::HashSet<Id>) {
        self.slab
            .retain(|index, _| ids.contains(&Id(NonZeroUsize::MIN.saturating_add(index))));
    }

    /// Insert a raw value and return its identifier.
    #[inline]
    pub(crate) fn insert(&mut self, raw: raw::Raw, prefix: StringId, parent: Option<Id>) -> Id {
        let index = self.slab.insert(Entry {
            raw,
            layout: raw::Layout { prefix, parent },
        });
        Id(NonZeroUsize::MIN.saturating_add(index))
    }

    /// Drop a value recursively.
    #[inline]
    pub(crate) fn drop(&mut self, id: Id) {
        let Some(value) = self.slab.try_remove(id.get()) else {
            return;
        };

        self.drop_kind(value.raw);
    }

    /// Drop a raw value recursively.
    #[inline]
    pub(crate) fn drop_kind(&mut self, raw: raw::Raw) {
        match raw {
            raw::Raw::Mapping(raw) => {
                for item in raw.items {
                    self.drop(item);
                }
            }
            raw::Raw::MappingItem(raw) => {
                self.drop(raw.value);

                if let Some(key) = raw.key_node {
                    self.drop(key);
                }
            }
            raw::Raw::Sequence(raw) => {
                for item in raw.items {
                    self.drop(item);
                }
            }
            raw::Raw::SequenceItem(raw) => {
                self.drop(raw.value);
            }
            _ => {}
        }
    }

    /// Replace a raw value.
    pub(crate) fn replace<T>(&mut self, id: Id, raw: T)
    where
        T: Into<raw::Raw>,
    {
        let Some(value) = self.slab.get_mut(id.get()) else {
            return;
        };

        let removed = mem::replace(&mut value.raw, raw.into());
        self.drop_kind(removed);
    }

    /// Set the prefix of a value.
    pub(crate) fn set_prefix(&mut self, id: Id, prefix: StringId) {
        if let Some(value) = self.slab.get_mut(id.get()) {
            value.layout.prefix = prefix;
        }
    }

    /// Set the parent of a value.
    pub(crate) fn set_parent(&mut self, id: Id, parent: Id) {
        if let Some(value) = self.slab.get_mut(id.get()) {
            value.layout.parent = Some(parent);
        }
    }
}

/// Collect decoded entries, or return `None` for an index so far beyond the
/// number of entries that making room for it would take too much memory.
#[cfg(any(feature = "serde-edits", feature = "musli02"))]
fn collect_entries<I>(entries: I) -> Option<slab::Slab<Entry>>
where
    I: ExactSizeIterator<Item = (usize, Entry)>,
{
    let max = entries
        .len()
        .saturating_mul(1 << 10)
        .saturating_add(1 << 20);

    entries
        .map(|(index, entry)| (index <= max).then_some((index, entry)))
        .collect()
}

#[cfg(feature = "serde-edits")]
fn deserialize_entries<'de, D>(deserializer: D) -> Result<slab::Slab<Entry>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let entries = HashMap::<usize, Entry>::deserialize(deserializer)?;
    collect_entries(entries.into_iter()).ok_or_else(|| serde::de::Error::custom(BAD_INDEX))
}

#[cfg(any(feature = "serde-edits", feature = "musli02"))]
const BAD_INDEX: &str = "damaged document: index of value out of range";

/// Field codecs for [`Data`] which musli-core has no impls for.
#[cfg(feature = "musli02")]
mod musli02 {
    /// Strings as a map from id to bytes, rather than to a sequence of `u8`.
    pub(super) mod strings {
        use alloc::boxed::Box;

        use std::collections::HashMap;

        use musli_core02::de::{DecodeBytes, EntryDecoder, MapDecoder};
        use musli_core02::en::{EntryEncoder, MapEncoder};
        use musli_core02::{Allocator, Decoder, Encoder};

        use crate::yaml::data::StringId;

        pub(crate) fn encode<E>(
            strings: &HashMap<StringId, Box<[u8]>>,
            encoder: E,
        ) -> Result<(), E::Error>
        where
            E: Encoder,
        {
            encoder.encode_map_fn(strings.len(), |map| {
                for (id, string) in strings {
                    map.encode_entry_fn(|entry| {
                        entry.encode_key()?.encode(id)?;
                        entry.encode_value()?.encode_bytes(string)?;
                        Ok(())
                    })?;
                }

                Ok(())
            })
        }

        pub(crate) fn decode<'de, D, A>(
            decoder: D,
        ) -> Result<HashMap<StringId, Box<[u8]>>, D::Error>
        where
            D: Decoder<'de, Allocator = A>,
            A: Allocator,
        {
            decoder.decode_map(|map| {
                let mut strings = HashMap::new();

                while let Some(mut entry) = map.decode_entry()? {
                    let id = entry.decode_key()?.decode()?;
                    let string = <Box<[u8]> as DecodeBytes<'de, D::Mode, A>>::decode_bytes(
                        entry.decode_value()?,
                    )?;
                    strings.insert(id, string);
                }

                Ok(strings)
            })
        }
    }

    /// The slab as a map from index to entry, like slab's serde impls.
    pub(super) mod entries {
        use alloc::vec::Vec;

        use musli_core02::de::{EntryDecoder, MapDecoder};
        use musli_core02::en::{EntryEncoder, MapEncoder};
        use musli_core02::{Allocator, Context, Decode, Decoder, Encode, Encoder};

        use crate::yaml::data::{collect_entries, Entry, BAD_INDEX};

        pub(crate) fn encode<E, M>(slab: &slab::Slab<Entry>, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder<Mode = M>,
            Entry: Encode<M>,
        {
            encoder.encode_map_fn(slab.len(), |map| {
                for (index, entry) in slab {
                    map.encode_entry_fn(|e| {
                        e.encode_key()?.encode(index)?;
                        e.encode_value()?.encode(entry)?;
                        Ok(())
                    })?;
                }

                Ok(())
            })
        }

        pub(crate) fn decode<'de, D, M, A>(decoder: D) -> Result<slab::Slab<Entry>, D::Error>
        where
            D: Decoder<'de, Mode = M, Allocator = A>,
            A: Allocator,
            Entry: Decode<'de, M, A>,
        {
            let cx = decoder.cx();

            decoder.decode_map(|map| {
                let mut entries = Vec::new();

                while let Some(mut e) = map.decode_entry()? {
                    let index: usize = e.decode_key()?.decode()?;
                    let entry: Entry = e.decode_value()?.decode()?;
                    entries.push((index, entry));
                }

                collect_entries(entries.into_iter()).ok_or_else(|| cx.message(BAD_INDEX))
            })
        }
    }
}
