#![allow(clippy::string_slice)]

mod depth;
mod edit;
mod pretty;
mod random;
mod set;
mod span;

use alloc::string::ToString;
use alloc::vec::Vec;

use crate::toml::{self, Any, ErrorKind, StringKind};

#[track_caller]
fn roundtrip(input: &str) -> toml::Document {
    let doc = toml::from_slice(input).unwrap();
    assert_eq!(doc.to_string(), input);
    let mut out = Vec::new();
    doc.write_to(&mut out).unwrap();
    assert_eq!(out, input.as_bytes());
    doc
}

#[track_caller]
fn error(input: &str) -> ErrorKind {
    toml::from_slice(input).unwrap_err().kind().clone()
}

#[test]
fn roundtrips() {
    roundtrip("");
    roundtrip("\n\n# only a comment\r\n");
    roundtrip("a = 1\r\nb = 'x' # c\n\n[t]  # header\n  c . d = true\n");
    roundtrip("a = [ 1 , 2, # c\n  3, ]\n");
    roundtrip("a = { b = 1 , c.d = [ ] }\n");
    roundtrip("[ a . \"b c\" . 'd' ]\nx = 0xdead_beef\n");
    roundtrip("s = \"\"\"\nab \\\n   c\"\"\"\"\"");
}

#[test]
fn values() {
    let doc = roundtrip(
        "i = -9_223_372_036_854_775_808\nh = 0xff\no = 0o17\nb = 0b101\n\
         f = 6.25e-1\ninf = -inf\nnan = +nan\nt = true\n\
         s = \"\\u00e9\\t\\\"\"\nl = 'C:\\x'\n",
    );
    let root = doc.as_ref().as_table().unwrap();
    let get = |k| root.get(k).unwrap();

    assert_eq!(get("i").as_i64(), Some(i64::MIN));
    assert_eq!(get("h").as_i64(), Some(255));
    assert_eq!(get("o").as_i64(), Some(15));
    assert_eq!(get("b").as_i64(), Some(5));
    assert_eq!(get("f").as_f64(), Some(0.625));
    assert_eq!(get("inf").as_f64(), Some(f64::NEG_INFINITY));
    assert!(get("nan").as_f64().unwrap().is_nan());
    assert_eq!(get("t").as_bool(), Some(true));
    assert_eq!(get("s").as_str(), Some("é\t\""));
    assert_eq!(get("s").string_kind(), Some(StringKind::Basic));
    assert_eq!(get("l").as_str(), Some("C:\\x"));
}

#[test]
fn multiline_strings() {
    let doc = roundtrip(
        "a = \"\"\"\r\none\r\ntwo\"\"\"\nb = '''\nx\\y''''\nc = \"\"\"a \\\n\n  b\"\"\"\n",
    );
    let root = doc.as_ref().as_table().unwrap();
    assert_eq!(root.get("a").unwrap().as_str(), Some("one\r\ntwo"));
    assert_eq!(root.get("b").unwrap().as_str(), Some("x\\y'"));
    assert_eq!(root.get("c").unwrap().as_str(), Some("a b"));
}

#[test]
fn tables() {
    let doc = roundtrip("a.b = 1\n[a.c]\nd = { e = 2 }\n[x]\n");
    let root = doc.as_ref().as_table().unwrap();
    let keys = root.iter().map(|(k, _)| k).collect::<Vec<_>>();
    assert_eq!(keys, ["a", "x"]);

    let a = root.get("a").unwrap().as_table().unwrap();
    assert_eq!(a.get("b").unwrap().as_i64(), Some(1));
    let d = a.get("c").unwrap().as_table().unwrap().get("d").unwrap();
    assert_eq!(d.to_string(), "{ e = 2 }");

    let Any::Table(d) = d.as_any() else {
        panic!("expected table");
    };

    assert_eq!(d.get("e").unwrap().as_i64(), Some(2));
    assert!(root.get("x").unwrap().as_table().unwrap().is_empty());
}

#[test]
fn arrays_of_tables() {
    let doc = roundtrip("[[a]]\nx = 1\n[a.b]\ny = 2\n\n[[a]] # two\n[[a.c]]\n[[ a . c ]]\nz = 3\n");
    let root = doc.as_ref().as_table().unwrap();
    let a = root.get("a").unwrap().as_array().unwrap();
    assert_eq!(a.len(), 2);
    assert_eq!(root.get("a").unwrap().to_string(), "");

    let first = a.get(0).unwrap().as_table().unwrap();
    assert_eq!(first.get("x").unwrap().as_i64(), Some(1));
    let b = first.get("b").unwrap().as_table().unwrap();
    assert_eq!(b.get("y").unwrap().as_i64(), Some(2));

    let second = a.iter().next_back().unwrap().as_table().unwrap();
    let c = second.get("c").unwrap().as_array().unwrap();
    assert_eq!(c.len(), 2);
    let z = c.get(1).unwrap().as_table().unwrap().get("z").unwrap();
    assert_eq!(z.as_i64(), Some(3));
}

