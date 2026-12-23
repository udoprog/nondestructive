use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::toml::{self, Any, ArrayMut, Date, Datetime, Document, TableMut, Time, Value};

/// A canonical form of a value, with keys sorted.
fn canonical(value: Value<'_>) -> String {
    match value.as_any() {
        Any::Table(table) => {
            let map = table
                .iter()
                .map(|(k, v)| (k, canonical(v)))
                .collect::<BTreeMap<_, _>>();
            format!("{map:?}")
        }
        Any::Array(array) => {
            let items = array.iter().map(canonical).collect::<Vec<_>>();
            format!("{items:?}")
        }
        any => format!("{any:?}"),
    }
}

/// Edit `input` and check the output, and that it parses back to the same
/// values as the edited document.
#[track_caller]
fn edit(input: &str, f: impl FnOnce(&mut Document), expected: &str) {
    let mut doc = toml::from_slice(input).unwrap();
    f(&mut doc);
    assert_eq!(doc.to_string(), expected);

    let reparsed = toml::from_slice(expected).unwrap();
    assert_eq!(canonical(doc.as_ref()), canonical(reparsed.as_ref()));
}

fn root(doc: &mut Document) -> TableMut<'_> {
    doc.as_mut().into_table_mut().unwrap()
}

fn table<'a>(doc: &'a mut Document, path: &[&str]) -> TableMut<'a> {
    let mut table = root(doc);

    for key in path {
        table = table.get_into_mut(key).unwrap().into_table_mut().unwrap();
    }

    table
}

#[test]
fn set_scalars() {
    edit(
        "a = 'x' # c\nb = [1, { c = 2 }]\n",
        |doc| {
            let mut root = root(doc);
            root.get_mut("a").unwrap().set_bool(true);
            let mut b = root.get_into_mut("b").unwrap().into_array_mut().unwrap();
            b.get_mut(0).unwrap().set_f64(1.5);
            let c = b.get_into_mut(1).unwrap().into_table_mut().unwrap();
            c.get_into_mut("c").unwrap().set_string("q\"");
        },
        "a = true # c\nb = [1.5, { c = \"q\\\"\" }]\n",
    );

    edit(
        "a = 1\nb = 2\nc = 3\nd = 4\n",
        |doc| {
            let mut root = root(doc);
            root.get_mut("a").unwrap().set_i64(-7);
            root.get_mut("b").unwrap().set_f64(f64::NEG_INFINITY);
            root.get_mut("c").unwrap().set_f64(1e20);

            let date = Date {
                year: 2026,
                month: 12,
                day: 3,
            };

            root.get_mut("d").unwrap().set_datetime(Datetime {
                date: Some(date),
                time: None,
                offset: None,
            });
        },
        "a = -7\nb = -inf\nc = 1e20\nd = 2026-12-03\n",
    );
}

#[test]
fn invalid_datetime_is_ignored() {
    let time = |nanosecond| Datetime {
        date: None,
        time: Some(Time {
            hour: 1,
            minute: 2,
            second: 3,
            nanosecond,
        }),
        offset: None,
    };

    let none = Datetime {
        date: None,
        time: None,
        offset: None,
    };

    for value in [none, time(1_000_000_000), time(u32::MAX)] {
        edit(
            "a = 1\nb = []\n",
            |doc| {
                let mut root = root(doc);
                root.get_mut("a").unwrap().set_datetime(value);
                root.insert_datetime("c", value);
                let mut b = root.get_into_mut("b").unwrap().into_array_mut().unwrap();
                b.push_datetime(value);
            },
            "a = 1\nb = []\n",
        );
    }

    edit(
        "a = 1\n",
        |doc| root(doc).insert_datetime("a", time(999_999_999)),
        "a = 01:02:03.999999999\n",
    );
}

#[test]
fn insert_into_root() {
    let insert = |doc: &mut Document| root(doc).insert_i64("c", 3);

    edit("", insert, "c = 3\n");
    edit("\n# end\n", insert, "\n# end\nc = 3\n");
    edit("# c\n", insert, "# c\nc = 3\n");
    edit("# c", insert, "# c\nc = 3\n");
    edit("# c\n\n", insert, "# c\n\nc = 3\n");
    edit("\n", insert, "\nc = 3\n");
    edit("# c\n  ", insert, "# c\nc = 3\n");
    edit("  ", insert, "c = 3\n");
    edit("# c\r\n", insert, "# c\r\nc = 3\r\n");
    edit("a = 1", insert, "a = 1\nc = 3");
    edit("a = 1 # one\n", insert, "a = 1 # one\nc = 3\n");
    edit("a = 1\r\n", insert, "a = 1\r\nc = 3\r\n");
    edit(
        "a = 1\n\n# T\n[t]\nb = 2\n",
        insert,
        "a = 1\nc = 3\n\n# T\n[t]\nb = 2\n",
    );
    edit("[t]\nb = 2\n", insert, "c = 3\n\n[t]\nb = 2\n");
}

#[test]
fn insert_into_header() {
    edit(
        "[t]\n  a = 1 # one\n\n[u]\n",
        |doc| table(doc, &["t"]).insert_string("b", "x y"),
        "[t]\n  a = 1 # one\n  b = \"x y\"\n\n[u]\n",
    );

    edit(
        "[t] # t\n[u]\n",
        |doc| table(doc, &["t"]).insert_bool("a b", false),
        "[t] # t\n\"a b\" = false\n[u]\n",
    );

    edit(
        "[[p]]\na = 1\n[[p]]\na = 2\n",
        |doc| {
            let root = root(doc);
            let p = root.get_into_mut("p").unwrap().into_array_mut().unwrap();
            let mut first = p.get_into_mut(0).unwrap().into_table_mut().unwrap();
            first.insert_i64("b", 3);
        },
        "[[p]]\na = 1\nb = 3\n[[p]]\na = 2\n",
    );
}

#[test]
fn insert_dotted() {
    edit(
        "x.a = 1\ny = 2\n",
        |doc| table(doc, &["x"]).insert_i64("b", 3),
        "x.a = 1\nx.b = 3\ny = 2\n",
    );

    // A table only created by the header of a sub-table gets a header of
    // its own.
    edit(
        "[a.b]\nc = 1\n",
        |doc| table(doc, &["a"]).insert_i64("d", 2),
        "[a]\nd = 2\n\n[a.b]\nc = 1\n",
    );

    edit(
        "a = { b.c = 1 }\n",
        |doc| table(doc, &["a", "b"]).insert_i64("d", 2),
        "a = { b.c = 1, b.d = 2 }\n",
    );
}

#[test]
fn insert_replaces() {
    edit(
        "a = 1 # c\nb = 2\n",
        |doc| root(doc).insert_string("a", "x"),
        "a = \"x\" # c\nb = 2\n",
    );

    edit(
        "a = 1\n\n[t]\nx = 1\n",
        |doc| root(doc).insert_i64("t", 2),
        "a = 1\nt = 2\n",
    );
}

#[test]
fn set_table() {
    edit(
        "[t]\nx = 1\n",
        |doc| root(doc).get_mut("t").unwrap().set_i64(5),
        "t = 5\n",
    );
}

#[test]
fn remove() {
    let input = "a = 1 # one\nb = 2 # two\nc = 3\n";
    edit(
        input,
        |doc| assert!(root(doc).remove("b")),
        "a = 1 # one\nc = 3\n",
    );
    edit(
        input,
        |doc| assert!(root(doc).remove("a")),
        "b = 2 # two\nc = 3\n",
    );
    edit(
        input,
        |doc| assert!(root(doc).remove("c")),
        "a = 1 # one\nb = 2 # two\n",
    );
    edit(input, |doc| assert!(!root(doc).remove("d")), input);
    edit(input, |doc| root(doc).clear(), "");

    edit(
        "a = 1\n\n[t]\nx = 1\n\n[t.u]\ny = 2\n\n[v]\nz = 3\n",
        |doc| assert!(root(doc).remove("t")),
        "a = 1\n\n[v]\nz = 3\n",
    );

    edit(
        "a.b = 1\na.c = 2\nd = 3\n",
        |doc| assert!(root(doc).remove("a")),
        "d = 3\n",
    );

    edit(
        "# header\n\na = 1\nb = 2\n",
        |doc| assert!(root(doc).remove("a")),
        "# header\n\nb = 2\n",
    );

    edit(
        "[t]\na.b = 1\na.c = 2\n",
        |doc| assert!(table(doc, &["t", "a"]).remove("b")),
        "[t]\na.c = 2\n",
    );
}

#[test]
fn empty_dotted_table() {
    // An empty dotted table has no text, so it is removed with its last key.
    edit(
        "a.b = 1\nc = 2\n",
        |doc| {
            let mut a = table(doc, &["a"]);
            assert!(a.remove("b"));
        },
        "c = 2\n",
    );

    // And attached again when a key is inserted through it.
    edit(
        "x.y.z = 1\n",
        |doc| {
            let mut y = table(doc, &["x", "y"]);
            y.clear();
            y.insert_i64("w", 2);
        },
        "x.y.w = 2\n",
    );
}

#[test]
fn inline_table() {
    edit(
        "a = { b = 1, c = 2 }\n",
        |doc| {
            let mut a = table(doc, &["a"]);
            a.insert_i64("d", 3);
            a.remove("b");
        },
        "a = { c = 2, d = 3 }\n",
    );

    edit(
        "a = {}\n",
        |doc| table(doc, &["a"]).insert_i64("b", 1),
        "a = { b = 1 }\n",
    );

    edit(
        "a = { b = 1 }\n",
        |doc| assert!(table(doc, &["a"]).remove("b")),
        "a = {}\n",
    );

    edit(
        "a = {b=1}\n",
        |doc| table(doc, &["a"]).insert_table("c").insert_i64("d", 2),
        "a = {b=1, c={ d = 2 }}\n",
    );

    edit(
        "a = 1 # c\n",
        |doc| {
            let a = root(doc).get_into_mut("a").unwrap();
            a.make_inline_table().insert_bool("b", true);
        },
        "a = { b = true } # c\n",
    );
}

