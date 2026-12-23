//! Random edits checked against a plain model of the values, and against what
//! the text of the document parses to.

use core::fmt::Write;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::toml::{self, Any, Document, ErrorKind, TableMut, Value, ValueMut};

const KEYS: [&str; 4] = ["a", "b", "c", "d e"];

const INPUTS: [&str; 12] = [
    "",
    "a.b.c = 1\nb = 1\n",
    "a.b.c = 1\na.b.a = 2\nb.a = 1\n\n[a.c]\nb = 1\n",
    "[a.b]\nc = 1\n\n[c]\na = 1\n",
    "[a.b.c]\na = 1\n\n[a]\nb.a = 1\nc = 2\n",
    "c = 1\n\n[a]\nb.c.a = 1\na = 2\n\n[a.b.a]\nc = 1\n\n[b]\n",
    "[[a]]\n[[a.b]]\nc = 1\n[[a]]\nc = 2\n",
    "[[a]]\nb.c = 1\n\n[a.c.b]\na = 1\n\n[[a.c.a]]\nb = 1\n\n[[a]]\n[[a.b]]\n[[a.b]]\na = 1\n\n[b]\n",
    "[a.b]\n\n[[a.c]]\na = 1\n\n[[a.c]]\nb.a = 1\n\n[c]\na = 1\n",
    "a = { b.c = 1, b.a = 2, c = { a = 1 } }\nb = [{ a.b = 1 }, { c = 1 }, 2]\n",
    "[b]\na = [1, 2]\nc = { a.b.c = 1 }\n\n[c.a.b]\nc = 1\n\n[c.b]\n",
    "a.b = 1\r\n\r\n[b.\"d e\"]\r\na = 1\r\n\r\n[[b.c]]\r\n\r\n[b.c.a]\r\nb = 1\r\n",
];

/// A value without its formatting. Empty tables and arrays are left out of
/// tables, since some of them have no text.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Int(i64),
    Table(BTreeMap<String, Node>),
    Array(Vec<Node>),
}

impl Node {
    fn new(value: Value<'_>) -> Self {
        let mut node = match value.as_any() {
            Any::Integer(n) => Node::Int(n),
            Any::Table(t) => Node::Table(
                t.iter()
                    .map(|(k, v)| (k.to_string(), Node::new(v)))
                    .collect(),
            ),
            Any::Array(a) => Node::Array(a.iter().map(Node::new).collect()),
            any => panic!("unexpected {any:?}"),
        };

        node.normalize();
        node
    }

    fn table() -> Self {
        Node::Table(BTreeMap::new())
    }

    fn normalize(&mut self) {
        match self {
            Node::Int(..) => {}
            Node::Table(entries) => entries.retain(|_, node| {
                node.normalize();

                match node {
                    Node::Int(..) => true,
                    Node::Table(entries) => !entries.is_empty(),
                    Node::Array(items) => !items.is_empty(),
                }
            }),
            Node::Array(items) => items.iter_mut().for_each(Node::normalize),
        }
    }

    /// The node at `path`, whose empty parents may have been left out.
    fn at(&mut self, path: &[Step]) -> &mut Node {
        let mut node = self;

        for step in path {
            node = match step {
                Step::Key(key) => node
                    .entries()
                    .entry(key.clone())
                    .or_insert_with(Node::table),
                Step::Index(n) => &mut node.items()[*n],
            };
        }

        node
    }

    fn entries(&mut self) -> &mut BTreeMap<String, Node> {
        match self {
            Node::Table(entries) => entries,
            node => panic!("not a table: {node:?}"),
        }
    }

    /// The items of an array, which may have been left out for being empty.
    fn items(&mut self) -> &mut Vec<Node> {
        if *self == Node::table() {
            *self = Node::Array(Vec::new());
        }

        match self {
            Node::Array(items) => items,
            node => panic!("not an array: {node:?}"),
        }
    }

    fn insert(&mut self, key: &str, node: Node) {
        self.entries().insert(key.into(), node);
    }
}

