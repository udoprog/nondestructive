use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use core::fmt::Write;

use crate::yaml::{self, Any, Document, ErrorKind, Format, Stream};

const BOM: &str = "\u{feff}";

#[track_caller]
fn parse(input: &str) -> Document {
    yaml::from_slice(input).unwrap_or_else(|error| panic!("{input:?}: {error}"))
}

/// Everything read from a value.
fn read(value: Any<'_>, out: &mut String) {
    match value {
        Any::Sequence(sequence) => {
            out.push('[');
            sequence.iter().for_each(|v| read(v.into_any(), out));
            out.push(']');
        }
        Any::Mapping(mapping) => {
            out.push('{');

            for (key, value) in mapping {
                write!(out, "{key:?}: ").unwrap();
                read(value.into_any(), out);
            }

            out.push('}');
        }
        value => write!(out, "{value:?}, ").unwrap(),
    }
}

/// Test that `input` after a mark is read like `input` without one, and is
/// written back exactly.
#[track_caller]
fn same(input: &str) {
    let marked = format!("{BOM}{input}");

    let values = [parse(input), parse(&marked)].map(|doc| {
        let mut out = String::new();
        read(doc.as_ref().into_any(), &mut out);
        (
            out,
            doc.as_ref().anchor().map(ToString::to_string),
            doc.as_ref().tag().map(ToString::to_string),
        )
    });
    assert_eq!(values[0], values[1], "{input:?}");

    let doc = parse(&marked);
    assert_eq!(doc.to_string(), marked);

    let mut out = Vec::new();
    doc.write_to(&mut out).unwrap();
    assert_eq!(out, marked.as_bytes());

    let format = Format::new();
    assert_eq!(
        doc.pretty(&format).to_string(),
        format!("{BOM}{}", parse(input).pretty(&format)),
    );

    let stream = yaml::stream_from_slice(&marked).unwrap();
    let plain = yaml::stream_from_slice(input).unwrap();
    assert_eq!(stream.documents().len(), plain.documents().len());
    assert_eq!(stream.to_string(), marked);
}

#[test]
fn reads_like_input_without_it() {
    for input in [
        "",
        "\n",
        "a",
        "a: 1\n",
        "a: 1\nb: 2\n",
        "a:\n  b: 1\n  c: 2\nd:\n- 1\n",
        "- 1\n- 2\n",
        "- - 1\n  - 2\n- a: 1\n  b: 2\n",
        "  a: 1\n  b: 2\n",
        "? a\n: 1\n? b\n: 2\n",
        "---\na: 1\nb: 2\n",
        "--- a\n",
        "%YAML 1.2\n---\na: 1\n...\n",
        "# comment\na: 1\n",
        "&x !t a\n",
        "&x a: 1\nb: 2\n",
        "&x\na: 1\nb: 2\n",
        "[a, b]\n",
        "{a: 1}\n",
        "[a]: 1\nb: 2\n",
        "\"a\": 1\n'b': 2\n",
        "\"a\n b\"\n",
        "|\n a\n b\n",
        "a\nb\n",
    ] {
        same(input);
    }
}

#[test]
fn edits_keep_it_first() {
    #[track_caller]
    fn check(input: &str, edit: impl Fn(&mut Document)) {
        let mut plain = parse(input);
        edit(&mut plain);
        let mut marked = parse(&format!("{BOM}{input}"));
        edit(&mut marked);
        assert_eq!(marked.to_string(), format!("{BOM}{plain}"));
        parse(&marked.to_string());
    }

    for input in ["a: 1\nb: 2\n", "---\na: 1\nb: 2\n", "# c\na: 1\nb: 2\n"] {
        check(input, |doc| {
            let mut root = doc.as_mut().into_mapping_mut().unwrap();
            root.insert_u32_at(0, "first", 0);
        });

        check(input, |doc| {
            let mut root = doc.as_mut().into_mapping_mut().unwrap();
            assert!(root.remove("a"));
        });

        check(input, |doc| {
            let mut root = doc.as_mut().into_mapping_mut().unwrap();
            root.insert_u32("last", 3);
        });
    }

    check("- 1\n- 2\n", |doc| {
        let mut root = doc.as_mut().into_sequence_mut().unwrap();
        root.insert_u32(0, 0);
    });

    check("- 1\n- 2\n", |doc| {
        let mut root = doc.as_mut().into_sequence_mut().unwrap();
        assert!(root.remove(0));
    });

    check("a\n", |doc| {
        let mut root = doc.as_mut().make_mapping();
        root.insert_u32("a", 1);
        root.insert_u32("b", 2);
    });

    check("a\n", |doc| {
        let mut root = doc.as_mut().make_sequence();
        root.push_u32(1);
        root.push_u32(2);
    });

    check("a: 1\n", |doc| doc.as_mut().set_u32(1));
}

#[test]
fn streams() {
    fn documents(stream: &Stream) -> Vec<String> {
        stream.documents().iter().map(ToString::to_string).collect()
    }

    let input = format!("{BOM}a: 1\n---\nb: 2\n");
    let stream = yaml::stream_from_slice(&input).unwrap();
    assert_eq!(stream.to_string(), input);
    let expected = [format!("{BOM}a: 1\n"), "---\nb: 2\n".to_string()];
    assert_eq!(documents(&stream), expected);

    // Text which forms no document is a part of the next one.
    let input = format!("{BOM}# c\n...\n--- b\n");
    let stream = yaml::stream_from_slice(&input).unwrap();
    assert_eq!(stream.to_string(), input);
    assert_eq!(documents(&stream), [input]);

    let input = format!("{BOM}# c\n...\n");
    let stream = yaml::stream_from_slice(&input).unwrap();
    assert_eq!(stream.to_string(), input);
    assert!(stream.documents().is_empty());
}

#[test]
fn spans_count_it() {
    let input = format!("{BOM}a: 1\nb\n");
    let error = yaml::from_slice(&input).unwrap_err();
    assert_eq!(*error.kind(), ErrorKind::BadMappingSeparator);
    assert_eq!(&input[error.span()], "b");
}

#[test]
fn elsewhere_it_is_text() {
    let doc = parse("a: \u{feff}b\n");
    let root = doc.as_ref().as_mapping().unwrap();
    assert_eq!(root.get("a").unwrap().as_str(), Some("\u{feff}b"));

    let doc = parse("\u{feff}\u{feff}a: 1\n");
    let root = doc.as_ref().as_mapping().unwrap();
    assert!(root.contains_key("\u{feff}a"));
}