#[test]
fn inline_array() {
    edit(
        "a = [1, 2]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.insert_i64(0, 0);
            a.push_i64(3);
            assert!(a.remove(1));
            assert!(!a.remove(5));
        },
        "a = [0, 2, 3]\n",
    );

    edit(
        "a = [ 1, 2 ]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.push_string("x");
            assert!(a.remove(0));
        },
        "a = [ 2, \"x\" ]\n",
    );

    edit(
        "a = []\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.push_bool(true);
            a.push_array().push_i64(1);
            a.push_table().insert_i64("b", 2);
        },
        "a = [true, [1], { b = 2 }]\n",
    );

    edit(
        "a = [\n  1,\n  2\n]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.push_i64(3);
        },
        "a = [\n  1,\n  2,\n  3\n]\n",
    );

    edit(
        "a = [\n  1,\n  2 # two\n]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.push_i64(3);
        },
        "a = [\n  1,\n  2, # two\n  3\n]\n",
    );

    edit(
        "a = [\n  # first\n  1,\n]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.insert_i64(0, 0);
        },
        "a = [\n  0,\n  # first\n  1,\n]\n",
    );

    edit(
        "a = [1, 2]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.clear();
        },
        "a = []\n",
    );
}

/// Edit the array `a` of `a = {input}`, with both kinds of line endings.
#[track_caller]
fn edit_array(input: &str, f: impl Fn(&mut ArrayMut<'_>), expected: &str) {
    for nl in ["\n", "\r\n"] {
        edit(
            &format!("a = {input}\n").replace('\n', nl),
            |doc| {
                let mut a = root(doc).get_into_mut("a").unwrap();
                f(&mut a.as_array_mut().unwrap());
            },
            &format!("a = {expected}\n").replace('\n', nl),
        );
    }
}

#[test]
fn remove_from_array_with_comments() {
    #[track_caller]
    fn remove(input: &str, index: usize, expected: &str) {
        edit_array(input, |a| assert!(a.remove(index)), expected);
    }

    let after = "[\n  1, # one\n  2, # two\n  3, # three\n]";
    remove(after, 0, "[\n  2, # two\n  3, # three\n]");
    remove(after, 1, "[\n  1, # one\n  3, # three\n]");
    remove(after, 2, "[\n  1, # one\n  2, # two\n]");
    remove("[\n  1, # one\n  2 # two\n]", 1, "[\n  1 # one\n]");
    remove("[\n  1, # one\n  2]", 1, "[\n  1 # one\n]");
    remove("[\n  1 # one\n  , 2]", 1, "[\n  1 # one\n]");
    remove(
        "[\n  1 # one\n  , # comma\n  2]",
        1,
        "[\n  1 # one\n # comma\n]",
    );

    let above = "[\n  # about one\n  1,\n  # about two\n  2,\n  # about three\n  3,\n]";
    remove(above, 0, "[\n  # about two\n  2,\n  # about three\n  3,\n]");
    remove(above, 1, "[\n  # about one\n  1,\n  # about three\n  3,\n]");
    remove(above, 2, "[\n  # about one\n  1,\n  # about two\n  2,\n]");

    // Comments set apart by a blank line stay.
    let apart = "[ # a\n  # head\n\n  # about one\n  1,\n\n  # rest\n\n  2,\n  # end\n]";
    remove(apart, 0, "[ # a\n  # head\n\n  # rest\n\n  2,\n  # end\n]");
    remove(
        apart,
        1,
        "[ # a\n  # head\n\n  # about one\n  1,\n\n  # rest\n\n  # end\n]",
    );
    edit_array(
        apart,
        |a| {
            a.clear();
            assert!(a.is_empty());
        },
        "[ # a\n  # head\n\n  # rest\n\n  # end\n]",
    );

    // Several values on a line.
    remove(
        "[\n  # pair\n  1, 2, # end\n  3\n]",
        0,
        "[\n  2, # end\n  3\n]",
    );
    remove("[\n  1, 2, # end\n  3\n]", 1, "[\n  1,\n  3\n]");
    remove("[1,\n  2,\n  3]", 0, "[2,\n  3]");
    remove("[1,\n  # about two\n  2]", 0, "[\n  # about two\n  2]");
    remove("[1, 2, ]", 1, "[1, ]");
    remove("[ 1, 2 ]", 1, "[ 1 ]");
    remove("[\n  1,\n]", 0, "[]");
}

#[test]
fn insert_into_array_with_comments() {
    #[track_caller]
    fn insert(input: &str, index: usize, expected: &str) {
        edit_array(input, |a| a.insert_i64(index, 9), expected);
    }

    #[track_caller]
    fn push(input: &str, expected: &str) {
        edit_array(input, |a| a.push_i64(9), expected);
    }

    push("[\n  # about one\n  1]", "[\n  # about one\n  1,\n  9]");
    push("[1, # one\n  2]", "[1, # one\n  2,\n  9]");
    push(
        "[\n  1, # one\n  # end\n]",
        "[\n  1, # one\n  9,\n  # end\n]",
    );
    insert(
        "[\n  1, # one\n  # about two\n  2,\n]",
        1,
        "[\n  1, # one\n  9,\n  # about two\n  2,\n]",
    );
    insert(
        "[ # a\n  # head\n\n  # about one\n  1,\n]",
        0,
        "[ # a\n  # head\n\n  9,\n  # about one\n  1,\n]",
    );

    push("[1, 2, ]", "[1, 2, 9, ]");
    push("[ ]", "[ 9 ]");
    push("[\n  1, 2,\n  3, 4\n]", "[\n  1, 2,\n  3, 4,\n  9\n]");
    push("[\n  1, 2]", "[\n  1, 2, 9]");

    // The comments of an empty array stay before the first value.
    push("[\n  # none\n]", "[\n  # none\n  9\n]");
    push("[ # none\n]", "[ # none\n9\n]");
}

#[test]
fn insert_table() {
    edit(
        "[a]\nx = 1\n\n[a.b]\ny = 2\n\n[c]\n",
        |doc| {
            table(doc, &["a"]).insert_table("d").insert_i64("z", 3);
        },
        "[a]\nx = 1\n\n[a.b]\ny = 2\n\n[a.d]\nz = 3\n\n[c]\n",
    );

    edit(
        "a = 1\n",
        |doc| {
            root(doc).insert_table("my table").insert_i64("b", 2);
        },
        "a = 1\n\n[\"my table\"]\nb = 2\n",
    );

    edit(
        "",
        |doc| {
            root(doc).insert_table("t");
        },
        "[t]\n",
    );

    edit(
        "# c\n",
        |doc| {
            root(doc).insert_table("t").insert_i64("b", 2);
        },
        "# c\n[t]\nb = 2\n",
    );

    edit(
        "x.y = 1\n",
        |doc| {
            table(doc, &["x"]).insert_table("z").insert_i64("w", 2);
        },
        "x.y = 1\n\n[x.z]\nw = 2\n",
    );

    // In the first table of an array, before the next table starts.
    edit(
        "[[p]]\na = 1\n\n[[p]]\na = 2\n",
        |doc| {
            let root = root(doc);
            let p = root.get_into_mut("p").unwrap().into_array_mut().unwrap();
            let mut first = p.get_into_mut(0).unwrap().into_table_mut().unwrap();
            first.insert_table("q").insert_i64("b", 3);
        },
        "[[p]]\na = 1\n\n[p.q]\nb = 3\n\n[[p]]\na = 2\n",
    );
}

#[test]
fn array_of_tables() {
    edit(
        "[[p]]\nn = 1\n\n[[p]]\nn = 2\n",
        |doc| {
            let root = root(doc);
            let mut p = root.get_into_mut("p").unwrap().into_array_mut().unwrap();
            assert!(p.remove(0));
        },
        "[[p]]\nn = 2\n",
    );

    edit(
        "[[ p ]] # first\nn = 1\n\n[p.sub]\nx = 1\n\n[q]\n",
        |doc| {
            let root = root(doc);
            let mut p = root.get_into_mut("p").unwrap().into_array_mut().unwrap();
            p.push_table().insert_i64("n", 2);
            // Scalars cannot be pushed to an array of tables.
            p.push_i64(3);
        },
        "[[ p ]] # first\nn = 1\n\n[p.sub]\nx = 1\n\n[[ p ]]\nn = 2\n\n[q]\n",
    );

    edit(
        "[[p]]\n",
        |doc| {
            let root = root(doc);
            let mut p = root.get_into_mut("p").unwrap().into_array_mut().unwrap();
            p.clear();
            p.push_table().insert_i64("n", 1);
        },
        "[[p]]\nn = 1\n",
    );
}

#[test]
fn ids_stay_valid() {
    let mut doc = toml::from_slice("a = 1\n[t]\nb = 2\n").unwrap();
    let id = doc.as_ref().as_table().unwrap().get("t").unwrap().id();

    root(&mut doc).insert_i64("c", 3);
    doc.value_mut(id)
        .into_table_mut()
        .unwrap()
        .insert_i64("d", 4);

    assert_eq!(doc.to_string(), "a = 1\nc = 3\n[t]\nb = 2\nd = 4\n");
    assert_eq!(
        doc.value(id)
            .as_table()
            .unwrap()
            .get("d")
            .unwrap()
            .to_string(),
        "4"
    );
}

#[test]
fn insert_into_implicit_table_defined_later() {
    edit(
        "[a.b.c]\nx = 1\n\n[a]\ny = 2\n",
        |doc| {
            table(doc, &["a", "b"]).insert_i64("z", 3);
        },
        "[a.b]\nz = 3\n\n[a.b.c]\nx = 1\n\n[a]\ny = 2\n",
    );
}

/// A form of a value which keeps the order of keys.
fn ordered(value: Value<'_>) -> String {
    match value.as_any() {
        Any::Table(table) => {
            let entries = table
                .iter()
                .map(|(k, v)| format!("{k:?}: {}", ordered(v)))
                .collect::<Vec<_>>();
            format!("{{{}}}", entries.join(", "))
        }
        Any::Array(array) => {
            let items = array.iter().map(ordered).collect::<Vec<_>>();
            format!("[{}]", items.join(", "))
        }
        any => format!("{any:?}"),
    }
}

/// Like [`edit`], but the output must also parse back with keys in the
/// same order as the edited document.
#[track_caller]
fn edit_ordered(input: &str, f: impl FnOnce(&mut Document), expected: &str) {
    let mut doc = toml::from_slice(input).unwrap();
    f(&mut doc);
    assert_eq!(doc.to_string(), expected);

    let reparsed = toml::from_slice(expected).unwrap();
    assert_eq!(ordered(doc.as_ref()), ordered(reparsed.as_ref()));
}

fn keys(doc: &mut Document, path: &[&str]) -> Vec<String> {
    table(doc, path)
        .into_ref()
        .iter()
        .map(|(k, _)| k.to_string())
        .collect()
}

#[test]
fn insert_at_root() {
    edit_ordered(
        "# head\na = 1 # one\n\n# about c\nc = 3\n",
        |doc| {
            let mut root = root(doc);
            root.insert_i64_at(1, "b", 2);
            root.insert_string_at(0, "first", "x");
            root.insert_bool_at(99, "last", true);
        },
        "first = \"x\"\n# head\na = 1 # one\nb = 2\n\n# about c\nc = 3\nlast = true\n",
    );
}

#[test]
fn insert_at_header() {
    edit_ordered(
        "[t] # t\n  a = 1\n  c = 3\n\n[u]\n",
        |doc| {
            let mut t = table(doc, &["t"]);
            t.insert_f64_at(0, "z", 0.5);
            t.insert_i64_at(2, "b", 2);
            assert_eq!(keys(doc, &["t"]), ["z", "a", "b", "c"]);
        },
        "[t] # t\n  z = 0.5\n  a = 1\n  b = 2\n  c = 3\n\n[u]\n",
    );
}

#[test]
fn insert_at_dotted() {
    edit_ordered(
        "x.a = 1\ny = 0\nx.c = 3\n",
        |doc| {
            table(doc, &["x"]).insert_i64_at(1, "b", 2);
            assert_eq!(keys(doc, &["x"]), ["a", "b", "c"]);
        },
        "x.a = 1\ny = 0\nx.b = 2\nx.c = 3\n",
    );

    edit_ordered(
        "[t]\nx.a = 1\nx.c.d = 3\n",
        |doc| {
            table(doc, &["t", "x"]).insert_i64_at(1, "b", 2);
            table(doc, &["t", "x"]).insert_i64_at(0, "a0", 0);
        },
        "[t]\nx.a0 = 0\nx.a = 1\nx.b = 2\nx.c.d = 3\n",
    );
}

#[test]
fn insert_at_inline() {
    edit_ordered(
        "t = { a = 1, c = 3 }\n",
        |doc| {
            let mut t = table(doc, &["t"]);
            t.insert_i64_at(1, "b", 2);
            t.insert_i64_at(0, "z", 0);
            t.insert_array_at(99, "arr").push_i64(1);
        },
        "t = { z = 0, a = 1, b = 2, c = 3, arr = [1] }\n",
    );

    edit_ordered(
        "t = { x.a = 1, x.c = 3, y = 4 }\n",
        |doc| {
            table(doc, &["t", "x"]).insert_i64_at(1, "b", 2);
        },
        "t = { x.a = 1, x.b = 2, x.c = 3, y = 4 }\n",
    );
}

#[test]
fn insert_at_existing_key() {
    // A value written as text is replaced where it is.
    edit_ordered(
        "a = 1\nb = 2\nc = 3\n",
        |doc| {
            root(doc).insert_i64_at(0, "c", 4);
            assert_eq!(keys(doc, &[]), ["a", "b", "c"]);
        },
        "a = 1\nb = 2\nc = 4\n",
    );

    // A table is removed first, then inserted at the index.
    edit_ordered(
        "a = 1\nb.x = 2\nc = 3\n",
        |doc| {
            root(doc).insert_i64_at(0, "b", 4);
            assert_eq!(keys(doc, &[]), ["b", "a", "c"]);
        },
        "b = 4\na = 1\nc = 3\n",
    );
}

#[test]
fn insert_before_first_item() {
    #[track_caller]
    fn insert(input: &str, expected: &str) {
        for nl in ["\n", "\r\n"] {
            edit_ordered(
                &input.replace('\n', nl),
                |doc| root(doc).insert_i64_at(0, "k", 1),
                &expected.replace('\n', nl),
            );
        }
    }

    // Comments which a blank line sets apart stay at the top.
    insert(
        "# License\n\n[a]\nx = 1\n",
        "# License\n\nk = 1\n\n[a]\nx = 1\n",
    );
    insert("# License\n\nb = 1\n", "# License\n\nk = 1\nb = 1\n");
    insert(
        "# License\n\n# About a.\n[a]\n",
        "# License\n\nk = 1\n\n# About a.\n[a]\n",
    );
    insert(
        "# License\n\n\n  # About b.\n  b = 1\n",
        "# License\n\n\n  k = 1\n  # About b.\n  b = 1\n",
    );
    insert("# About a.\n[a]\n", "k = 1\n\n# About a.\n[a]\n");
    insert("\nb = 1\n", "\nk = 1\nb = 1\n");

    // So does a header.
    edit(
        "# License\n\n[b]\n",
        |doc| {
            root(doc).insert_table_at(0, "a");
        },
        "# License\n\n[a]\n\n[b]\n",
    );
}

#[test]
fn remove_first_item() {
    #[track_caller]
    fn remove(input: &str, expected: &str) {
        for nl in ["\n", "\r\n"] {
            let input = &input.replace('\n', nl);
            let expected = &expected.replace('\n', nl);

            edit(input, |doc| assert!(root(doc).remove("a")), expected);
            edit(
                input,
                |doc| assert!(root(doc).take_entry("a").is_some()),
                expected,
            );
        }
    }

    remove("  a = 1\n  b = 2\n", "  b = 2\n");
    remove("  a = 1 # a\n\n  # b\n  b = 2\n", "  # b\n  b = 2\n");
    remove("# License\n\n  a = 1\n  b = 2\n", "# License\n\n  b = 2\n");
    remove("\n  a.b = 1\n  a.c = 1\n\tb = 2\n", "\n\tb = 2\n");
    remove("  a = 1\n", "");
}

#[test]
fn insert_table_at() {
    edit_ordered(
        "a = 1\n\n[x]\nk = 1\n\n[x.sub]\nq = 1\n\n[z]\n",
        |doc| {
            root(doc).insert_table_at(2, "y").insert_i64("k", 2);
            assert_eq!(keys(doc, &[]), ["a", "x", "y", "z"]);
            root(doc).insert_table_at(1, "w");
        },
        "a = 1\n\n[w]\n\n[x]\nk = 1\n\n[x.sub]\nq = 1\n\n[y]\nk = 2\n\n[z]\n",
    );

    // Before a key that is a value, the header still goes after the
    // section's lines.
    edit(
        "[t]\na = 1\nb = 2\n",
        |doc| {
            table(doc, &["t"])
                .insert_table_at(1, "s")
                .insert_i64("k", 1);
            assert_eq!(keys(doc, &["t"]), ["a", "s", "b"]);
        },
        "[t]\na = 1\nb = 2\n\n[t.s]\nk = 1\n",
    );

    edit_ordered(
        "t = { a = 1, b = 2 }\n",
        |doc| {
            table(doc, &["t"])
                .insert_table_at(1, "s")
                .insert_i64("k", 1);
        },
        "t = { a = 1, s = { k = 1 }, b = 2 }\n",
    );
}

#[test]
fn insert_table_at_dotted_and_root() {
    // `insert_table` in the root, before a key written as a header.
    edit_ordered(
        "a = 1\n\n[c]\nx = 1\n",
        |doc| {
            root(doc).insert_inline_table_at(1, "b").insert_i64("y", 2);
            root(doc).insert_table_at(2, "bb").insert_i64("z", 3);
        },
        "a = 1\nb = { y = 2 }\n\n[bb]\nz = 3\n\n[c]\nx = 1\n",
    );

    edit_ordered(
        "x.a = 1\n\n[x.c]\nk = 1\n",
        |doc| {
            table(doc, &["x"])
                .insert_table_at(1, "b")
                .insert_i64("k", 2);
            assert_eq!(keys(doc, &["x"]), ["a", "b", "c"]);
        },
        "x.a = 1\n\n[x.b]\nk = 2\n\n[x.c]\nk = 1\n",
    );
}

#[test]
fn array_insert_at() {
    edit_ordered(
        "a = [\n  1,\n  3, # three\n]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.insert_i64(1, 2);
            a.insert_array(0).push_bool(true);
            a.insert_table(99).insert_i64("k", 1);
            a.insert_datetime(
                1,
                Datetime {
                    date: Some(Date {
                        year: 2026,
                        month: 12,
                        day: 3,
                    }),
                    time: None,
                    offset: None,
                },
            );
        },
        "a = [\n  [true],\n  2026-12-03,\n  1,\n  2,\n  3, # three\n  { k = 1 },\n]\n",
    );
}

