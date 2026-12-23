//! Random edits, checked against a plain model of the document.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use anyhow::{ensure, Context, Result};

use crate::yaml::{self, Any, Block, Chomp, Null, Separator, ValueMut};

/// Documents to start from, each also used with `\r\n` line breaks.
const DOCUMENTS: &[&str] = &[
    "",
    "---\n",
    "--- !t\n",
    "# comment",
    "--- &r 1\n",
    "a: 1\nb: two\nc: ~\n",
    "a: 1\nb: 2",
    "- 1\n- two\n-\n- ~\n",
    "a:\n- 1\n- 2\nb:\n  - 3\n  - k: 4\n    l: 5\n",
    "\n  a:\n      b:\n        c: 1\n      d: 2\n  e: 3\n",
    "# head\na: &a 1\n\n# about b\nb: !t\n  c: 1\n  d: &d\ne: # note\n  2\n",
    "- &a 1\n-   !t two\n- # note\n  - 3\n  - 4\n-\n  k: 1\n",
    "- - - 1\n    - 2\n  - 3\n- a: 1\n  b:\n  - 2\n",
    "a: |\n  x\n  y\nb: >-\n  x\n  y\nc: 'z'\n",
    "? a\n: 1\n? b\nc: 2\n",
    "[1, two, [3], {a: 4}, b: 5]\n",
    "{a: 1, b: [1, 2], c: {d: 3}, e, \"f\":4}\n",
    "a: [1,]\nb: {c: 1,}\nd: []\ne: {}\n",
    "a: [ &a 1 , !t 2 ]\nb: { c: &c 1 , d: !t 2 }\n",
    "a: 1 # one\nb: two # two\n\n# about c\nc: # three\nd:\n  e: 4 # four\n  f: 5 # five\n",
    "- 1 # one\n- # two\n- a: 3 # three\n  b: 4 # four\n# end\n- 5 # five",
    "--- 1 # one\n",
    "a: |+\n  x\n\n\nb: 1\n\nc: >+ # folded\n  y\n\n  \n# about d\nd: |+\n  z\n\n",
    "- |+\n  x\n\n- - 1\n  - |+\n    y\n\n\n- 2\n\n- 3\n",
    "a: |\n  x\nb:",
    "a: |+\n  x",
    "- 1\n- >\n  x\n  y",
    "a:\n  b: |\n    x\n  ",
    "a: 1 # one\n...\n",
    "# head\n- 1\n... # end\n",
    "a: [\n    1,\n    # about 2\n    2,\n  ]\nb: {\n    c: 1,\n    d: [\n      2\n    ]\n  }\n",
];

const STRINGS: &[&str] = &[
    "x",
    "two words",
    "",
    "1",
    "null",
    "a: b",
    "x, y",
    "[x]",
    "}",
    "- x",
    "# x",
    "it's",
    "x\ny",
    " x",
    "&x",
];

const LINES: &[&[&str]] = &[&["x"], &["x", "y"], &["x: 1", "# y"], &["- x", "'y'"]];

const KEYS: &[&str] = &["a", "b", "c", "d", "e", "new", "a: b", "x, y", "1"];

/// A small generator (`xorshift64*`), so that every run makes the same edits.
struct Rng {
    state: u64,
}

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        let value = self.state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33;
        usize::try_from(value).unwrap() % n
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Null,
    Bool(bool),
    Number(u32),
    String(String),
    Sequence(Vec<Node>),
    Mapping(Vec<(String, Node)>),
}

/// What a document is expected to hold.
#[derive(Debug, Clone, PartialEq)]
struct Node {
    anchor: Option<String>,
    tag: Option<String>,
    kind: Kind,
}

impl Node {
    fn new(kind: Kind) -> Self {
        Self {
            anchor: None,
            tag: None,
            kind,
        }
    }

    /// Read what `value` holds. An empty block collection has no text, so with
    /// `as_text` it is a null, which is what its text is read back as.
    fn read(value: yaml::Value<'_>, as_text: bool) -> Result<Self> {
        let kind = match value.into_any() {
            Any::Sequence(..) | Any::Mapping(..) if as_text && value.to_string().is_empty() => {
                Kind::Null
            }
            Any::Sequence(sequence) => Kind::Sequence(
                sequence
                    .iter()
                    .map(|value| Node::read(value, as_text))
                    .collect::<Result<_>>()?,
            ),
            Any::Mapping(mapping) => Kind::Mapping(
                mapping
                    .iter()
                    .map(|(key, value)| Ok((key.to_string(), Node::read(value, as_text)?)))
                    .collect::<Result<_>>()?,
            ),
            _ if value.is_null() => Kind::Null,
            _ => {
                if let Some(value) = value.as_bool() {
                    Kind::Bool(value)
                } else if let Some(value) = value.as_u32() {
                    Kind::Number(value)
                } else {
                    Kind::String(value.as_str().context("unexpected value")?.to_string())
                }
            }
        };

        Ok(Self {
            anchor: value.anchor().map(ToString::to_string),
            tag: value.tag().map(ToString::to_string),
            kind,
        })
    }