#[derive(Debug, Clone)]
enum Step {
    Key(String),
    Index(usize),
}

/// The paths to every table and array of a document.
fn paths(
    value: Value<'_>,
    path: &mut Vec<Step>,
    tables: &mut Vec<Vec<Step>>,
    arrays: &mut Vec<Vec<Step>>,
) {
    match value.as_any() {
        Any::Table(table) => {
            tables.push(path.clone());

            for (key, value) in &table {
                path.push(Step::Key(key.into()));
                paths(value, path, tables, arrays);
                path.pop();
            }
        }
        Any::Array(array) => {
            arrays.push(path.clone());

            for (n, value) in array.iter().enumerate() {
                path.push(Step::Index(n));
                paths(value, path, tables, arrays);
                path.pop();
            }
        }
        _ => {}
    }
}

fn value_at<'a>(doc: &'a mut Document, path: &[Step]) -> ValueMut<'a> {
    let mut value = doc.as_mut();

    for step in path {
        value = match step {
            Step::Key(key) => value.into_table_mut().unwrap().get_into_mut(key).unwrap(),
            Step::Index(n) => value.into_array_mut().unwrap().get_into_mut(*n).unwrap(),
        };
    }

    value
}

fn table_at<'a>(doc: &'a mut Document, path: &[Step]) -> TableMut<'a> {
    value_at(doc, path).into_table_mut().unwrap()
}

/// `SplitMix64`.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        usize::try_from(z % u64::try_from(n).unwrap()).unwrap()
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// An index into a table or array of `len` items, or past its end.
    fn index(&mut self, len: usize) -> usize {
        match self.below(2) {
            0 => usize::MAX,
            _ => self.below(len + 1),
        }
    }
}

struct State {
    rng: Rng,
    doc: Document,
    model: Node,
    /// The edits made so far, with the text after each.
    log: String,
    next: i64,
}

impl State {
    fn new(seed: u64, input: &str) -> Self {
        let doc = toml::from_slice(input).unwrap();
        let model = Node::new(doc.as_ref());

        Self {
            rng: Rng(seed),
            doc,
            model,
            log: format!("{input}\n"),
            next: 10,
        }
    }

    fn int(&mut self) -> i64 {
        self.next += 1;
        self.next
    }

    fn paths(&self) -> (Vec<Vec<Step>>, Vec<Vec<Step>>) {
        let (mut tables, mut arrays) = (Vec::new(), Vec::new());
        paths(self.doc.as_ref(), &mut Vec::new(), &mut tables, &mut arrays);
        (tables, arrays)
    }

    fn note(&mut self, edit: &str) {
        self.log.push_str("--- ");
        self.log.push_str(edit);
        self.log.push('\n');
    }

    #[track_caller]
    fn check(&mut self) {
        self.model.normalize();
        let text = self.doc.to_string();
        self.log.push_str(&text);
        self.log.push('\n');

        assert_eq!(
            Node::new(self.doc.as_ref()),
            self.model,
            "document and model differ:\n{}",
            self.log
        );

        let reparsed = match toml::from_slice(&text) {
            Ok(reparsed) => reparsed,
            Err(error) => panic!("{error}:\n{}", self.log),
        };

        assert_eq!(
            Node::new(reparsed.as_ref()),
            self.model,
            "text and model differ:\n{}",
            self.log
        );
    }

    fn step(&mut self) {
        let (tables, arrays) = self.paths();

        if !arrays.is_empty() && self.rng.below(4) == 0 {
            let path = self.rng.pick(&arrays).clone();
            self.edit_array(&path);
        } else {
            let path = self.rng.pick(&tables).clone();
            self.edit_table(&path);
        }

        self.check();
    }

