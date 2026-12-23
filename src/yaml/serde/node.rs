use core::cell::{Cell, OnceCell};
use core::fmt;

use alloc::vec;

use std::collections::HashMap;

use bstr::{BStr, ByteSlice};

use crate::yaml::data::{Data, Id};
use crate::yaml::raw::{self, Raw};
use crate::yaml::Value;

/// How deep collections may be nested in what an alias expands to, counted
/// from the value being read.
const MAX_DEPTH: usize = 128;
/// What aliases may always expand to, whatever the size of the document.
const MIN_EXPANSION: usize = 1 << 24;
/// What aliases may expand to in relation to the size of the document.
const EXPANSION_FACTOR: usize = 100;
/// The size of a value in addition to its text.
const VALUE_SIZE: usize = 16;

/// Why an alias could not be expanded.
#[derive(Debug, Clone, Copy)]
pub(super) enum AliasError<'a> {
    Unknown(&'a BStr),
    TooDeep,
    TooLarge,
}

impl fmt::Display for AliasError<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(name) => write!(f, "alias `*{name}` refers to an unknown anchor"),
            Self::TooDeep => write!(f, "alias expands to more than {MAX_DEPTH} nested levels"),
            Self::TooLarge => write!(f, "aliases expand to too much data"),
        }
    }
}

/// What is shared while reading a value and everything in it.
pub(super) struct State<'a> {
    value: Value<'a>,
    aliases: OnceCell<Aliases>,
    /// The size of what aliases have expanded to so far.
    expanded: Cell<usize>,
}

impl<'a> State<'a> {
    #[inline]
    pub(super) fn new(value: Value<'a>) -> Self {
        Self {
            value,
            aliases: OnceCell::new(),
            expanded: Cell::new(0),
        }
    }

    /// The value to start reading at.
    #[inline]
    pub(super) fn root(&self) -> Node<'a, '_> {
        Node {
            value: self.value,
            state: self,
            depth: 0,
            aliased: false,
        }
    }

    fn aliases(&self) -> &Aliases {
        self.aliases.get_or_init(|| Aliases::new(self.value))
    }

    fn expand(&self, size: usize) -> Result<(), AliasError<'a>> {
        let expanded = self.expanded.get().saturating_add(size);
        self.expanded.set(expanded);

        if expanded > self.aliases().max_expansion {
            return Err(AliasError::TooLarge);
        }

        Ok(())
    }
}

/// The aliases of a document.
struct Aliases {
    /// The value each alias refers to, which is the same as what
    /// [`Value::resolve_alias`] finds.
    targets: HashMap<Id, Id>,
    /// The scalars which keys refer to, by the value of their entry. An alias
    /// used as a key in a flow mapping is only text and has no identifier.
    keys: HashMap<Id, Id>,
    max_expansion: usize,
}

impl Aliases {
    /// Look up every alias in the document `value` is part of in one pass, so
    /// that following many of them does not search the document for each.
    fn new(value: Value<'_>) -> Self {
        enum Step<'a> {
            Enter(Id),
            /// All of an anchored value has been visited, so that aliases can
            /// refer to it.
            Leave(&'a BStr, usize, Id),
        }

        let data = value.data;
        let mut root = value.id;

        while let Some(parent) = data.layout(root).parent {
            root = parent;
        }

        let mut targets = HashMap::new();
        let mut keys = HashMap::new();
        let mut anchors = HashMap::<&BStr, (usize, Id)>::new();
        let mut size = 0usize;
        let mut position = 0usize;
        let mut stack = vec![Step::Enter(root)];

        while let Some(step) = stack.pop() {
            let id = match step {
                Step::Enter(id) => id,
                Step::Leave(name, position, id) => {
                    let last = anchors.entry(name).or_insert((position, id));

                    // A value inside of this one with the same anchor comes
                    // after it.
                    if last.0 < position {
                        *last = (position, id);
                    }

                    continue;
                }
            };

            position = position.saturating_add(1);
            size = size.saturating_add(size_of(data, id));

            if let Some(name) = raw::properties(data.prefix(id)).anchor {
                stack.push(Step::Leave(BStr::new(name), position, id));
            }

            match data.raw(id) {
                Raw::Mapping(raw) => {
                    stack.extend(raw.items.iter().rev().copied().map(Step::Enter));
                }
                Raw::Sequence(raw) => {
                    stack.extend(raw.items.iter().rev().copied().map(Step::Enter));
                }
                Raw::MappingItem(raw) => {
                    if let Some(&(_, target)) =
                        key_alias(data, raw).and_then(|name| anchors.get(name))
                    {
                        keys.insert(raw.value, target);
                    }

                    stack.push(Step::Enter(raw.value));
                    stack.extend(raw.key_node.map(Step::Enter));
                }
                Raw::SequenceItem(raw) => {
                    stack.push(Step::Enter(raw.value));
                }
                Raw::Alias(raw) => {
                    if let Some(&(_, target)) = anchors.get(data.str(raw.name)) {
                        targets.insert(id, target);
                    }
                }
                _ => {}
            }
        }

        Self {
            targets,
            keys,
            max_expansion: size.saturating_mul(EXPANSION_FACTOR).max(MIN_EXPANSION),
        }
    }
}

