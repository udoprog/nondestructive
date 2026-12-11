use alloc::string::ToString;
use alloc::vec::Vec;

use crate::toml::{self, Document, ErrorKind, StringKind, ValueMut};

const KINDS: [StringKind; 4] = [
    StringKind::Basic,
    StringKind::Literal,
    StringKind::MultilineBasic,
    StringKind::MultilineLiteral,
];

fn value<'a>(doc: &'a mut Document, key: &str) -> ValueMut<'a> {
    doc.as_mut()
        .into_table_mut()
        .unwrap()
        .get_into_mut(key)
        .unwrap()
}

/// Set `a` in `input` to `text` as `kind`, check that the output parses
/// back to the same string written as the returned kind, and return the
/// kind and output.
#[track_caller]
fn set_kind(input: &str, text: &str, kind: StringKind) -> (StringKind, alloc::string::String) {
    let mut doc = toml::from_slice(input).unwrap();
    let actual = value(&mut doc, "a").set_string_kind(text, kind);
    let out = doc.to_string();

    let reparsed =
        toml::from_slice(&out).unwrap_or_else(|e| panic!("{text:?} as {kind:?} gave {out:?}: {e}"));
    let a = reparsed.as_ref().as_table().unwrap().get("a").unwrap();
    assert_eq!(a.as_str(), Some(text), "{text:?} as {kind:?} gave {out:?}");
    assert_eq!(
        a.string_kind(),
        Some(actual),
        "{text:?} as {kind:?} gave {out:?}"
    );
    (actual, out)
}

#[test]
fn string_kinds_round_trip() {
    let cases = [
        (StringKind::Basic, "a = \"x \\\"y\\\"\" # c\n"),
        (StringKind::Literal, "a = 'x \"y\"' # c\n"),
        (StringKind::MultilineBasic, "a = \"\"\"x \"y\"\"\"\" # c\n"),
        (StringKind::MultilineLiteral, "a = '''x \"y\"''' # c\n"),
    ];

    for (kind, expected) in cases {
        let (actual, out) = set_kind("a = 1 # c\n", "x \"y\"", kind);
        assert_eq!(actual, kind);
        assert_eq!(out, expected);
    }
}

#[test]
fn string_kind_fallbacks() {
    let cases = [
        (StringKind::Literal, "it's", StringKind::Basic, "\"it's\""),
        (StringKind::Literal, "a\nb", StringKind::Basic, "\"a\\nb\""),
        (
            StringKind::Literal,
            "a\x01",
            StringKind::Basic,
            "\"a\\u0001\"",
        ),
        (StringKind::Literal, "tab\t", StringKind::Literal, "'tab\t'"),
        (
            StringKind::MultilineLiteral,
            "a'''b",
            StringKind::MultilineBasic,
            "\"\"\"a'''b\"\"\"",
        ),
        (
            StringKind::MultilineLiteral,
            "a\rb",
            StringKind::MultilineBasic,
            "\"\"\"a\\rb\"\"\"",
        ),
        (
            StringKind::MultilineLiteral,
            "a\x7f",
            StringKind::MultilineBasic,
            "\"\"\"a\\u007F\"\"\"",
        ),
        (
            StringKind::MultilineLiteral,
            "a\r\nb's",
            StringKind::MultilineLiteral,
            "'''a\r\nb's'''",
        ),
    ];

    for (kind, text, expected_kind, expected) in cases {
        let (actual, out) = set_kind("a = 1\n", text, kind);
        assert_eq!(actual, expected_kind, "{text:?} as {kind:?}");
        assert_eq!(
            out,
            alloc::format!("a = {expected}\n"),
            "{text:?} as {kind:?}"
        );
    }
}

#[test]
fn string_kinds_hold_any_text() {
    let texts = [
        "",
        "'",
        "''",
        "'''",
        "''''",
        "x'",
        "x''",
        "''x",
        "\"",
        "\"\"",
        "\"\"\"",
        "\"\"\"\"\"\"",
        "x\"",
        "x\"\"",
        "x\"\"\"",
        "\"x",
        "\\",
        "x\\",
        "x\\\n  y",
        "\\\"\"\"",
        "\n",
        "\nx",
        "\n\nx",
        "\r\nx",
        "x\r",
        "x\ry",
        "\r\n",
        "tab\there",
        "\0",
        "\x08\x0c\x1b\x7f",
        "é ü \u{1F600}",
        "a'''b",
        "a\"\"\"b",
    ];

    let inputs = ["a = 1\n", "a = \"\"\"\nx\"\"\"\n", "a = '''\r\nx'''\r\n"];

    for input in inputs {
        for text in texts {
            for kind in KINDS {
                set_kind(input, text, kind);
            }
        }
    }
}