    /// Test if `serde_yaml` read the same data.
    fn matches(&self, value: &serde_yaml::Value) -> bool {
        use serde_yaml::Value;

        let value = match value {
            Value::Tagged(tagged) => &tagged.value,
            value => value,
        };

        match (&self.kind, value) {
            (Kind::Null, Value::Null) => true,
            // A null with only a tag is read as an empty string.
            (Kind::Null, Value::String(b)) => self.tag.is_some() && b.is_empty(),
            (Kind::Bool(a), Value::Bool(b)) => a == b,
            (Kind::Number(a), Value::Number(b)) => b.as_u64() == Some(u64::from(*a)),
            (Kind::String(a), Value::String(b)) => a == b,
            (Kind::Sequence(a), Value::Sequence(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.matches(b))
            }
            (Kind::Mapping(a), Value::Mapping(b)) => {
                a.len() == b.len()
                    && a.iter().zip(b).all(|((key, a), (other, b))| {
                        let other = match other {
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => return false,
                        };

                        *key == other && a.matches(b)
                    })
            }
            _ => false,
        }
    }
}

/// Set `value` and `node` to the same scalar, or to a collection with a few
/// items. Returns a description of the edit.
fn set(rng: &mut Rng, mut value: ValueMut<'_>, node: &mut Node, depth: usize) -> String {
    let (kind, name) = match rng.below(if depth < 2 { 9 } else { 7 }) {
        0 => {
            let null = rng.pick(&[Null::Keyword, Null::Tilde, Null::Empty]);
            value.set_null(null);
            (Kind::Null, format!("set_null({null:?})"))
        }
        1 => {
            value.set_bool(true);
            (Kind::Bool(true), "set_bool".to_string())
        }
        2 => {
            value.set_u32(7);
            (Kind::Number(7), "set_u32".to_string())
        }
        3 | 4 => {
            let string = rng.pick(STRINGS);
            value.set_string(string);
            (
                Kind::String(string.to_string()),
                format!("set_string({string:?})"),
            )
        }
        5 | 6 => {
            let (lines, block, string) = block(rng);
            value.set_block(lines, block);
            (
                Kind::String(kept(string, block, value.as_ref())),
                format!("set_block({lines:?}, {block:?})"),
            )
        }
        7 => {
            let mut name = "make_mapping".to_string();

            if !matches!(node.kind, Kind::Mapping(..)) {
                node.kind = Kind::Mapping(Vec::new());
            }

            let mut mapping = value.make_mapping();

            for _ in 0..rng.below(3) {
                name.push_str(", ");
                name.push_str(&edit_mapping(rng, &mut mapping, node, depth + 1));
            }

            return name;
        }
        _ => {
            let mut name = "make_sequence".to_string();

            if !matches!(node.kind, Kind::Sequence(..)) {
                node.kind = Kind::Sequence(Vec::new());
            }

            let mut sequence = value.make_sequence();

            for _ in 0..rng.below(3) {
                name.push_str(", ");
                name.push_str(&edit_sequence(rng, &mut sequence, node, depth + 1));
            }

            return name;
        }
    };

    node.kind = kind;
    name
}

/// The lines of a block, its kind and the string it stands for.
fn block(rng: &mut Rng) -> (&'static [&'static str], Block, String) {
    let lines = rng.pick(LINES);

    let (block, separator, end) = rng.pick(&[
        (Block::Literal(Chomp::Clip), "\n", "\n"),
        (Block::Literal(Chomp::Strip), "\n", ""),
        (Block::Folded(Chomp::Clip), " ", "\n"),
        (Block::Folded(Chomp::Strip), " ", ""),
        (Block::Literal(Chomp::Keep), "\n", "\n"),
        (Block::Folded(Chomp::Keep), " ", "\n"),
    ]);

    (lines, block, format!("{}{end}", lines.join(separator)))
}

/// The string `value` holds after writing `string` as a block, which takes in
/// the empty lines after it if it keeps them.
fn kept(string: String, block: Block, value: yaml::Value<'_>) -> String {
    let (Block::Literal(chomp) | Block::Folded(chomp)) = block;

    if !matches!(chomp, Chomp::Keep) {
        return string;
    }

    let found = value.as_str().expect("not a string");
    assert_eq!(found.trim_end_matches('\n'), string.trim_end_matches('\n'));
    found.to_string()
}