#[test]
fn datetimes() {
    let doc = roundtrip(
        "odt = 1979-05-27T07:32:00.999999-07:30\nspace = 1979-05-27 00:32:00z\n\
         ldt = 1979-05-27t07:32:00\nld = 2000-02-29 # leap\nlt = 00:32:00.1234567891\n\
         leap = 1990-12-31T23:59:60Z\n",
    );
    let root = doc.as_ref().as_table().unwrap();
    let get = |k| root.get(k).unwrap();
    let dt = |k| get(k).as_datetime().unwrap();

    let odt = dt("odt");
    assert_eq!(
        odt.date,
        Some(toml::Date {
            year: 1979,
            month: 5,
            day: 27
        })
    );
    assert_eq!(odt.time.unwrap().nanosecond, 999_999_000);
    assert_eq!(odt.offset, Some(toml::Offset::Minutes(-450)));
    assert_eq!(odt.to_string(), "1979-05-27T07:32:00.999999-07:30");

    assert_eq!(get("space").to_string(), "1979-05-27 00:32:00z");
    assert_eq!(dt("space").to_string(), "1979-05-27T00:32:00Z");
    assert_eq!(dt("ldt").offset, None);
    assert_eq!(dt("ldt").to_string(), "1979-05-27T07:32:00");
    assert_eq!(dt("ld").time, None);
    assert_eq!(dt("ld").to_string(), "2000-02-29");
    assert_eq!(dt("lt").date, None);
    assert_eq!(dt("lt").time.unwrap().nanosecond, 123_456_789);
    assert_eq!(dt("lt").to_string(), "00:32:00.123456789");
    assert_eq!(dt("leap").time.unwrap().second, 60);
    assert!(matches!(get("ld").as_any(), Any::Datetime(..)));
}

#[test]
fn errors() {
    assert_eq!(error("a = 1 b = 2"), ErrorKind::ExpectedNewline);
    assert_eq!(error("a 1"), ErrorKind::ExpectedEq);
    assert_eq!(error("a = "), ErrorKind::ExpectedValue);
    assert_eq!(error("a = \"x"), ErrorKind::UnterminatedString);
    assert_eq!(error("a = \"\\q\""), ErrorKind::InvalidEscape);
    assert_eq!(error("a = 01"), ErrorKind::InvalidInteger);
    assert_eq!(error("a = 1__0"), ErrorKind::InvalidInteger);
    assert_eq!(error("a = 9223372036854775808"), ErrorKind::IntegerOverflow);
    assert_eq!(error("a = 1."), ErrorKind::InvalidFloat);
    assert_eq!(error("a = [1 2]"), ErrorKind::ExpectedArrayEnd);
    assert_eq!(error("a = 1\n[a]"), ErrorKind::NotATable);
    assert_eq!(error("a = []\n[[a]]"), ErrorKind::NotATable);
    assert_eq!(error("[[a]]\n[a]"), ErrorKind::DuplicateTable);
    assert_eq!(error("[[t.a]]\n[t]\na.x = 1"), ErrorKind::DuplicateKey);
    assert_eq!(error("[[a] ]"), ErrorKind::ExpectedTableHeaderEnd);
    assert_eq!(error("a = 1979-02-29"), ErrorKind::InvalidDatetime);
    assert_eq!(error("a = 1979-05-27T07:32Z"), ErrorKind::InvalidDatetime);
    assert_eq!(error("a = 07:32:00Z"), ErrorKind::InvalidDatetime);
    assert_eq!(error("a = 07:32:00."), ErrorKind::InvalidDatetime);
    assert_eq!(error("a = \"\u{1}\""), ErrorKind::ControlCharacter);
    assert_eq!(
        toml::from_slice(b"a = '\xff'").unwrap_err().kind(),
        &ErrorKind::InvalidUtf8
    );
    let deep = alloc::format!("a = {}", "[".repeat(200));
    assert_eq!(error(&deep), ErrorKind::TooDeep);
    assert_eq!(error("a = 1 # \u{7f}"), ErrorKind::ControlCharacter);
    assert_eq!(error("# a\rb"), ErrorKind::ControlCharacter);
    assert_eq!(error("a = { b = 1, }"), ErrorKind::ExpectedKey);
    assert_eq!(error("a = foo"), ErrorKind::ExpectedValue);
}

