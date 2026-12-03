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
    edit("\n# end\n", insert, "c = 3\n# end\n");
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

    // A table only created by the header of a sub-table.
    edit(
        "[a.b]\nc = 1\n",
        |doc| table(doc, &["a"]).insert_i64("d", 2),
        "a.d = 2\n\n[a.b]\nc = 1\n",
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
        "[a.b.c]\nx = 1\n\n[a]\ny = 2\nb.z = 3\n",
    );
}