#[test]
fn array_of_tables_insert_at() {
    edit_ordered(
        "[[t]]\nn = 1\n\n[t.sub]\nx = 1\n\n[[t]]\nn = 3\n",
        |doc| {
            let mut t = root(doc).get_into_mut("t").unwrap().into_array_mut().unwrap();
            t.insert_table(1).insert_i64("n", 2);
            t.insert_table(0).insert_i64("n", 0);
            t.insert_table(99).insert_i64("n", 4);
        },
        "[[t]]\nn = 0\n\n[[t]]\nn = 1\n\n[t.sub]\nx = 1\n\n[[t]]\nn = 2\n\n[[t]]\nn = 3\n\n[[t]]\nn = 4\n",
    );
}

#[test]
fn set_keeps_position() {
    edit_ordered(
        "a = 1\nb.x = 2\nc = 3\n",
        |doc| {
            let mut b = root(doc).get_into_mut("b").unwrap();
            b.set_i64(5);
            assert_eq!(keys(doc, &[]), ["a", "b", "c"]);
        },
        "a = 1\nb = 5\nc = 3\n",
    );
}

#[test]
fn typed_numbers() {
    edit(
        "a = 1\nb = [1]\n",
        |doc| {
            let mut root = root(doc);
            root.get_mut("a").unwrap().set_u32(u32::MAX);
            root.insert_i8("c", i8::MIN);
            root.insert_u16_at(0, "d", u16::MAX);
            root.insert_f32("e", 0.1);
            let mut b = root.get_mut("b").unwrap().into_array_mut().unwrap();
            b.push_i32(i32::MIN);
            b.insert_u8(0, u8::MAX);
            b.push_f32(f32::NEG_INFINITY);
        },
        "d = 65535\na = 4294967295\nb = [255, 1, -2147483648, -inf]\nc = -128\ne = 0.1\n",
    );

    let mut doc = toml::from_slice("a = 1").unwrap();
    let mut a = root(&mut doc).get_into_mut("a").unwrap();
    a.set_f32(1.1);
    assert_eq!(a.as_ref().as_f32(), Some(1.1));
    assert_eq!(doc.to_string(), "a = 1.1");
}