#[test]
fn multiline_keeps_opening_newline() {
    let cases = [
        // The newline after the opening quotes is kept.
        (
            "a = \"\"\"\nold\n\"\"\"\n",
            "new\n",
            StringKind::MultilineBasic,
            "a = \"\"\"\nnew\n\"\"\"\n",
        ),
        (
            "a = '''\nold'''\n",
            "new",
            StringKind::MultilineLiteral,
            "a = '''\nnew'''\n",
        ),
        (
            "a = '''\r\nold'''\r\n",
            "new",
            StringKind::MultilineBasic,
            "a = \"\"\"\r\nnew\"\"\"\r\n",
        ),
        // None is added unless the text needs it.
        (
            "a = \"\"\"old\"\"\"\n",
            "new\nline",
            StringKind::MultilineBasic,
            "a = \"\"\"new\nline\"\"\"\n",
        ),
        (
            "a = \"\"\"old\"\"\"\n",
            "\nnew",
            StringKind::MultilineBasic,
            "a = \"\"\"\n\nnew\"\"\"\n",
        ),
        (
            "a = \"old\"\r\n",
            "\nnew",
            StringKind::MultilineLiteral,
            "a = '''\r\n\nnew'''\r\n",
        ),
        // Text starting with a newline after a kept one.
        (
            "a = \"\"\"\nold\"\"\"\n",
            "\nnew",
            StringKind::MultilineBasic,
            "a = \"\"\"\n\nnew\"\"\"\n",
        ),
    ];

    for (input, text, kind, expected) in cases {
        let (actual, out) = set_kind(input, text, kind);
        assert_eq!(actual, kind);
        assert_eq!(out, expected, "{input:?}");
    }
}

#[test]
fn change_word_in_multiline_string() {
    let input = "# Hero.\n[hero]\ndescription = \"\"\"\nA brave knight\nwho \"fights\".\n\"\"\" # long\nlevel = 3\n";

    let mut doc = toml::from_slice(input).unwrap();
    let hero = doc
        .as_mut()
        .into_table_mut()
        .unwrap()
        .get_into_mut("hero")
        .unwrap();
    let description = hero
        .into_table_mut()
        .unwrap()
        .get_into_mut("description")
        .unwrap();

    let old = description.as_ref();
    let kind = old.string_kind().unwrap();
    let text = old.as_str().unwrap().replace("brave", "bold");

    let mut description = description;
    assert_eq!(description.set_string_kind(&text, kind), kind);

    assert_eq!(
        doc.to_string(),
        "# Hero.\n[hero]\ndescription = \"\"\"\nA bold knight\nwho \"fights\".\n\"\"\" # long\nlevel = 3\n"
    );
}

#[test]
fn string_kind_in_arrays_and_inline_tables() {
    let mut doc = toml::from_slice("a = [1, { b = 2 }] # c\n").unwrap();
    let mut a = value(&mut doc, "a").into_array_mut().unwrap();
    assert_eq!(
        a.get_mut(0)
            .unwrap()
            .set_string_kind("x\ny", StringKind::MultilineLiteral),
        StringKind::MultilineLiteral
    );
    let mut b = a.get_mut(1).unwrap();
    let mut b = b.as_table_mut().unwrap();
    b.get_mut("b")
        .unwrap()
        .set_string_kind("it's", StringKind::Literal);

    let out = doc.to_string();
    assert_eq!(out, "a = ['''x\ny''', { b = \"it's\" }] # c\n");
    toml::from_slice(&out).unwrap();
}