/// The item for `key`, added at `index` unless there already is one.
fn item<'a>(items: &'a mut Vec<(String, Node)>, index: usize, key: &str) -> &'a mut Node {
    let index = items.iter().position(|(k, _)| k == key).unwrap_or_else(|| {
        let index = index.min(items.len());
        items.insert(index, (key.to_string(), Node::new(Kind::Null)));
        index
    });

    &mut items[index].1
}

fn edit_mapping(
    rng: &mut Rng,
    mapping: &mut yaml::MappingMut<'_>,
    node: &mut Node,
    depth: usize,
) -> String {
    let Kind::Mapping(items) = &mut node.kind else {
        panic!("not a mapping: {node:?}");
    };

    let key = rng.pick(KEYS);
    let index = rng.below(items.len() + 2);
    let existing = items.iter().position(|(k, _)| k == key);

    match rng.below(10) {
        0 => {
            mapping.insert_u32(key, 8);
            item(items, usize::MAX, key).kind = Kind::Number(8);
            format!("insert_u32({key:?})")
        }
        1 => {
            let string = rng.pick(STRINGS);
            mapping.insert_string_at(index, key, string);
            item(items, index, key).kind = Kind::String(string.to_string());
            format!("insert_string_at({index}, {key:?}, {string:?})")
        }
        2 => {
            let (lines, block, string) = block(rng);
            mapping.insert_block_at(index, key, lines, block);
            let value = mapping.as_ref().get(key).expect("missing key");
            item(items, index, key).kind = Kind::String(kept(string, block, value));
            format!("insert_block_at({index}, {key:?}, {lines:?}, {block:?})")
        }
        3 => {
            mapping.insert_null_at(index, key, Null::Empty);
            item(items, index, key).kind = Kind::Null;
            format!("insert_null_at({index}, {key:?})")
        }
        4 | 5 => {
            let value = mapping.insert_at(index, key, Separator::Auto);
            let node = item(items, index, key);
            node.kind = Kind::Null;
            let name = set(rng, value, node, depth);
            format!("insert_at({index}, {key:?}).{name}")
        }
        6 | 7 => {
            assert_eq!(mapping.remove(key), existing.is_some());

            if let Some(existing) = existing {
                items.remove(existing);
            }

            format!("remove({key:?})")
        }
        8 if !items.is_empty() => {
            let index = index % items.len();
            let (key, node) = &mut items[index];
            let value = mapping.get_mut(&*key).expect("missing key");
            let name = set(rng, value, node, depth);
            format!("get_mut({key:?}).{name}")
        }
        _ => {
            mapping.clear();
            items.clear();
            "clear".to_string()
        }
    }
}

fn edit_sequence(
    rng: &mut Rng,
    sequence: &mut yaml::SequenceMut<'_>,
    node: &mut Node,
    depth: usize,
) -> String {
    let Kind::Sequence(items) = &mut node.kind else {
        panic!("not a sequence: {node:?}");
    };

    let index = rng.below(items.len() + 2);
    let at = index.min(items.len());

    match rng.below(10) {
        0 => {
            sequence.push_u32(8);
            items.push(Node::new(Kind::Number(8)));
            "push_u32".to_string()
        }
        1 => {
            let string = rng.pick(STRINGS);
            sequence.insert_string(index, string);
            items.insert(at, Node::new(Kind::String(string.to_string())));
            format!("insert_string({index}, {string:?})")
        }
        2 => {
            let (lines, block, string) = block(rng);
            sequence.insert_block(index, lines, block);
            let value = sequence.as_ref().get(at).expect("missing item");
            items.insert(at, Node::new(Kind::String(kept(string, block, value))));
            format!("insert_block({index}, {lines:?}, {block:?})")
        }
        3 => {
            sequence.insert_null(index, Null::Empty);
            items.insert(at, Node::new(Kind::Null));
            format!("insert_null({index})")
        }
        4 | 5 => {
            let value = sequence.insert(index, Separator::Auto);
            items.insert(at, Node::new(Kind::Null));
            let name = set(rng, value, &mut items[at], depth);
            format!("insert({index}).{name}")
        }
        6 | 7 => {
            assert_eq!(sequence.remove(index), index < items.len());

            if index < items.len() {
                items.remove(index);
            }

            format!("remove({index})")
        }
        8 if !items.is_empty() => {
            let index = index % items.len();
            let value = sequence.get_mut(index).expect("missing item");
            let name = set(rng, value, &mut items[index], depth);
            format!("get_mut({index}).{name}")
        }
        _ => {
            sequence.clear();
            items.clear();
            "clear".to_string()
        }
    }
}