#[test]
fn typed_number_ranges() {
    let doc = toml::from_slice(
        "min = -9223372036854775808\nmax = 9223372036854775807\nneg = -1\n\
         big = 70000\nf = 1e300\ns = 'x'\n",
    )
    .unwrap();
    let root = doc.as_ref().as_table().unwrap();
    let get = |k| root.get(k).unwrap();

    assert_eq!(get("min").as_i128(), Some(i128::from(i64::MIN)));
    assert_eq!(get("min").as_u128(), None);
    assert_eq!(get("min").as_i32(), None);
    assert_eq!(
        get("max").as_u128(),
        Some(u128::from(i64::MAX.unsigned_abs()))
    );
    assert_eq!(get("max").as_u32(), None);
    assert_eq!(get("neg").as_i8(), Some(-1));
    assert_eq!(get("neg").as_u8(), None);
    assert_eq!(get("neg").as_u64(), None);
    assert_eq!(get("big").as_i32(), Some(70000));
    assert_eq!(get("big").as_i16(), None);
    assert_eq!(get("big").as_u16(), None);
    assert_eq!(get("big").as_u32(), Some(70000));
    assert_eq!(get("f").as_f32(), None);
    assert_eq!(get("f").as_f64(), Some(1e300));
    assert_eq!(get("s").as_i8(), None);
    assert_eq!(get("s").as_f32(), None);
}

#[test]
fn array_inline_table() {
    edit_ordered(
        "a = [\n  { x = 1 }, # one\n]\n",
        |doc| {
            let mut a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            a.push_inline_table().insert_i64("x", 3);
            let mut b = a.insert_inline_table(1);
            b.insert_i64("x", 2);
            b.insert_inline_table("y").insert_bool("z", true);
            a.insert_inline_table(0);
        },
        "a = [\n  {},\n  { x = 1 }, # one\n  { x = 2, y = { z = true } },\n  { x = 3 },\n]\n",
    );

    // Inline tables cannot be put into an array of tables, and writing to
    // the returned table does nothing.
    edit(
        "[[t]]\nn = 1\n",
        |doc| {
            let mut t = root(doc)
                .get_into_mut("t")
                .unwrap()
                .into_array_mut()
                .unwrap();
            t.push_inline_table().insert_i64("n", 2);
            t.insert_inline_table(0).insert_i64("n", 0);
            assert_eq!(t.len(), 1);
        },
        "[[t]]\nn = 1\n",
    );
}

#[test]
fn rename_plain_key() {
    edit(
        "# Before.\na = 1 # a\nb = 2\n# After.\nc = 3\n",
        |doc| {
            let mut root = root(doc);
            assert!(root.rename("b", "x y"));
            assert_eq!(keys(doc, &[]), ["a", "x y", "c"]);
        },
        "# Before.\na = 1 # a\n\"x y\" = 2\n# After.\nc = 3\n",
    );
}

#[test]
fn rename_refuses_existing_and_missing() {
    edit(
        "a = 1\nb = 2\n",
        |doc| {
            let mut root = root(doc);
            assert!(!root.rename("a", "b"));
            assert!(!root.rename("x", "y"));
            assert!(root.rename("a", "a"));
        },
        "a = 1\nb = 2\n",
    );
}

#[test]
fn rename_header_table() {
    edit(
        "x = 0\n\n# About t.\n[t] # t\na = 1 # a\n\n# About sub.\n[ t . 'sub' ]\nb = 2\n\n[[t.arr]]\nc = 3\n\n[[t.arr]]\nc = 4\n\n[u]\n",
        |doc| {
            assert!(root(doc).rename("t", "new"));
            assert_eq!(keys(doc, &[]), ["x", "new", "u"]);
        },
        "x = 0\n\n# About t.\n[new] # t\na = 1 # a\n\n# About sub.\n[ new . 'sub' ]\nb = 2\n\n[[new.arr]]\nc = 3\n\n[[new.arr]]\nc = 4\n\n[u]\n",
    );

    // A sub-table renamed under an implicit parent.
    edit(
        "# a\n[repo.\"~/a\"] # a\nurl = \"a\"\n\n[repo.\"~/a\".env]\nx = 1\n\n# b\n[repo.\"~/b\"]\n",
        |doc| {
            assert!(table(doc, &["repo"]).rename("~/a", "~/c"));
            assert_eq!(keys(doc, &["repo"]), ["~/c", "~/b"]);
        },
        "# a\n[repo.\"~/c\"] # a\nurl = \"a\"\n\n[repo.\"~/c\".env]\nx = 1\n\n# b\n[repo.\"~/b\"]\n",
    );
}

#[test]
fn rename_array_of_tables() {
    edit(
        "[[bin]]\nname = \"a\"\n\n[bin.extra]\nx = 1\n\n[[bin]]\nname = \"b\"\n",
        |doc| assert!(root(doc).rename("bin", "example")),
        "[[example]]\nname = \"a\"\n\n[example.extra]\nx = 1\n\n[[example]]\nname = \"b\"\n",
    );
}

#[test]
fn rename_dotted() {
    edit(
        "a.b.c = 1 # c\nx = 0\na.b.d = 2\na.e = 3\n",
        |doc| {
            assert!(table(doc, &["a"]).rename("b", "z"));
            assert_eq!(keys(doc, &["a"]), ["z", "e"]);
        },
        "a.z.c = 1 # c\nx = 0\na.z.d = 2\na.e = 3\n",
    );

    // The renamed table keeps working for later edits.
    edit(
        "[t]\na.b = 1\n",
        |doc| {
            assert!(table(doc, &["t"]).rename("a", "q"));
            table(doc, &["t", "q"]).insert_i64("c", 2);
            assert!(table(doc, &["t", "q"]).remove("b"));
        },
        "[t]\nq.c = 2\n",
    );
}

#[test]
fn rename_inline() {
    edit(
        "t = { a = 1, b.c = 2, b.d = { e = 3 } } # t\n",
        |doc| {
            assert!(table(doc, &["t"]).rename("b", "x"));
            assert!(table(doc, &["t", "x", "d"]).rename("e", "f"));
            assert_eq!(keys(doc, &["t"]), ["a", "x"]);
        },
        "t = { a = 1, x.c = 2, x.d = { f = 3 } } # t\n",
    );

    edit(
        "[p]\nt = { a = 1 }\n",
        |doc| assert!(table(doc, &["p"]).rename("t", "u")),
        "[p]\nu = { a = 1 }\n",
    );
}

#[test]
fn implicit_table() {
    // Only the header of the sub-table is written.
    edit(
        "# Config.\nname = \"x\" # n\n",
        |doc| {
            let mut root = root(doc);
            let mut repo = root.insert_implicit_table("repo");
            repo.insert_table("~/b").insert_string("url", "b");
            repo.insert_table("~/c");
        },
        "# Config.\nname = \"x\" # n\n\n[repo.\"~/b\"]\nurl = \"b\"\n\n[repo.\"~/c\"]\n",
    );

    // Into a document with only comments.
    edit(
        "# Only a comment.\n",
        |doc| {
            root(doc).insert_implicit_table("repo").insert_table("a");
        },
        "# Only a comment.\n[repo.a]\n",
    );

    // Nested implicit tables, and keys after it in its parent.
    edit(
        "[a]\nx = 1\n\n# About c.\n[c]\n",
        |doc| {
            let mut root = root(doc);
            let mut b = root.insert_implicit_table_at(1, "b");
            b.insert_implicit_table("d").insert_table("e");
        },
        "[a]\nx = 1\n\n[b.d.e]\n\n# About c.\n[c]\n",
    );
}

#[test]
fn implicit_table_gets_header() {
    // Once it has a key of its own, before its sub-tables.
    edit(
        "x = 0\n\n# About b.\n[repo.\"~/b\"] # b\nurl = \"b\"\n",
        |doc| {
            table(doc, &["repo"]).insert_bool("default", true);
            table(doc, &["repo"]).insert_i64("n", 1);
        },
        "x = 0\n\n[repo]\ndefault = true\nn = 1\n\n# About b.\n[repo.\"~/b\"] # b\nurl = \"b\"\n",
    );

    // Sub-tables inserted after it keep working.
    edit(
        "",
        |doc| {
            let mut root = root(doc);
            let mut repo = root.insert_implicit_table("repo");
            repo.insert_table("a").insert_i64("x", 1);
            repo.insert_string("default", "a");
            repo.insert_table("b");
        },
        "[repo]\ndefault = \"a\"\n\n[repo.a]\nx = 1\n\n[repo.b]\n",
    );

    // Implicit inside an implicit table.
    edit(
        "[a.b.c]\nx = 1\n",
        |doc| table(doc, &["a", "b"]).insert_i64("y", 2),
        "[a.b]\ny = 2\n\n[a.b.c]\nx = 1\n",
    );

    // A table defined by dotted keys stays dotted.
    edit(
        "a.b = 1\n\n[a.c]\nd = 2\n",
        |doc| table(doc, &["a"]).insert_i64("e", 3),
        "a.b = 1\na.e = 3\n\n[a.c]\nd = 2\n",
    );
}