#[test]
fn set_raw_values() {
    let cases = [
        "\"basic\\t\"",
        "'literal\\'",
        "\"\"\"\nmulti\n  \"line\"\"\"",
        "'''\nmulti\nliteral'''",
        "0xff_ff",
        "-1_000",
        "+inf",
        "6.02e+23",
        "true",
        "1979-05-27T07:32:00-08:00",
        "1979-05-27",
        "07:32:00.999",
        "[ 1, 'two', [3] , ]",
        "[\n  1, # one\n  2,\n]",
        "{ x = 1, y.z = 'w' }",
        "{}",
        "[{ a = [ { b = {} } ] }]",
    ];

    for text in cases {
        let mut doc = toml::from_slice("# A.\na = 1 # c\nb = 2\n").unwrap();
        value(&mut doc, "a").set_raw(text).unwrap();
        let out = doc.to_string();
        assert_eq!(out, alloc::format!("# A.\na = {text} # c\nb = 2\n"));

        let reparsed = toml::from_slice(&out).unwrap();
        let get = |doc: &Document| {
            let a = doc.as_ref().as_table().unwrap().get("a").unwrap();
            alloc::format!("{a:?}")
        };
        assert_eq!(get(&doc), get(&reparsed), "{text:?}");
    }
}

#[test]
fn set_raw_inline_table_is_editable() {
    let mut doc = toml::from_slice("a = [1] # c\n").unwrap();
    let mut a = value(&mut doc, "a");
    a.set_raw("{ x = 1, y.z = 2 }").unwrap();
    let mut table = a.into_table_mut().unwrap();
    table.insert_i64("w", 3);
    table
        .get_into_mut("y")
        .unwrap()
        .into_table_mut()
        .unwrap()
        .insert_i64("v", 4);

    let out = doc.to_string();
    assert_eq!(out, "a = { x = 1, y.z = 2, y.v = 4, w = 3 } # c\n");

    let root = doc.as_ref().as_table().unwrap();
    let a = root.get("a").unwrap().as_table().unwrap();
    assert_eq!(a.get("w").and_then(|v| v.as_i64()), Some(3));
    toml::from_slice(&out).unwrap();
}

#[test]
fn set_raw_in_array_and_header_table() {
    let mut doc = toml::from_slice("a = [1, 2]\n\n[t] # t\nx = 1\n").unwrap();
    let mut a = value(&mut doc, "a").into_array_mut().unwrap();
    a.get_mut(1).unwrap().set_raw("{ b = 'c' }").unwrap();
    value(&mut doc, "t").set_raw("[3]").unwrap();

    let out = doc.to_string();
    let reparsed = toml::from_slice(&out).unwrap();
    let root = reparsed.as_ref().as_table().unwrap();
    assert!(out.starts_with("a = [1, { b = 'c' }]\n"), "{out:?}");
    assert_eq!(
        root.get("t").and_then(|t| t.as_array()?.get(0)?.as_i64()),
        Some(3)
    );
    assert!(!out.contains("[t]"), "{out:?}");
}

#[test]
fn set_raw_rejects_without_changes() {
    let cases = [
        ("", ErrorKind::ExpectedValue, 0..0),
        (" 1", ErrorKind::ExpectedValue, 0..1),
        ("1 ", ErrorKind::ExpectedEnd, 1..2),
        ("1 # c", ErrorKind::ExpectedEnd, 1..5),
        ("1\nb = 2", ErrorKind::ExpectedEnd, 1..7),
        ("[1,", ErrorKind::ExpectedValue, 3..3),
        ("{ a = 1, a = 2 }", ErrorKind::DuplicateKey, 9..14),
        ("'''x", ErrorKind::UnterminatedString, 0..4),
        ("nope", ErrorKind::ExpectedValue, 0..4),
        ("1979-13-01", ErrorKind::InvalidDatetime, 0..10),
    ];

    let input = "a = { x = 1 } # c\nb = 2\n";

    for (text, kind, span) in cases {
        let mut doc = toml::from_slice(input).unwrap();
        let error = value(&mut doc, "a").set_raw(text).unwrap_err();
        assert_eq!(*error.kind(), kind, "{text:?}");
        assert_eq!(error.span(), span, "{text:?}");
        assert_eq!(doc.to_string(), input);

        // The document is still edited as before.
        let mut a = value(&mut doc, "a").into_table_mut().unwrap();
        a.insert_i64("y", 2);
        assert_eq!(doc.to_string(), "a = { x = 1, y = 2 } # c\nb = 2\n");
    }

    let keys = |doc: &Document| -> Vec<_> {
        doc.as_ref()
            .as_table()
            .unwrap()
            .iter()
            .map(|(k, _)| k.to_string())
            .collect()
    };

    let mut doc = toml::from_slice(input).unwrap();
    let _ = value(&mut doc, "a").set_raw("[1, 2");
    assert_eq!(keys(&doc), ["a", "b"]);
}
