//! Decoding of documents, which checks what was decoded.

use core::fmt;

use alloc::vec::Vec;

use std::collections::HashSet;

#[cfg(feature = "serde-edits")]
use serde::Deserialize;

use crate::yaml::data::{Data, Id};
use crate::yaml::raw::{MappingKind, Null, Raw, RawStringKind, SequenceKind};
use crate::yaml::Document;

/// A document as it was encoded.
#[cfg_attr(feature = "serde-edits", derive(Deserialize))]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Decode),
    musli(crate = musli_core02)
)]
pub(crate) struct Snapshot {
    root: Id,
    data: Data,
}

/// Why a decoded document can not be used.
#[derive(Debug)]
pub(crate) enum Damaged {
    MissingString,
    MissingValue(Id),
    /// Something else than expected is found at an identifier.
    Kind(Id),
    /// A value is not where its parent refers to it from, or is referred to
    /// more than once.
    Parent(Id),
    Indent(Id),
}

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingString => write!(f, "damaged document: missing string"),
            Self::MissingValue(id) => write!(f, "damaged document: missing value {id}"),
            Self::Kind(id) => write!(f, "damaged document: wrong kind of value {id}"),
            Self::Parent(id) => write!(f, "damaged document: wrong parent of value {id}"),
            Self::Indent(id) => write!(f, "damaged document: bad indentation of value {id}"),
        }
    }
}

impl TryFrom<Snapshot> for Document {
    type Error = Damaged;

    fn try_from(Snapshot { root, mut data }: Snapshot) -> Result<Self, Damaged> {
        check(&mut data, root)?;
        Ok(Document { root, data })
    }
}

#[cfg(feature = "musli02")]
impl<'de, M, A> musli_core02::Decode<'de, M, A> for Document
where
    A: musli_core02::Allocator,
    Snapshot: musli_core02::Decode<'de, M, A>,
{
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: musli_core02::Decoder<'de, Mode = M, Allocator = A>,
    {
        use musli_core02::Context;

        let cx = decoder.cx();
        let snapshot = <Snapshot as musli_core02::Decode<'de, M, A>>::decode(decoder)?;
        Document::try_from(snapshot).map_err(|error| cx.message(error))
    }
}

/// What an identifier is expected to be of.
#[derive(Clone, Copy, PartialEq)]
enum Expected {
    Value,
    MappingItem,
    SequenceItem,
}

/// Check that everything `root` refers to exists and forms a tree. Values
/// which are not part of it are removed.
fn check(data: &mut Data, root: Id) -> Result<(), Damaged> {
    // Indentation is derived from text in the document, or is that of the
    // parent and a few more.
    let max_indent = data.text_len();

    let mut seen = HashSet::new();
    let mut stack = Vec::from([(root, None, Expected::Value)]);

    if !data.has_suffix() {
        return Err(Damaged::MissingString);
    }

    while let Some((id, parent, expected)) = stack.pop() {
        if !data.contains(id) {
            return Err(Damaged::MissingValue(id));
        }

        let (raw, layout) = data.pair(id);

        if layout.parent != parent || !seen.insert(id) {
            return Err(Damaged::Parent(id));
        }

        let found = match raw {
            Raw::MappingItem(..) => Expected::MappingItem,
            Raw::SequenceItem(..) => Expected::SequenceItem,
            _ => Expected::Value,
        };

        if found != expected {
            return Err(Damaged::Kind(id));
        }

        let mut strings = Vec::from([layout.prefix]);
        let mut indent = 0;

        match raw {
            Raw::Null(Null::Keyword(string)) => strings.push(*string),
            Raw::Null(Null::Tilde | Null::Empty) => {}
            Raw::Boolean(raw) => strings.push(raw.string),
            Raw::Number(raw) => strings.push(raw.string),
            Raw::Alias(raw) => strings.push(raw.name),
            Raw::String(raw) => {
                strings.extend([raw.id, raw.original]);

                if let RawStringKind::Multiline { prefix } = raw.kind {
                    strings.push(prefix);
                }
            }
            Raw::Mapping(raw) => {
                indent = raw.indent;

                if let MappingKind::Inline { suffix, .. } = raw.kind {
                    strings.push(suffix);
                }

                let items = raw.items.iter();
                stack.extend(items.map(|&item| (item, Some(id), Expected::MappingItem)));
            }
            Raw::Sequence(raw) => {
                indent = raw.indent;

                if let SequenceKind::Inline { suffix, .. } = raw.kind {
                    strings.push(suffix);
                }

                let items = raw.items.iter();
                stack.extend(items.map(|&item| (item, Some(id), Expected::SequenceItem)));
            }
            Raw::MappingItem(raw) => {
                strings.extend([raw.key.id, raw.key.original, raw.separator_prefix]);

                if let RawStringKind::Multiline { prefix } = raw.key.kind {
                    strings.push(prefix);
                }

                stack.push((raw.value, Some(id), Expected::Value));
                stack.extend(raw.key_node.map(|key| (key, Some(id), Expected::Value)));
            }
            Raw::SequenceItem(raw) => {
                strings.push(raw.separator_prefix);
                stack.push((raw.value, Some(id), Expected::Value));
            }
        }

        if !strings.iter().all(|&string| data.has_str(string)) {
            return Err(Damaged::MissingString);
        }

        if indent > max_indent {
            return Err(Damaged::Indent(id));
        }
    }

    data.retain(&seen);
    Ok(())
}