#[test]
fn implicit_table_crlf() {
    // The comment stays with the header it is before.
    edit(
        "# c\r\n[repo.a]\r\nx = 1\r\n",
        |doc| table(doc, &["repo"]).insert_i64("y", 2),
        "[repo]\r\ny = 2\r\n\r\n# c\r\n[repo.a]\r\nx = 1\r\n",
    );
}

/// Every root or header table of the document, as item ids.
fn header_tables(doc: &Document) -> Vec<toml::Id> {
    fn walk(value: Value<'_>, out: &mut Vec<toml::Id>) {
        match value.as_any() {
            Any::Table(table) => {
                out.push(table.id());

                for (_, v) in table {
                    walk(v, out);
                }
            }
            Any::Array(array) => {
                for v in array {
                    walk(v, out);
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    walk(doc.as_ref(), &mut out);
    out
}

/// Replacing the body of every table with its own text leaves the document
/// unchanged.
#[track_caller]
fn body_identity(input: &str) {
    let doc = toml::from_slice(input).unwrap();

    for id in header_tables(&doc) {
        let mut doc = doc.clone();
        let Some(body) = doc.value(id).as_table().unwrap().body() else {
            continue;
        };

        let mut table = doc.value_mut(id).into_table_mut().unwrap();
        table.replace_body(&body).unwrap();
        assert_eq!(doc.to_string(), input, "body {body:?}");
    }
}

#[track_caller]
fn body_of(input: &str, path: &[&str]) -> Option<String> {
    let mut doc = toml::from_slice(input).unwrap();
    table(&mut doc, path).as_ref().body()
}

#[test]
fn body_text() {
    let input = "# root\na = 1 # a\n\n# About t.\n[t] # header\n# first\nb = 2\nc.d = 3\n\n[t.sub]\ne = 4\n\n[[t.arr]]\nf = 5\n\n# About u.\n[u]\ng = 6\n# trailing\n";

    assert_eq!(body_of(input, &[]).as_deref(), Some("# root\na = 1 # a\n"));
    assert_eq!(
        body_of(input, &["t"]).as_deref(),
        Some("# first\nb = 2\nc.d = 3\n\n[t.sub]\ne = 4\n\n[[t.arr]]\nf = 5\n")
    );
    assert_eq!(body_of(input, &["t", "sub"]).as_deref(), Some("e = 4\n"));
    assert_eq!(
        body_of(input, &["u"]).as_deref(),
        Some("g = 6\n# trailing\n")
    );
    assert_eq!(body_of(input, &["t", "c"]), None);
    assert_eq!(body_of("a = { b = 1 }\n", &["a"]), None);
    assert_eq!(body_of("[a.b]\n", &["a"]), None);

    // CRLF.
    let input = "a = 1\r\n\r\n[t]\r\nb = 2 # b\r\n\r\n[t.s]\r\nc = 3\r\n";
    assert_eq!(body_of(input, &[]).as_deref(), Some("a = 1\r\n"));
    assert_eq!(
        body_of(input, &["t"]).as_deref(),
        Some("b = 2 # b\r\n\r\n[t.s]\r\nc = 3\r\n")
    );

    // A header at the end of the document, with and without a line ending.
    assert_eq!(body_of("[t]", &["t"]).as_deref(), Some(""));
    assert_eq!(body_of("[t] # c", &["t"]).as_deref(), Some(""));
    assert_eq!(body_of("[t]\n", &["t"]).as_deref(), Some(""));
    assert_eq!(body_of("[t]\na = 1", &["t"]).as_deref(), Some("a = 1"));

    // Comments before the first header belong to it.
    assert_eq!(body_of("# c\n[t]\n", &[]).as_deref(), Some(""));
    assert_eq!(body_of("# c\n\n# t\n[t]\n", &[]).as_deref(), Some("# c\n"));
    assert_eq!(
        body_of("[t]\na = 1\n# end of t\n\n\n# u\n[u]\n", &["t"]).as_deref(),
        Some("a = 1\n# end of t\n")
    );
    assert_eq!(
        body_of("[t]\n# end of t\n\n[u]\n", &["t"]).as_deref(),
        Some("# end of t\n")
    );
    assert_eq!(body_of("[t]\n\n# u\n[u]\n", &["t"]).as_deref(), Some(""));
    assert_eq!(body_of("# c\n", &[]).as_deref(), Some("# c\n"));

    // A sub-table after an unrelated table is not part of the body.
    let input = "[t]\na = 1\n\n[u]\n\n[t.s]\nb = 2\n";
    assert_eq!(body_of(input, &["t"]).as_deref(), Some("a = 1\n"));
}

#[test]
fn body_identity_roundtrips() {
    body_identity("");
    body_identity("# only a comment");
    body_identity("a = 1");
    body_identity("[t]");
    body_identity("[t] # c");
    body_identity("# c\n[t]\n");
    body_identity("# c\n\n# t\n[t]\n# end\n\n[u]");
    body_identity("a = 1 # a\n\n# About t.\n[t] # header\n# first\nb = 2\nc.d = 3\n\n[t.sub]\ne = 4\n\n[[t.arr]]\nf = 5\n\n[[t.arr]]\n\n# About u.\n[u]\ng = 6\n# trailing\n");
    body_identity("a = 1\r\n\r\n[t]\r\nb = 2 # b\r\n\r\n[t.s]\r\nc = 3\r\n# end");
    body_identity("[[a]]\nx = 1\n[a.b]\ny = 2\n[[a]]\nx = 3\n");
    body_identity("  [ t . 'q' ]  # c\n  a = 1\n\n  [ t . 'q' . s ]\n");
    body_identity("[t]\na = 1\n\n[u]\n\n[t.s]\nb = 2\n");
    // Bodies which only parse after the header of their table.
    body_identity("[repo.\"~/a\"]\nurl = \"a\"\nrepo = 1\n\n[repo.\"~/a\".env]\nx = 1\n");
    body_identity("[[a]]\na = 1\n[a.b]\nc = 2\n");
}

#[track_caller]
fn replace(input: &str, path: &[&str], text: &str, expected: &str) {
    edit(
        input,
        |doc| {
            let mut t = table(doc, path);
            t.replace_body(text).unwrap();
            assert_eq!(t.as_ref().body().as_deref(), Some(text));
        },
        expected,
    );
}

#[test]
fn replace_body() {
    // Comments are kept around the header, and the new text is verbatim.
    replace(
        "# About t.\n[t] # header\na = 1 # a\n\n# About u.\n[u]\nb = 2\n",
        &["t"],
        "# New.\nx = 'y' # x\n\n[t.s]\nz = 1\n",
        "# About t.\n[t] # header\n# New.\nx = 'y' # x\n\n[t.s]\nz = 1\n\n# About u.\n[u]\nb = 2\n",
    );

    // Sub-tables are replaced with the body.
    replace(
        "[t]\na = 1\n\n[t.s]\nb = 2\n\n[[t.arr]]\n\n[u]\n",
        &["t"],
        "c = 3\n",
        "[t]\nc = 3\n\n[u]\n",
    );

    // Emptied.
    replace(
        "[t]\na = 1\n# c\n\n# u\n[u]\n",
        &["t"],
        "",
        "[t]\n\n# u\n[u]\n",
    );
    replace("[t]\na = 1\n", &["t"], "", "[t]\n");

    // A line ending is added where more follows.
    edit(
        "[t]\na = 1\n\n[u]\n",
        |doc| table(doc, &["t"]).replace_body("b = 2").unwrap(),
        "[t]\nb = 2\n\n[u]\n",
    );

    edit(
        "[t]\r\na = 1\r\n\r\n[u]\r\n",
        |doc| table(doc, &["t"]).replace_body("b = 2").unwrap(),
        "[t]\r\nb = 2\r\n\r\n[u]\r\n",
    );

    // And before it if the header has none.
    edit(
        "[t] # c",
        |doc| table(doc, &["t"]).replace_body("a = 1").unwrap(),
        "[t] # c\na = 1",
    );

    edit(
        "x = 1\r\n[t]",
        |doc| table(doc, &["t"]).replace_body("a = 1\r\n").unwrap(),
        "x = 1\r\n[t]\r\na = 1\r\n",
    );

    // CRLF bodies.
    replace(
        "[t]\r\na = 1\r\n\r\n[u]\r\n",
        &["t"],
        "# c\r\nb = 2\r\n",
        "[t]\r\n# c\r\nb = 2\r\n\r\n[u]\r\n",
    );

    // A body which only parses after the header of its table.
    replace(
        "[repo.\"~/a\"]\nurl = \"a\"\nrepo = 1\n\n[repo.\"~/a\".env]\nx = 1\n\n[u]\n",
        &["repo", "~/a"],
        "repo = 2\n\n[repo.\"~/a\".env]\ny = 2\n",
        "[repo.\"~/a\"]\nrepo = 2\n\n[repo.\"~/a\".env]\ny = 2\n\n[u]\n",
    );

    // The root.
    replace(
        "# c\na = 1\n\n# About t.\n[t]\n",
        &[],
        "# d\nb = 2\n",
        "# d\nb = 2\n\n# About t.\n[t]\n",
    );

    replace(
        "# About t.\n[t]\n",
        &[],
        "a = 1\n",
        "a = 1\n# About t.\n[t]\n",
    );
    replace("# c\n", &[], "a = 1 # a\n", "a = 1 # a\n");

    // An element of an array of tables.
    edit(
        "[[a]]\nx = 1\n\n[[a]]\nx = 2\n",
        |doc| {
            let a = root(doc)
                .get_into_mut("a")
                .unwrap()
                .into_array_mut()
                .unwrap();
            let mut first = a.get_into_mut(0).unwrap().into_table_mut().unwrap();
            first.replace_body("y = 3\n\n[a.s]\nz = 4\n").unwrap();
            first.insert_i64("w", 5);
        },
        "[[a]]\ny = 3\nw = 5\n\n[a.s]\nz = 4\n\n[[a]]\nx = 2\n",
    );

    // A nested header table.
    replace(
        "[t]\na = 1\n\n[t.s] # s\nb = 2\n\n[t.u]\n",
        &["t", "s"],
        "c = 3\n",
        "[t]\na = 1\n\n[t.s] # s\nc = 3\n\n[t.u]\n",
    );
}

#[test]
fn replace_body_errors() {
    #[track_caller]
    fn error(input: &str, path: &[&str], text: &str) -> (toml::ErrorKind, core::ops::Range<usize>) {
        let mut doc = toml::from_slice(input).unwrap();
        let error = table(&mut doc, path).replace_body(text).unwrap_err();
        assert_eq!(doc.to_string(), input);
        (error.kind().clone(), error.span())
    }

    let input = "[t]\na = 1\n\n[u]\n\n[t.s]\nb = 2\n";

    assert_eq!(
        error(input, &["t"], "a = ").0,
        toml::ErrorKind::ExpectedValue
    );
    assert_eq!(
        error(input, &["t"], "a = 1\n[u]\n"),
        (toml::ErrorKind::OutsideTable, 6..9)
    );
    assert_eq!(
        error(input, &["t"], "[t]\n").0,
        toml::ErrorKind::OutsideTable
    );
    assert_eq!(
        error(input, &["t"], "[[t]]\n").0,
        toml::ErrorKind::OutsideTable
    );
    assert_eq!(
        error(input, &["t"], "[t.s]\n").0,
        toml::ErrorKind::DuplicateTable
    );
    assert_eq!(
        error(input, &["t"], "s = 1\n").0,
        toml::ErrorKind::NotATable
    );
    // Spans are within the text when it is parsed after the header.
    assert_eq!(
        error("[a.b]\n", &["a", "b"], "a = 1\n[u]\n"),
        (toml::ErrorKind::OutsideTable, 6..9)
    );
    assert_eq!(
        error("[a.b]\n", &["a", "b"], "a = 1\n[a.b.c]\nx = \n").0,
        toml::ErrorKind::ExpectedValue
    );
    assert_eq!(
        error("[t]\n[t.s.x]\n", &["t", "s"], "a = 1\n").0,
        toml::ErrorKind::NoBody
    );
    assert_eq!(
        error("t = { a = 1 }\n", &["t"], "b = 2\n").0,
        toml::ErrorKind::NoBody
    );
    assert_eq!(
        error("t.a = 1\n", &["t"], "b = 2\n").0,
        toml::ErrorKind::NoBody
    );
}

/// Take the entry at `key` of the table at `path` in `from`, and insert it
/// at `key` of the table at `to_path` in `to`, checking both documents.
#[track_caller]
fn move_entry(
    from: (&str, &[&str]),
    key: &str,
    to: (&str, &[&str]),
    expected_from: &str,
    expected_to: &str,
) {
    let mut entry = None;

    edit(
        from.0,
        |doc| entry = table(doc, from.1).take_entry(key),
        expected_from,
    );

    let entry = entry.unwrap();

    edit(
        to.0,
        |doc| table(doc, to.1).insert_entry(key, &entry).unwrap(),
        expected_to,
    );
}

const REPOS: &str = r#"# Repos.

# About a.
[repo."~/a"] # a
url = "a" # url

# The env.
[repo."~/a".env]
x = 1

[repo."~/b"]
url = "b"
"#;

const MOVED_A: &str = r#"# About a.
[repo."~/a"] # a
url = "a" # url

# The env.
[repo."~/a".env]
x = 1
"#;

const LEFT_B: &str = "# Repos.\n\n[repo.\"~/b\"]\nurl = \"b\"\n";

#[test]
fn move_table_with_comments_and_sub_tables() {
    let implicit = |doc: &mut Document| {
        let entry = toml::from_slice(REPOS)
            .unwrap()
            .as_ref()
            .as_table()
            .and_then(|t| t.get("repo")?.as_table()?.copy_entry("~/a"))
            .unwrap();

        root(doc)
            .insert_implicit_table("repo")
            .insert_entry("~/a", &entry)
            .unwrap();
    };

    edit("", implicit, MOVED_A);
    edit(
        "# Comment only.\n",
        implicit,
        &format!("# Comment only.\n\n{MOVED_A}"),
    );

    move_entry(
        (REPOS, &["repo"]),
        "~/a",
        ("[t]\nx = 1\n\n[repo]\ny = 2\n\n[u]\n", &["repo"]),
        LEFT_B,
        &format!("[t]\nx = 1\n\n[repo]\ny = 2\n\n{MOVED_A}\n[u]\n"),
    );

    move_entry(
        (REPOS, &["repo"]),
        "~/a",
        ("[repo.\"~/c\"]\nurl = \"c\"\n", &["repo"]),
        LEFT_B,
        &format!("[repo.\"~/c\"]\nurl = \"c\"\n\n{MOVED_A}"),
    );
}

#[test]
fn move_plain_key() {
    let from = ("x = 1\n# About a.\na = 2 # a\nb = 3\n", &[][..]);
    let left = "x = 1\nb = 3\n";

    move_entry(from, "a", ("", &[]), left, "# About a.\na = 2 # a\n");
    move_entry(
        from,
        "a",
        ("# Comment only.\n", &[]),
        left,
        "# Comment only.\n# About a.\na = 2 # a\n",
    );
    move_entry(
        from,
        "a",
        ("y = 0\n\n[t]\nz = 1\n", &[]),
        left,
        "y = 0\n# About a.\na = 2 # a\n\n[t]\nz = 1\n",
    );
    move_entry(
        from,
        "a",
        ("[t]\n  z = 1 # z\n\n[u]\n", &["t"]),
        left,
        "[t]\n  z = 1 # z\n# About a.\na = 2 # a\n\n[u]\n",
    );
}

#[test]
fn move_inline_table() {
    let from = (
        "x = 1\n\n# About a.\na = { b = 1, c = [1, 2] } # a\n\n[t]\n",
        &[][..],
    );
    let left = "x = 1\n\n[t]\n";
    let moved = "# About a.\na = { b = 1, c = [1, 2] } # a\n";

    move_entry(from, "a", ("", &[]), left, moved);
    move_entry(
        from,
        "a",
        ("# Comment only.\n", &[]),
        left,
        &format!("# Comment only.\n{moved}"),
    );
    move_entry(
        from,
        "a",
        ("[t]\nz = 1\n\n[u]\n", &["t"]),
        left,
        &format!("[t]\nz = 1\n{moved}\n[u]\n"),
    );
    move_entry(
        from,
        "a",
        ("t = { z = 1 }\n", &["t"]),
        left,
        "t = { z = 1, a = { b = 1, c = [1, 2] } }\n",
    );
}

#[test]
fn move_dotted_keys() {
    move_entry(
        ("a.b = 1\nx = 0\n# c\na.c = 2 # c\n", &[]),
        "a",
        ("[t]\ny = 1\n", &["t"]),
        "x = 0\n",
        "[t]\ny = 1\na.b = 1\n# c\na.c = 2 # c\n",
    );

    move_entry(
        ("t = { a = 1, b.c = 2, b.d = 3 }\n", &["t"]),
        "b",
        ("x = 0\n\n[u]\n", &[]),
        "t = { a = 1 }\n",
        "x = 0\nb.c = 2\nb.d = 3\n\n[u]\n",
    );

    move_entry(
        ("a.b = 1\n\n[a.c]\nd = 2\n", &[]),
        "a",
        ("x = 0\n\n[t]\n", &["t"]),
        "",
        "x = 0\n\n[t]\na.b = 1\n\n[t.a.c]\nd = 2\n",
    );
}

#[test]
fn move_array_of_tables_and_split_sections() {
    move_entry(
        ("[[a]]\nb = 1\n\n[x]\n\n# second\n[[a]]\nb = 2\n", &[]),
        "a",
        ("[t]\n", &["t"]),
        "[x]\n",
        "[t]\n\n[[t.a]]\nb = 1\n\n# second\n[[t.a]]\nb = 2\n",
    );

    move_entry(
        ("[t]\na = 1\n\n[u]\n\n[t.sub]\nb = 2\n", &[]),
        "t",
        ("z = 0\n", &[]),
        "[u]\n",
        "z = 0\n\n[t]\na = 1\n\n[t.sub]\nb = 2\n",
    );
}

#[test]
fn move_entry_crlf() {
    move_entry(
        ("a = 1\r\n# c\r\nb = '''\r\nx\r\n'''\r\n", &[]),
        "b",
        ("[t]\n", &["t"]),
        "a = 1\r\n",
        "[t]\n# c\nb = '''\nx\n'''\n",
    );

    move_entry(
        ("[t] # t\nb = 1\n", &[]),
        "t",
        ("x = 0\r\n", &[]),
        "",
        "x = 0\r\n\r\n[t] # t\r\nb = 1\r\n",
    );
}

#[test]
fn insert_entry_replaces_and_renames() {
    let entry = toml::from_slice("[t] # t\nb = 1\n\n[t.c]\n")
        .unwrap()
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("t"))
        .unwrap();

    edit(
        "x = 0\nu = 5\n",
        |doc| root(doc).insert_entry("u", &entry).unwrap(),
        "x = 0\n\n[u] # t\nb = 1\n\n[u.c]\n",
    );

    edit(
        "[a]\n\n[b]\n",
        |doc| root(doc).insert_entry_at(1, "new", &entry).unwrap(),
        "[a]\n\n[new] # t\nb = 1\n\n[new.c]\n\n[b]\n",
    );
}

#[test]
fn take_and_insert_entry_round_trip() {
    let input = "a = 1 # a\n\n# About t.\n[t]\nb = 2\n\n[t.c]\nd = 3\n\n[u]\n";

    for (n, key) in ["a", "t", "u"].into_iter().enumerate() {
        edit(
            input,
            |doc| {
                let entry = root(doc).take_entry(key).unwrap();
                root(doc).insert_entry_at(n, key, &entry).unwrap();
            },
            input,
        );
    }
}

#[test]
fn insert_entry_errors() {
    let entry = toml::from_slice("[t]\nb = 1\n")
        .unwrap()
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("t"))
        .unwrap();

    let mut doc = toml::from_slice("i = { x = 1 }\n").unwrap();
    let error = table(&mut doc, &["i"])
        .insert_entry("t", &entry)
        .unwrap_err();
    assert_eq!(*error.kind(), toml::ErrorKind::InlineHeaders);
    assert_eq!(doc.to_string(), "i = { x = 1 }\n");

    // An existing key is replaced with everything written for it.
    let mut doc = toml::from_slice("[a]\n\n[a.t]\nx = 1\n\n[a.t.v]\n").unwrap();
    assert!(table(&mut doc, &["a"]).take_entry("missing").is_none());
    let entry = toml::from_slice("[t.u]\n").unwrap();
    let entry = entry
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("t"))
        .unwrap();
    table(&mut doc, &["a"]).insert_entry("t", &entry).unwrap();
    assert_eq!(doc.to_string(), "[a]\n\n[a.t.u]\n");
}

#[test]
fn replace_last_key_of_dotted_table() {
    let input = "a.b.c = 1 # c\nz = 1\n";

    // The line stays where it is, whether set through the table or the value.
    edit_ordered(
        input,
        |doc| table(doc, &["a"]).insert_i64("b", 5),
        "a.b = 5 # c\nz = 1\n",
    );
    edit_ordered(
        input,
        |doc| table(doc, &["a"]).get_mut("b").unwrap().set_i64(5),
        "a.b = 5 # c\nz = 1\n",
    );
    edit_ordered(
        "# First.\n'a' . \"b\" . c = 1\na.b.d = 2\nz = 1\n",
        |doc| {
            table(doc, &["a"])
                .insert_inline_table("b")
                .insert_i64("x", 5);
        },
        "# First.\n'a' . \"b\" = { x = 5 }\nz = 1\n",
    );
    edit_ordered(
        "[t]\nx = { a.b.c = 1, a.b.d = 2, z = 1 }\n",
        |doc| table(doc, &["t", "x", "a"]).insert_i64("b", 5),
        "[t]\nx = { a.b = 5, z = 1 }\n",
    );

    // Lines and headers are both replaced.
    edit_ordered(
        "a.b.c = 1\nz = 1\n\n[a.b.d]\nx = 1\n",
        |doc| table(doc, &["a"]).insert_i64("b", 5),
        "a.b = 5\nz = 1\n",
    );

    // Next to the other keys of the table if it has any.
    edit(
        "a.b.c = 1\nz = 1\na.d = 2\ny = 1\n",
        |doc| {
            table(doc, &["a"]).insert_i64("b", 5);
            assert_eq!(keys(doc, &["a"]), ["d", "b"]);
        },
        "z = 1\na.d = 2\na.b = 5\ny = 1\n",
    );
}

#[test]
fn replace_last_key_with_table() {
    edit(
        "a.b.c = 1\nz = 1\n",
        |doc| table(doc, &["a"]).insert_table("b").insert_i64("x", 5),
        "z = 1\n\n[a.b]\nx = 5\n",
    );
    edit(
        "[a.b]\ny = 1\n\n[z]\n",
        |doc| table(doc, &["a"]).insert_table("b").insert_i64("x", 5),
        "[a.b]\nx = 5\n\n[z]\n",
    );
    edit(
        "[a.b]\ny = 1\n\n[z]\n",
        |doc| table(doc, &["a"]).insert_i64("b", 5),
        "[a]\nb = 5\n\n[z]\n",
    );
    edit(
        "a.b.c = 1\n",
        |doc| {
            table(doc, &["a"])
                .insert_implicit_table("b")
                .insert_i64("x", 5);
        },
        "[a.b]\nx = 5\n",
    );
    edit(
        "t = { a.b.c = 1 }\n",
        |doc| {
            table(doc, &["t", "a"]).insert_table("b").insert_i64("x", 5);
        },
        "t = { a.b = { x = 5 } }\n",
    );
}

#[test]
fn move_last_key_within_table() {
    let rename = |doc: &mut Document, path: &[&str]| {
        let mut table = table(doc, path);
        let entry = table.take_entry("a").unwrap();
        table.insert_entry("b", &entry).unwrap();
        assert!(table.contains_key("b"));
    };

    edit(
        "[repo.a]\nx = 1\n\n[z]\n",
        |doc| rename(doc, &["repo"]),
        "[z]\n\n[repo.b]\nx = 1\n",
    );
    edit(
        "repo.a = 1 # a\n",
        |doc| rename(doc, &["repo"]),
        "repo.b = 1 # a\n",
    );
    edit(
        "t = { x.y.a = 1 }\n",
        |doc| rename(doc, &["t", "x", "y"]),
        "t = { x.y.b = 1 }\n",
    );

    // Replacing the last key.
    let entry = toml::from_slice("k = 2\n")
        .unwrap()
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("k"))
        .unwrap();

    edit(
        "a.b.c = 1\nz = 1\n",
        |doc| table(doc, &["a"]).insert_entry("b", &entry).unwrap(),
        "a.b = 2\nz = 1\n",
    );
    edit(
        "[t]\nx = { a.b.c = 1, z = 1 }\n",
        |doc| {
            table(doc, &["t", "x", "a"])
                .insert_entry("b", &entry)
                .unwrap();
        },
        "[t]\nx = { a.b = 2, z = 1 }\n",
    );

    // Its comments are replaced too, but not those set apart from it.
    let entry = toml::from_slice("# new\nk = 2 # two\n")
        .unwrap()
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("k"))
        .unwrap();

    for line in ["a.b = 1", "a.b.c = 1", "a.b.c = 1 # one\na.b.d = 1"] {
        edit(
            &format!("y = 1 # y\n\n# apart\n\n# old\n{line} # c\n# z\nz = 1\n"),
            |doc| table(doc, &["a"]).insert_entry("b", &entry).unwrap(),
            "y = 1 # y\n\n# apart\n\n# new\na.b = 2 # two\n# z\nz = 1\n",
        );
    }
}

