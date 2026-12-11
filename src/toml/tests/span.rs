use alloc::string::{String, ToString};

use crate::toml::{self, Document, Table, Value};

fn root(doc: &Document) -> Table<'_> {
    doc.as_ref().as_table().unwrap()
}

/// The value at a path of keys and array indexes, like `a.0.b`.
#[track_caller]
fn at<'a>(doc: &'a Document, path: &str) -> Value<'a> {
    let mut value = doc.as_ref();

    for part in path.split('.') {
        value = match part.parse::<usize>() {
            Ok(n) => value.as_array().unwrap().get(n).unwrap(),
            Err(_) => value.as_table().unwrap().get(part).unwrap(),
        };
    }

    value
}

/// The text the value at `path` spans.
#[track_caller]
fn text(doc: &Document, path: &str) -> String {
    let text = doc.to_string();
    let span = doc.span(at(doc, path).id()).unwrap();
    text[span].into()
}

/// The text `key` spans in the table at `path`, or the root if empty.
#[track_caller]
fn key(doc: &Document, path: &str, key: &str) -> String {
    let text = doc.to_string();

    let table = match path {
        "" => root(doc),
        path => at(doc, path).as_table().unwrap(),
    };

    let span = table.key_span(key).unwrap();
    text[span].into()
}

#[test]
fn scalars() {
    let doc = toml::from_slice(
        "s = \"é\\t\" # c\nl = 'x'\nm = '''\na\n'''\ni = 0x2a\nf = -1.5e3\nb = true\nd = 1979-05-27T07:32:00Z\n",
    )
    .unwrap();

    assert_eq!(text(&doc, "s"), "\"é\\t\"");
    assert_eq!(text(&doc, "l"), "'x'");
    assert_eq!(text(&doc, "m"), "'''\na\n'''");
    assert_eq!(text(&doc, "i"), "0x2a");
    assert_eq!(text(&doc, "f"), "-1.5e3");
    assert_eq!(text(&doc, "b"), "true");
    assert_eq!(text(&doc, "d"), "1979-05-27T07:32:00Z");
}

#[test]
fn nested() {
    let doc = toml::from_slice(
        "a = [ 1, [2, 3], ] # c\n\
         refs = [{ url = 'x' }, { url = 'y' }, { url = \"z\", n = 1 }]\n\
         values = { harm = 3, help = { deep = [true] } }\n",
    )
    .unwrap();

    assert_eq!(text(&doc, "a"), "[ 1, [2, 3], ]");
    assert_eq!(text(&doc, "a.0"), "1");
    assert_eq!(text(&doc, "a.1"), "[2, 3]");
    assert_eq!(text(&doc, "a.1.1"), "3");
    assert_eq!(text(&doc, "refs.2"), "{ url = \"z\", n = 1 }");
    assert_eq!(text(&doc, "refs.2.url"), "\"z\"");
    assert_eq!(text(&doc, "refs.2.n"), "1");
    assert_eq!(
        text(&doc, "values"),
        "{ harm = 3, help = { deep = [true] } }"
    );
    assert_eq!(text(&doc, "values.harm"), "3");
    assert_eq!(text(&doc, "values.help.deep.0"), "true");

    // The logical table of an inline table spans its text.
    let values = at(&doc, "values").as_table().unwrap();
    let text = doc.to_string();
    assert_eq!(
        &text[values.span().unwrap()],
        "{ harm = 3, help = { deep = [true] } }"
    );
}

#[test]
fn header_tables() {
    let doc = toml::from_slice(
        "x = 1\n\n# About a.\n[a] # a\nb = 1 # b\nc.d = 2\n\n[a.sub]\ne = 3\n\n[empty]\n\n[[rows]]\nn = 1\n# Trailing.\n\n[other]\n[[rows]]\nn = 2\n",
    )
    .unwrap();

    assert_eq!(text(&doc, "a"), "[a] # a\nb = 1 # b\nc.d = 2");
    assert_eq!(text(&doc, "a.sub"), "[a.sub]\ne = 3");
    assert_eq!(text(&doc, "empty"), "[empty]");
    assert_eq!(text(&doc, "rows.0"), "[[rows]]\nn = 1");
    assert_eq!(text(&doc, "rows.1"), "[[rows]]\nn = 2");
    assert_eq!(
        text(&doc, "rows"),
        "[[rows]]\nn = 1\n# Trailing.\n\n[other]\n[[rows]]\nn = 2"
    );
    assert_eq!(text(&doc, "rows.1.n"), "2");
}

