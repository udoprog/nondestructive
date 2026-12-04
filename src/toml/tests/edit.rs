use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::toml::{self, Any, Date, Datetime, Document, TableMut, Value};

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
    edit(
        "a = 1\n",
        |doc| {
            root(doc).get_mut("a").unwrap().set_datetime(Datetime {
                date: None,
                time: None,
                offset: None,
            });
        },
        "a = 1\n",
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
        "a = [\n  # first\n  0,\n  1,\n]\n",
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
