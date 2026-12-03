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
    assert_eq!(error("[[a]]"), ErrorKind::UnsupportedArrayOfTables);
    assert_eq!(error("a = 1979-05-27"), ErrorKind::UnsupportedDatetime);
    assert_eq!(error("a = \"\u{1}\""), ErrorKind::ControlCharacter);
    assert_eq!(
        toml::from_slice(b"a = '\xff'").unwrap_err().kind(),
        &ErrorKind::InvalidUtf8
    );
    let deep = alloc::format!("a = {}", "[".repeat(200));
    assert_eq!(error(&deep), ErrorKind::TooDeep);
}