/// The name of the anchor a key refers to, if it is an alias.
fn key_alias<'a>(data: &'a Data, item: &raw::MappingItem) -> Option<&'a BStr> {
    if let Some(node) = item.key_node {
        return match data.raw(node) {
            Raw::Alias(raw) => Some(data.str(raw.name)),
            _ => None,
        };
    }

    if matches!(
        item.key.kind,
        raw::RawStringKind::Single | raw::RawStringKind::Double
    ) || !data.str(item.key.original).starts_with(b"*")
    {
        return None;
    }

    data.str(item.key.id).strip_prefix(b"*").map(BStr::new)
}

/// The size of a value, not counting what is in a collection.
fn size_of(data: &Data, id: Id) -> usize {
    let text = match data.raw(id) {
        Raw::Number(raw) => data.str(raw.string).len(),
        Raw::String(raw) => data.str(raw.id).len(),
        Raw::MappingItem(raw) => data.str(raw.key.id).len(),
        _ => 0,
    };

    text.saturating_add(VALUE_SIZE)
}

/// A value being read, with what is needed to follow aliases.
#[derive(Clone, Copy)]
pub(super) struct Node<'a, 's> {
    pub(super) value: Value<'a>,
    state: &'s State<'a>,
    /// How many collections this is in, starting from the value being read.
    depth: usize,
    /// If this is, or is in, what an alias refers to.
    aliased: bool,
}

impl<'a> Node<'a, '_> {
    /// Follow the value if it is an alias.
    pub(super) fn resolve(self) -> Result<Self, AliasError<'a>> {
        let Some(name) = self.value.alias() else {
            return Ok(self);
        };

        let Some(&id) = self.state.aliases().targets.get(&self.value.id) else {
            return Err(AliasError::Unknown(name));
        };

        self.state.expand(size_of(self.value.data, id))?;

        Ok(Self {
            value: Value::new(self.value.data, id),
            aliased: true,
            ..self
        })
    }

    /// Step into the collection this is, to then get what is in it through
    /// [`Node::child`] and [`Node::key`].
    pub(super) fn enter(self) -> Result<Self, AliasError<'a>> {
        let depth = self.depth.saturating_add(1);

        if self.aliased && depth > MAX_DEPTH {
            return Err(AliasError::TooDeep);
        }

        Ok(Self { depth, ..self })
    }

    /// A value in this collection.
    pub(super) fn child(self, value: Value<'a>) -> Result<Self, AliasError<'a>> {
        if self.aliased {
            self.state.expand(size_of(value.data, value.id))?;
        }

        Ok(Self { value, ..self })
    }

    /// The key of `value` in this collection, which for an alias to a scalar is
    /// the scalar.
    pub(super) fn key(self, text: &'a BStr, value: Value<'a>) -> Result<Key<'a>, AliasError<'a>> {
        let mut key = Key {
            text,
            null: is_null_key(text, value),
        };
        let mut aliased = self.aliased;

        if text.starts_with(b"*") {
            if let Some(&id) = self.state.aliases().keys.get(&value.id) {
                if let Some(text) = scalar_text(value.data, id) {
                    key = Key {
                        text,
                        null: matches!(value.data.raw(id), Raw::Null(..)),
                    };
                    aliased = true;
                }
            }
        }

        if aliased {
            self.state
                .expand(key.text.len().saturating_add(VALUE_SIZE))?;
        }

        Ok(key)
    }

    /// Test if there is no value at all, unlike one written as `~` or `null`.
    pub(super) fn is_empty(self) -> bool {
        // One with an anchor or tag is a keyword without text.
        self.value.is_null() && self.text().is_some_and(|text| text.is_empty())
    }

    /// The text of the value if it is a scalar, as written unless it is a
    /// string.
    pub(super) fn text(self) -> Option<&'a BStr> {
        scalar_text(self.value.data, self.value.id)
    }
}

/// The key of an entry in a mapping.
#[derive(Clone, Copy)]
pub(super) struct Key<'a> {
    pub(super) text: &'a BStr,
    /// If the key is a null and not a string with the same text.
    pub(super) null: bool,
}

/// Test if the key of `value`, which has the given `text`, is a null.
///
/// Keys are stored as text whatever they are, so this looks at how it was
/// written.
fn is_null_key(text: &BStr, value: Value<'_>) -> bool {
    if !text.is_empty() && !raw::NULL.contains(&text.as_bytes()) {
        return false;
    }

    let data = value.data;

    let Some(Raw::MappingItem(item)) = data.layout(value.id).parent.map(|id| data.raw(id)) else {
        return false;
    };

    match item.key_node.map(|id| data.raw(id)) {
        Some(Raw::Null(..)) => return true,
        // The node of an implicit key is a bare string even when it is quoted.
        None
        | Some(Raw::String(raw::String {
            kind: raw::RawStringKind::Bare,
            ..
        })) => {}
        Some(..) => return false,
    }

    match item.key.kind {
        raw::RawStringKind::Bare => true,
        raw::RawStringKind::Original => {
            let original = data.str(item.key.original).trim_ascii_end();
            !matches!(original.last(), Some(b'"' | b'\''))
        }
        _ => false,
    }
}

/// The text of a scalar, as written unless it is a string.
fn scalar_text(data: &Data, id: Id) -> Option<&BStr> {
    match data.raw(id) {
        Raw::Null(raw::Null::Keyword(string)) => Some(data.str(*string)),
        Raw::Null(raw::Null::Tilde) => Some(BStr::new("~")),
        Raw::Null(raw::Null::Empty) => Some(BStr::new("")),
        Raw::Boolean(raw) => Some(data.str(raw.string)),
        Raw::Number(raw) => Some(data.str(raw.string)),
        Raw::String(raw) => Some(data.str(raw.id)),
        _ => None,
    }
}