#[test]
fn dotted_tables() {
    let doc = toml::from_slice(
        "a.b = 1 # b\nx = 0\na.c.d = 2\n\n[t]\ni = { p.q = 1, r = 2, p.s = 3 }\n\n[u.v]\nw = 1\n\n[u.y]\n",
    )
    .unwrap();

    assert_eq!(text(&doc, "a"), "a.b = 1 # b\nx = 0\na.c.d = 2");
    assert_eq!(text(&doc, "a.c"), "a.c.d = 2");
    assert_eq!(text(&doc, "t.i.p"), "p.q = 1, r = 2, p.s = 3");
    assert_eq!(text(&doc, "t.i.p.s"), "3");
    // Only written through the headers of its sub-tables.
    assert_eq!(text(&doc, "u"), "[u.v]\nw = 1\n\n[u.y]");
}

#[test]
fn root_spans_document() {
    let input = "# c\na = [1, { b = 'x' }]\n[t]\nc = 1.5\n[[r]]\n\n";
    let doc = toml::from_slice(input).unwrap();
    assert_eq!(doc.span(doc.as_ref().id()), Some(0..input.len()));

    let empty = toml::from_slice("").unwrap();
    assert_eq!(empty.span(empty.as_ref().id()), Some(0..0));
}

#[test]
fn keys() {
    let doc = toml::from_slice(
        "plain = 1\n\"quoted key\" = 2\n'lit' = 3\na . \"b.c\" . d = 4\n\
         i = { k = 1, \"q k\" = 2, x.y = 3 }\n\
         [t]\nn = 1\n[t.'sub']\n[[rows]]\nm = 1\n[[rows]]\nm = 2\n[imp.lic.it]\n",
    )
    .unwrap();

    assert_eq!(key(&doc, "", "plain"), "plain");
    assert_eq!(key(&doc, "", "quoted key"), "\"quoted key\"");
    assert_eq!(key(&doc, "", "lit"), "'lit'");
    assert_eq!(key(&doc, "", "a"), "a");
    assert_eq!(key(&doc, "a", "b.c"), "\"b.c\"");
    let bc = at(&doc, "a").as_table().unwrap().get("b.c").unwrap();
    let span = bc.as_table().unwrap().key_span("d").unwrap();
    assert_eq!(&doc.to_string()[span], "d");
    assert_eq!(key(&doc, "", "i"), "i");
    assert_eq!(key(&doc, "i", "k"), "k");
    assert_eq!(key(&doc, "i", "q k"), "\"q k\"");
    assert_eq!(key(&doc, "i", "x"), "x");
    assert_eq!(key(&doc, "i.x", "y"), "y");
    assert_eq!(key(&doc, "", "t"), "t");
    assert_eq!(key(&doc, "t", "n"), "n");
    assert_eq!(key(&doc, "t", "sub"), "'sub'");
    assert_eq!(key(&doc, "", "rows"), "rows");
    assert_eq!(key(&doc, "", "imp"), "imp");
    assert_eq!(key(&doc, "imp", "lic"), "lic");
    assert_eq!(key(&doc, "imp.lic", "it"), "it");

    let text = doc.to_string();
    let second = at(&doc, "rows.1").as_table().unwrap();
    let span = second.key_span("m").unwrap();
    assert_eq!(&text[span.clone()], "m");
    assert_eq!(&text[span.start..], "m = 2\n[imp.lic.it]\n");

    assert_eq!(root(&doc).key_span("missing"), None);
}

#[test]
fn after_edits() {
    let mut doc = toml::from_slice("a = 1\nb = { c = [1, 'x'] }\n[t]\nd = 2\n").unwrap();

    {
        let mut root = doc.as_mut().into_table_mut().unwrap();
        root.get_mut("a").unwrap().set_string("a longer value");
        root.insert_i64_at(0, "first", 0);
    }

    assert_eq!(text(&doc, "b.c.1"), "'x'");
    assert_eq!(text(&doc, "t"), "[t]\nd = 2");
    assert_eq!(key(&doc, "b", "c"), "c");

    {
        let mut root = doc.as_mut().into_table_mut().unwrap();
        let mut t = root.get_mut("t").unwrap().into_table_mut().unwrap();
        t.insert_bool("e", true);
        assert_eq!(
            t.key_span("e")
                .map(|s| t.as_ref().span().unwrap().end - s.end),
            Some(7)
        );
    }

    assert_eq!(text(&doc, "t"), "[t]\nd = 2\ne = true");
    assert_eq!(text(&doc, "t.e"), "true");
    assert_eq!(key(&doc, "t", "e"), "e");
}

#[test]
fn absent() {
    let doc = toml::from_slice("a = 1\n").unwrap();
    let other = toml::from_slice("[x]\n[y]\n[z]\n").unwrap();
    let z = at(&other, "z").id();
    assert_eq!(doc.span(z), None);
    assert_eq!(text(&doc, "a"), "1");
}