#[test]
fn insert_entry_error_after_take() {
    let headers = toml::from_slice("[t]\nb = 1\n")
        .unwrap()
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("t"))
        .unwrap();

    // The emptied table is not attached again by an entry which does not fit.
    let mut doc = toml::from_slice("t = { x.a = 1, y = 2 }\n").unwrap();
    let mut x = table(&mut doc, &["t", "x"]);
    let entry = x.take_entry("a").unwrap();
    let error = x.insert_entry("b", &headers).unwrap_err();
    assert_eq!(*error.kind(), toml::ErrorKind::InlineHeaders);
    x.insert_entry("b", &entry).unwrap();
    assert_eq!(doc.to_string(), "t = { y = 2, x.b = 1 }\n");
}

#[test]
fn push_into_emptied_array_of_tables() {
    fn array<'a>(doc: &'a mut Document, path: &[&str], index: usize) -> toml::ArrayMut<'a> {
        let a = table(doc, path).get_into_mut("a").unwrap();
        let a = a.into_array_mut().unwrap().get_into_mut(index).unwrap();
        let b = a.into_table_mut().unwrap().get_into_mut("b").unwrap();
        b.into_array_mut().unwrap()
    }

    // It is written in the element it is in.
    let input = "[[a]]\n[[a.b]]\nx = 1\n[[a]]\ny = 2\n";
    let expected = "[[a]]\n\n[[a.b]]\nz = 3\n[[a]]\ny = 2\n";

    edit_ordered(
        input,
        |doc| {
            let mut b = array(doc, &[], 0);
            b.clear();
            b.push_table().insert_i64("z", 3);
        },
        expected,
    );
    edit_ordered(
        input,
        |doc| {
            let mut b = array(doc, &[], 0);
            assert!(b.remove(0));
            b.push_table().insert_i64("z", 3);
        },
        expected,
    );

    // After the other sections of the element, before later keys.
    edit_ordered(
        "[[t.a]]\n[t.a.c]\nx = 1\n[[t.a.b]]\n[t.a.d]\n\n[[t.a]]\n",
        |doc| {
            let mut b = array(doc, &["t"], 0);
            b.clear();
            b.push_table().insert_i64("z", 3);
            b.push_table().insert_i64("z", 4);
        },
        "[[t.a]]\n[t.a.c]\nx = 1\n\n[[t.a.b]]\nz = 3\n\n[[t.a.b]]\nz = 4\n[t.a.d]\n\n[[t.a]]\n",
    );

    // A top-level array keeps its place too.
    edit_ordered(
        "x = 1\n\n[[p]]\n\n[q]\n",
        |doc| {
            let p = root(doc).get_into_mut("p").unwrap();
            let mut p = p.into_array_mut().unwrap();
            p.clear();
            p.push_table().insert_i64("z", 3);
        },
        "x = 1\n\n[[p]]\nz = 3\n\n[q]\n",
    );
}