/// Edit a random value of the document.
fn edit(rng: &mut Rng, mut value: ValueMut<'_>, mut node: &mut Node) -> String {
    let mut path = String::new();

    loop {
        let len = match &node.kind {
            Kind::Sequence(items) => items.len(),
            Kind::Mapping(items) => items.len(),
            _ => 0,
        };

        // Mostly go on to a nested value, so that the root is seldom replaced.
        let descend = len > 0 && rng.below(4) > 0;
        let index = rng.below(len.max(1));

        if !descend {
            let replace = rng.below(if len > 0 { 8 } else { 2 }) == 0;

            let name = match &node.kind {
                Kind::Mapping(..) if !replace => {
                    let mut mapping = value.into_mapping_mut().expect("not a mapping");
                    edit_mapping(rng, &mut mapping, node, 0)
                }
                Kind::Sequence(..) if !replace => {
                    let mut sequence = value.into_sequence_mut().expect("not a sequence");
                    edit_sequence(rng, &mut sequence, node, 0)
                }
                _ => set(rng, value, node, 0),
            };

            return format!("{path}: {name}");
        }

        match &mut node.kind {
            Kind::Sequence(items) => {
                let sequence = value.into_sequence_mut().expect("not a sequence");
                value = sequence.get_into_mut(index).expect("missing item");
                node = &mut items[index];
                let _ = write!(path, "[{index}]");
            }
            Kind::Mapping(items) => {
                let (key, next) = &mut items[index];
                let mapping = value.into_mapping_mut().expect("not a mapping");
                value = mapping.get_into_mut(&*key).expect("missing key");
                node = next;
                let _ = write!(path, "[{key:?}]");
            }
            _ => unreachable!("only collections have a length"),
        }
    }
}

/// Check that the edited document holds what `model` does, and that its text
/// does too when read by this crate and by `serde_yaml`. Returns the document
/// read back.
fn check(doc: &yaml::Document, model: &Node) -> Result<yaml::Document> {
    let edited = Node::read(doc.as_ref(), false)?;
    ensure!(edited == *model, "edited document holds {edited:?}");

    let text = doc.to_string();
    let mut bytes = Vec::new();
    doc.write_to(&mut bytes)?;
    ensure!(bytes == text.as_bytes(), "write_to differs");

    let read = yaml::from_slice(&text)?;
    ensure!(read.to_string() == text, "text changes when read back");

    // Parsing takes a final line of spaces for an empty line of a block which
    // keeps those. Neither writing such a block nor libyaml does.
    if text.contains('+') && text.ends_with(' ') && text.trim_end_matches(' ').ends_with('\n') {
        return Ok(read);
    }

    let expected = Node::read(doc.as_ref(), true)?;
    let found = Node::read(read.as_ref(), false)?;
    ensure!(found == expected, "read back as {found:?}");

    let reference = serde_yaml::from_str::<serde_yaml::Value>(&text)?;
    ensure!(found.matches(&reference), "serde_yaml reads {reference:?}");
    Ok(read)
}

#[test]
fn edits_match_model() -> Result<()> {
    const ROUNDS: usize = 100;
    const EDITS: usize = 12;

    let mut rng = Rng {
        state: 0x9e37_79b9_7f4a_7c15,
    };

    let documents = DOCUMENTS.iter().flat_map(|input| {
        let crlf = input.contains('\n').then(|| input.replace('\n', "\r\n"));
        [Some(input.to_string()), crlf].into_iter().flatten()
    });

    for input in documents {
        for _ in 0..ROUNDS {
            let mut doc = yaml::from_slice(&input)?;
            let mut model = Node::read(doc.as_ref(), false)?;

            for _ in 0..EDITS {
                let before = doc.to_string();
                let name = edit(&mut rng, doc.as_mut(), &mut model);

                let read = check(&doc, &model).with_context(|| {
                    format!(
                        "{name}\nbefore: {before:?}\nafter:  {:?}\nmodel:  {model:?}",
                        doc.to_string()
                    )
                })?;

                let text = doc.to_string();

                let crlf = text.matches("\r\n").count();

                ensure!(
                    crlf == 0 || crlf == text.matches('\n').count(),
                    "{name}\nbefore: {before:?}\nmixed line breaks: {text:?}"
                );

                // Go on with the document as read back some of the time, since
                // its parts are divided differently than after an edit.
                if rng.below(3) == 0 {
                    model = Node::read(read.as_ref(), false)?;
                    doc = read;
                }
            }
        }
    }

    Ok(())
}