    fn edit_array(&mut self, path: &[Step]) {
        let op = self.rng.below(4);
        let len = value_at(&mut self.doc, path).as_array_mut().unwrap().len();
        let index = self.rng.index(len);
        let n = self.int();
        self.note(&format!("array {path:?} op {op} index {index} value {n}"));

        let mut array = value_at(&mut self.doc, path).into_array_mut().unwrap();
        let items = self.model.at(path).items();

        match op {
            0 => {
                assert_eq!(array.remove(index), index < len);

                if index < len {
                    items.remove(index);
                }

                return;
            }
            1 => {
                array.clear();
                items.clear();
            }
            2 if len == 1 => {
                assert!(array.remove(0));
                items.clear();
            }
            _ => {}
        }

        array.insert_table(index).insert_i64("a", n);
        let mut node = Node::table();
        node.insert("a", Node::Int(n));
        items.insert(index.min(items.len()), node);
    }

    fn edit_table(&mut self, path: &[Step]) {
        let op = self.rng.below(17);

        let table = table_at(&mut self.doc, path);
        let len = table.len();

        let existing = table
            .as_ref()
            .iter()
            .map(|(k, _)| k.to_string())
            .collect::<Vec<_>>();

        let index = self.rng.index(len);

        // Prefer keys which are there.
        let key = if existing.is_empty() || self.rng.below(3) == 0 {
            self.rng.pick(&KEYS).to_string()
        } else {
            self.rng.pick(&existing).clone()
        };

        let other = self.rng.pick(&KEYS).to_string();
        let present = existing.contains(&key);
        let n = self.int();

        self.note(&format!(
            "table {path:?} op {op} index {index} key {key:?} other {other:?} value {n}"
        ));

        let mut table = table_at(&mut self.doc, path);
        let node = self.model.at(path);

        let mut child = Node::table();
        child.insert(&other, Node::Int(n));

        match op {
            0 | 1 => {
                table.insert_i64_at(index, &key, n);
                node.insert(&key, Node::Int(n));
            }
            2 | 3 => {
                assert_eq!(table.remove(&key), present);
                node.entries().remove(&key);
            }
            4 => {
                table.insert_table_at(index, &key).insert_i64(&other, n);
                node.insert(&key, child);
            }
            5 => {
                let mut implicit = table.insert_implicit_table_at(index, &key);
                implicit.insert_table(&other).insert_i64("a", n);
                let mut inner = Node::table();
                inner.insert("a", Node::Int(n));
                child.insert(&other, inner);
                node.insert(&key, child);
            }
            6 => {
                table
                    .insert_inline_table_at(index, &key)
                    .insert_i64(&other, n);
                node.insert(&key, child);
            }
            7 => {
                if let Some(mut value) = table.get_mut(&key) {
                    value.set_i64(n);
                    node.insert(&key, Node::Int(n));
                }
            }
            8 => {
                let renamed = present && (key == other || !existing.contains(&other));
                assert_eq!(table.rename(&key, &other), renamed);

                if renamed {
                    if let Some(value) = node.entries().remove(&key) {
                        node.insert(&other, value);
                    }
                }
            }
            9 => {
                // Empty the table, then insert through the same handle.
                table.clear();
                table.insert_i64(&other, n);
                *node = child;
            }
            10 => {
                // Take the last keys, then insert one of them again.
                let mut last = None;

                for key in &existing {
                    last = table.take_entry(key);
                }

                let taken = existing.last().and_then(|key| node.entries().remove(key));
                *node = Node::table();

                if let Some(entry) = last {
                    match table.insert_entry(&other, &entry) {
                        Ok(()) => {
                            if let Some(taken) = taken {
                                node.insert(&other, taken);
                            }
                        }
                        Err(error) => panic!("{error}:\n{}", self.log),
                    }
                }
            }
            11 => {
                let mut array = table.insert_table_array_at(index, &key);
                array.push_table().insert_i64(&other, n);
                array.insert_table(0).insert_i64("a", n);
                let mut first = Node::table();
                first.insert("a", Node::Int(n));
                node.insert(&key, Node::Array(alloc::vec![first, child]));
            }
            12 | 13 => self.move_entry(path, &key, index, &other),
            14 | 15 => self.edit_emptied(path, &other),
            _ => self.edit_removed(path, &key, &other),
        }
    }