/// Make every kind of edit through the table with the given identifier.
fn edit_through(doc: &mut Document, id: toml::Id) {
    let entry = toml::from_slice("k = 2\n")
        .unwrap()
        .as_ref()
        .as_table()
        .and_then(|t| t.copy_entry("k"))
        .unwrap();

    let mut value = doc.value_mut(id);
    let mut table = value.as_table_mut().unwrap();

    table.insert_i64("c", 1);
    table.insert_table("c").insert_i64("d", 1);
    table.insert_inline_table("c").insert_i64("d", 1);
    table.insert_implicit_table("c").insert_i64("d", 1);
    assert!(!table.rename("b", "c"));
    assert!(table.take_entry("b").is_none());
    let error = table.insert_entry("c", &entry).unwrap_err();
    assert_eq!(*error.kind(), toml::ErrorKind::RemovedTable);
    assert!(!table.remove("b"));
    table.clear();
    value.set_i64(1);
}

#[test]
fn removed_table_is_not_edited() {
    let id_of = |doc: &mut Document, path: &[&str]| table(doc, path).id();

    for input in [
        "a.b = 1\nz = 1\n",
        "a.b.x = 1\nz = 1\n",
        "z = 1\n[a]\nb = 1\n",
        "z = 1\n[a.b]\nx = 1\n",
    ] {
        edit(
            input,
            |doc| {
                let id = id_of(doc, &["a"]);
                assert!(root(doc).remove("a"));
                edit_through(doc, id);
            },
            "z = 1\n",
        );
        edit(
            input,
            |doc| {
                let id = id_of(doc, &["a"]);
                root(doc).insert_i64("a", 5);
                edit_through(doc, id);
            },
            "z = 1\na = 5\n",
        );
        edit(
            input,
            |doc| {
                let id = id_of(doc, &["a"]);
                root(doc).insert_table("a").insert_i64("b", 5);
                edit_through(doc, id);
            },
            "z = 1\n\n[a]\nb = 5\n",
        );
    }

    // A table inside of the removed one.
    edit(
        "a.b.c = 1\nz = 1\n",
        |doc| {
            let id = id_of(doc, &["a", "b"]);
            assert!(root(doc).remove("a"));
            edit_through(doc, id);
        },
        "z = 1\n",
    );
}