#[test]
fn redefinitions() {
    assert_eq!(error("a = 1\na = 2"), ErrorKind::DuplicateKey);
    assert_eq!(error("a = 1\n\"\\u0061\" = 2"), ErrorKind::DuplicateKey);
    assert_eq!(error("a = { b = 1, b = 2 }"), ErrorKind::DuplicateKey);
    assert_eq!(error("a.b = 1\na = {}"), ErrorKind::DuplicateKey);
    assert_eq!(error("a.b.c = 1\na.b = 2"), ErrorKind::DuplicateKey);
    assert_eq!(error("a = { b = 1 }\na.c = 2"), ErrorKind::DuplicateKey);
    assert_eq!(error("a = {}\n[a.b]"), ErrorKind::DuplicateKey);
    assert_eq!(error("[a]\n[a]"), ErrorKind::DuplicateTable);
    assert_eq!(error("[a.b]\n[a]\n[a]"), ErrorKind::DuplicateTable);
    assert_eq!(error("[a]\nb.c = 1\n[a.b]"), ErrorKind::DuplicateTable);
    assert_eq!(error("[a.b]\n[a]\nb.c = 1"), ErrorKind::DuplicateKey);
    assert_eq!(
        error("[a.b.c]\n[a]\nb.d = 1\n[a.b]"),
        ErrorKind::DuplicateTable
    );
    assert_eq!(error("[[t.a]]\n[t]\na = 1"), ErrorKind::DuplicateKey);

    // Defining a table created implicitly, sub-tables of dotted tables and
    // dotted keys through implicit tables are fine.
    roundtrip("[a.b.c]\n[a]\n[a.b]\n");
    roundtrip("[a]\nb.c = 1\n[a.b.d]\n");
    roundtrip("[a.b.c]\n[a]\nb.d = 1\n");
    roundtrip("a = { b.c = 1, b.d = 2 }\n");
    roundtrip("[[a]]\nb = 1\n[[a]]\nb = 2\n");
}

/// Tables with many keys are searched in another way than small ones.
#[test]
fn many_keys() {
    let keys = |sep: &str| {
        (0..300)
            .map(|n| alloc::format!("k{n} = {n}"))
            .collect::<Vec<_>>()
            .join(sep)
    };

    let lines = keys("\n");

    for n in [0, 127, 128, 129, 299] {
        assert_eq!(
            error(&alloc::format!("{lines}\nk{n} = 0")),
            ErrorKind::DuplicateKey
        );
        assert_eq!(
            error(&alloc::format!("{lines}\nk{n}.x = 0")),
            ErrorKind::NotATable
        );
        assert_eq!(
            error(&alloc::format!("{lines}\n[k{n}]")),
            ErrorKind::NotATable
        );
        assert_eq!(
            error(&alloc::format!("a = {{ {}, k{n} = 0 }}", keys(", "))),
            ErrorKind::DuplicateKey
        );
    }

    let doc = roundtrip(&alloc::format!(
        "t.a = 1\n{lines}\nt.b = 2\n[[u]]\n[u.v]\n[t.c]\n{lines}\n[[u]]\n"
    ));
    let root = doc.as_ref().as_table().unwrap();
    assert_eq!(root.len(), 302);
    let names = root.iter().map(|(k, _)| k).collect::<Vec<_>>();
    assert_eq!(names[..3], ["t", "k0", "k1"]);
    assert_eq!(names[300..], ["k299", "u"]);
    assert_eq!(root.get("k299").unwrap().as_i64(), Some(299));
    let t = root.get("t").unwrap().as_table().unwrap();
    assert_eq!(t.len(), 3);
    assert_eq!(t.get("c").unwrap().as_table().unwrap().len(), 300);
    assert_eq!(root.get("u").unwrap().as_array().unwrap().len(), 2);
}

/// Giving a table a header moves the tables written below it to its section.
#[test]
fn header_after_sub_tables() {
    let mut doc = roundtrip("[a.b.c.d]\n[a.x]\n[a.b.y.z]\n[a]\n[a.b]\n");
    let mut root = doc.as_mut().into_table_mut().unwrap();
    let mut a = root.get_mut("a").unwrap().into_table_mut().unwrap();
    a.insert_i64("n", 1);
    let mut b = a.get_mut("b").unwrap().into_table_mut().unwrap();
    b.insert_i64("n", 2);
    let mut c = b.get_mut("c").unwrap().into_table_mut().unwrap();
    c.insert_i64("n", 3);

    assert_eq!(
        doc.to_string(),
        "[a.b.c]\nn = 3\n\n[a.b.c.d]\n[a.x]\n[a.b.y.z]\n[a]\nn = 1\n[a.b]\nn = 2\n"
    );
}