    /// Take the entry at `key` and insert it into some table at `other`.
    fn move_entry(&mut self, path: &[Step], key: &str, index: usize, other: &str) {
        let Some(entry) = table_at(&mut self.doc, path).take_entry(key) else {
            return;
        };

        let taken = self.model.at(path).entries().remove(key);
        self.check();

        let (tables, _) = self.paths();
        let to = self.rng.pick(&tables).clone();
        self.note(&format!("insert into {to:?} at {other:?}"));

        let before = self.doc.to_string();

        match table_at(&mut self.doc, &to).insert_entry_at(index, other, &entry) {
            Ok(()) => {
                let node = self.model.at(&to);
                node.entries().remove(other);

                if let Some(taken) = taken {
                    node.insert(other, taken);
                }
            }
            Err(error) => {
                assert_eq!(*error.kind(), ErrorKind::InlineHeaders, "{}", self.log);
                assert_eq!(self.doc.to_string(), before);
            }
        }
    }

    /// Edit the table at `path` through its identifier after it was emptied,
    /// which may have taken it and its parents out of the document, and after
    /// the first of them was renamed or replaced with a table like it.
    fn edit_emptied(&mut self, path: &[Step], other: &str) {
        let mut path = path.to_vec();
        let mut table = table_at(&mut self.doc, &path);
        let id = table.id();
        table.clear();
        *self.model.at(&path) = Node::table();
        self.check();

        let mut root = self.doc.as_mut().into_table_mut().unwrap();
        let mut expected = true;
        let n = self.next;

        if let [Step::Key(first), rest @ ..] = &mut path[..] {
            if !root.as_ref().contains_key(first) {
                let op = self.rng.below(3);
                _ = writeln!(self.log, "--- replace {first:?} op {op}");

                if op > 0 {
                    let mut parent = root.insert_implicit_table(&*first);
                    let mut node = Node::table();

                    if op == 1 {
                        parent.insert_i64("y", n);
                        node.insert("y", Node::Int(n));
                    } else {
                        parent.insert_table("y").insert_i64("y", n);
                        let mut inner = Node::table();
                        inner.insert("y", Node::Int(n));
                        node.insert("y", inner);
                    }

                    self.model.insert(first, node);
                    // The table itself may have been replaced too.
                    expected = match rest.first() {
                        Some(Step::Key(key)) => key != "y",
                        _ => false,
                    };
                }
            }

            if expected && self.rng.below(2) == 0 && root.rename(&*first, "z") {
                _ = writeln!(self.log, "--- rename {first:?}");

                if let Some(node) = self.model.entries().remove(first) {
                    self.model.insert("z", node);
                }

                *first = "z".into();
            }
        }

        self.check();
        self.note(&format!("insert {other:?} into emptied {path:?}"));

        if let Some(mut table) = self.doc.value_mut(id).into_table_mut() {
            table.insert_i64(other, n);
        }

        if expected {
            self.model.at(&path).insert(other, Node::Int(n));
        }
    }

    /// Edit the table at `key` through its identifier after it was removed,
    /// and again after something else took its place.
    fn edit_removed(&mut self, path: &[Step], key: &str, other: &str) {
        let table = table_at(&mut self.doc, path);

        let Some(id) = table
            .as_ref()
            .get(key)
            .and_then(|v| v.as_table())
            .map(|t| t.id())
        else {
            return;
        };

        assert!(table_at(&mut self.doc, path).remove(key));
        self.model.at(path).entries().remove(key);
        self.check();

        for _ in 0..2 {
            let mut value = self.doc.value_mut(id);

            if let Some(mut table) = value.as_table_mut() {
                table.insert_i64(other, 1);
                table.insert_table(other).insert_i64("a", 1);
                table.insert_implicit_table(other).insert_i64("a", 1);
                table.rename(other, "z");
                table.clear();
            }

            value.set_i64(1);
            self.check();

            // The table may be gone too if that was its last key.
            let mut root = self.doc.as_mut().into_table_mut().unwrap();
            let n = self.next;

            if let [Step::Key(first), ..] = path {
                root.insert_i64(first, n);
                self.model.insert(first, Node::Int(n));
            } else {
                root.insert_i64(key, n);
                self.model.insert(key, Node::Int(n));
            }
        }
    }
}