#[test]
fn emptied_table_is_attached_unless_replaced() {
    let emptied = |doc: &mut Document| {
        let mut y = table(doc, &["x", "y"]);
        y.clear();
        y.id()
    };

    let insert = |doc: &mut Document, id| {
        let mut y = doc.value_mut(id).into_table_mut().unwrap();
        y.insert_i64("w", 2);
    };

    edit(
        "x.y.z = 1\n",
        |doc| {
            let id = emptied(doc);
            root(doc).insert_implicit_table("x").insert_table("q");
            insert(doc, id);
        },
        "x.y.w = 2\n\n[x.q]\n",
    );
    edit(
        "x.y.z = 1\n",
        |doc| {
            let id = emptied(doc);
            root(doc).insert_table("x").insert_i64("a", 1);
            insert(doc, id);
        },
        "[x]\na = 1\n",
    );
    edit(
        "x.y.z = 1\n",
        |doc| {
            let id = emptied(doc);
            root(doc).insert_inline_table("x").insert_i64("a", 1);
            insert(doc, id);
        },
        "x = { a = 1 }\n",
    );
    edit(
        "x.q = 1\nx.y.z = 1\n",
        |doc| {
            let id = emptied(doc);
            table(doc, &["x"]).insert_i64("y", 5);
            insert(doc, id);
        },
        "x.q = 1\nx.y = 5\n",
    );
}

#[test]
fn emptied_parents_are_attached_again() {
    for (input, expected) in [
        ("[a.b.c]\n", "[a]\ny = 2\n\n[a.b]\nx = 1\n"),
        ("a.b.c = 1\n", "a.b.x = 1\na.y = 2\n"),
        ("t = { a.b.c = 1 }\n", "t = { a.b.x = 1, a.y = 2 }\n"),
    ] {
        edit(
            input,
            |doc| {
                let path: &[&str] = if input.starts_with('t') { &["t"] } else { &[] };
                let mut outer = table(doc, path);
                let mut a = outer.get_mut("a").unwrap().into_table_mut().unwrap();
                let outer_id = a.id();
                let mut b = a.get_mut("b").unwrap().into_table_mut().unwrap();
                let inner_id = b.id();
                b.clear();

                let mut b = doc.value_mut(inner_id).into_table_mut().unwrap();
                b.insert_i64("x", 1);
                let mut a = doc.value_mut(outer_id).into_table_mut().unwrap();
                a.insert_i64("y", 2);
            },
            expected,
        );
    }
}

#[test]
fn emptied_table_follows_its_parent() {
    let emptied = |doc: &mut Document, path: &[&str]| {
        let mut table = table(doc, path);
        table.clear();
        table.id()
    };

    let insert = |doc: &mut Document, id| {
        let mut table = doc.value_mut(id).into_table_mut().unwrap();
        table.insert_i64("w", 2);
    };

    // The parent is renamed.
    edit(
        "x.q = 1\nx.y.z = 1\n",
        |doc| {
            let id = emptied(doc, &["x", "y"]);
            assert!(root(doc).rename("x", "r"));
            insert(doc, id);
        },
        "r.q = 1\nr.y.w = 2\n",
    );

    // Another table takes the place of the parent, and is renamed.
    edit(
        "x.y.z = 1\n",
        |doc| {
            let id = emptied(doc, &["x", "y"]);
            root(doc).insert_implicit_table("x").insert_table("q");
            assert!(root(doc).rename("x", "r"));
            insert(doc, id);
        },
        "r.y.w = 2\n\n[r.q]\n",
    );

    // Another table takes the place of the parent, and gets a header.
    edit(
        "x.y.z = 1\n",
        |doc| {
            let id = emptied(doc, &["x", "y"]);
            root(doc).insert_implicit_table("x").insert_i64("q", 1);
            insert(doc, id);
        },
        "[x]\nq = 1\ny.w = 2\n",
    );

    // Another table takes the place of the parent, and is removed.
    edit(
        "x.y.z = 1\n",
        |doc| {
            let id = emptied(doc, &["x", "y"]);
            root(doc).insert_implicit_table("x").insert_i64("q", 1);
            assert!(root(doc).remove("x"));
            insert(doc, id);
        },
        "",
    );
}

#[test]
fn inline_table_id() {
    let id_of = |doc: &Document| {
        let root = doc.as_ref().as_table().unwrap();
        let x = root.get("x").unwrap();
        let id = x.as_table().unwrap().id();
        assert_eq!(id, x.id());
        id
    };

    edit(
        "x = { a = 1 } # x\n",
        |doc| {
            let id = id_of(doc);
            assert_eq!(table(doc, &["x"]).id(), id);
            assert_eq!(doc.value(id).to_string(), "{ a = 1 }");
            assert_eq!(doc.span(id), Some(4..13));
            doc.value_mut(id).set_i64(5);
            assert!(doc.value(id).as_table().is_none());
        },
        "x = 5 # x\n",
    );

    // It refers to what the value is replaced with.
    edit(
        "x = { a = 1 }\n",
        |doc| {
            let id = id_of(doc);
            root(doc).insert_inline_table("x").insert_i64("b", 1);
            let mut x = doc.value_mut(id).into_table_mut().unwrap();
            x.insert_i64("b", 2);
        },
        "x = { b = 2 }\n",
    );

    edit(
        "x = { a = 1 }\ny = 1\n",
        |doc| {
            let id = id_of(doc);
            assert!(root(doc).remove("x"));
            let mut x = doc.value_mut(id).into_table_mut().unwrap();
            x.insert_i64("b", 2);
        },
        "y = 1\n",
    );
}

#[test]
fn insert_string_with_kind() {
    use crate::toml::StringKind::{Basic, Literal, MultilineBasic, MultilineLiteral};

    edit_ordered(
        "a = '''\nx''' # a\nb = 1\r\nc = []\n",
        |doc| {
            let mut root = root(doc);
            // The newline after the opening quotes is kept.
            assert_eq!(
                root.insert_string_with("a", "y", MultilineBasic),
                MultilineBasic
            );
            assert_eq!(root.insert_string_with_at(1, "n", "z", Literal), Literal);
            assert_eq!(
                root.insert_string_with("b", "'''", MultilineLiteral),
                MultilineBasic
            );

            let mut c = root.get_into_mut("c").unwrap().into_array_mut().unwrap();
            assert_eq!(c.push_string_with("\n", Literal), Basic);
            assert_eq!(c.insert_string_with(0, "x", Literal), Literal);
        },
        "a = \"\"\"\ny\"\"\" # a\nn = 'z'\nb = \"\"\"'''\"\"\"\r\nc = ['x', \"\\n\"]\n",
    );
}

#[test]
fn insert_table_array() {
    // It replaces what is at the key.
    edit_ordered(
        "a = 1\n\n[b]\nx = 1\n\n[c]\n",
        |doc| {
            let mut root = root(doc);
            let mut a = root.insert_table_array_at(0, "a");
            assert!(a.is_empty());
            a.push_i64(1);
            assert!(a.is_empty());
            a.push_table().insert_i64("x", 2);
            a.insert_table(0).insert_i64("x", 1);
        },
        "[[a]]\nx = 1\n\n[[a]]\nx = 2\n\n[b]\nx = 1\n\n[c]\n",
    );

    // Without tables it has no text.
    let mut doc = toml::from_slice("[a]\nx = 1\n").unwrap();
    assert!(root(&mut doc).insert_table_array("a").is_empty());
    assert_eq!(doc.to_string(), "");

    // Inside of tables with a header, dotted keys and braces.
    edit_ordered(
        "[t]\nx.y = 1\n\n[u]\n",
        |doc| {
            let mut t = table(doc, &["t"]);
            t.insert_table_array("a").push_table().insert_i64("k", 1);
            let mut x = table(doc, &["t", "x"]);
            x.insert_table_array("b").push_table().insert_i64("k", 2);
        },
        "[t]\nx.y = 1\n\n[[t.x.b]]\nk = 2\n\n[[t.a]]\nk = 1\n\n[u]\n",
    );
    edit_ordered(
        "t = { a = 1 }\n",
        |doc| {
            let mut t = table(doc, &["t"]);
            let mut b = t.insert_table_array_at(0, "b");
            b.push_table().insert_i64("k", 1);
            b.push_table().insert_i64("k", 2);
        },
        "t = { b = [{ k = 1 }, { k = 2 }], a = 1 }\n",
    );
}