#[test]
fn random_edits() {
    for (n, input) in INPUTS.into_iter().enumerate() {
        for round in 0..200u64 {
            let mut state = State::new(u64::try_from(n).unwrap() * 1_000_003 + round, input);

            for _ in 0..8 {
                state.step();
            }
        }
    }
}

/// A multi-line array of the values from 1 to `len`, where some have a
/// comment above them or after them, and some comments are set apart.
fn commented_array(rng: &mut Rng, len: usize) -> String {
    let mut lines = alloc::vec![String::from("a = [")];

    for n in 1..=len {
        if rng.below(3) == 0 {
            lines.extend([String::new(), format!("  # section {n}"), String::new()]);
        }

        if rng.below(2) == 0 {
            lines.push(format!("  # about {n}"));
        }

        let comma = if n < len || rng.below(2) == 0 {
            ","
        } else {
            ""
        };

        lines.push(match rng.below(2) {
            0 => format!("  {n}{comma} # after {n}"),
            _ => format!("  {n}{comma}"),
        });
    }

    lines.push(String::from("]\n"));
    lines.join(["\n", "\r\n"][rng.below(2)])
}

/// The text of every comment.
fn comments(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| Some(line.split_once("# ")?.1))
}

/// Check that every comment about a value in `text` is next to it, and that
/// the others are set apart.
#[track_caller]
fn check_comments(text: &str, log: &str) {
    let mut above = "";

    for line in text.lines().map(str::trim) {
        let value = line.split([',', ' ']).next().unwrap_or_default();

        if let Some((_, of)) = line.split_once("# after ") {
            assert_eq!(value, of, "{log}");
        }

        if let Some(of) = above.strip_prefix("# about ") {
            assert_eq!(value, of, "{log}");
        }

        if value.parse::<usize>().is_ok() {
            assert!(!above.starts_with("# section "), "{log}");
        }

        above = line;
    }
}

#[test]
fn array_comments_stay_with_their_values() {
    for seed in 0..2000 {
        let mut rng = Rng(seed);
        let len = rng.below(5);
        let input = commented_array(&mut rng, len);

        let mut log = input.clone();
        let mut doc = toml::from_slice(&input).unwrap();
        let mut model = (1..=len).collect::<Vec<_>>();

        for next in 100..108 {
            let mut root = doc.as_mut().into_table_mut().unwrap();
            let mut array = root.get_mut("a").unwrap().into_array_mut().unwrap();
            let index = rng.index(model.len());

            let edit = if rng.below(2) == 0 {
                array.insert_i64(index, i64::try_from(next).unwrap());
                model.insert(index.min(model.len()), next);
                format!("--- insert {next} at {index}\n")
            } else {
                assert_eq!(array.remove(index), index < model.len());

                if index < model.len() {
                    model.remove(index);
                }

                format!("--- remove {index}\n")
            };

            let text = doc.to_string();
            log.push_str(&edit);
            log.push_str(&text);

            let mut values = match toml::from_slice(&text) {
                Ok(doc) => Node::new(doc.as_ref()).at(&[Step::Key("a".into())]).clone(),
                Err(error) => panic!("{error}:\n{log}"),
            };

            let expected = model
                .iter()
                .map(|n| Node::Int(i64::try_from(*n).unwrap()))
                .collect::<Vec<_>>();

            assert_eq!(*values.items(), expected, "{log}");

            let expected = comments(&input).filter(|comment| {
                let (kind, n) = comment.split_once(' ').unwrap();
                kind == "section" || model.contains(&n.parse().unwrap())
            });

            assert!(comments(&text).eq(expected), "{log}");
            check_comments(&text, &log);
        }
    }
}
