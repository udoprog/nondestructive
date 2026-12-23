#![cfg(feature = "serde")]

use alloc::string::ToString;
use alloc::vec::Vec;

use anyhow::{Context, Result};
use serde::de::IntoDeserializer;
use serde::Deserialize;

use crate::yaml::{self, Block, Chomp, MappingMut, Null, Separator, SequenceMut};

/// Check that `doc` is written as `expected`, that this is read back as the
/// same document, and that `serde_yaml` reads it as the JSON `value`.
fn check(doc: &yaml::Document, expected: &str, value: &str) -> Result<()> {
    assert_eq!(doc.to_string(), expected);

    let mut out = Vec::new();
    doc.write_to(&mut out)?;
    assert_eq!(out, expected.as_bytes());

    let doc = yaml::from_slice(expected).with_context(|| expected.to_string())?;
    let value = serde_json::from_str::<serde_json::Value>(value)?;

    let read = serde_json::Value::deserialize(doc.into_deserializer())
        .with_context(|| expected.to_string())?;
    assert_eq!(read, value, "{expected:?}");

    let read = serde_yaml::from_str::<serde_json::Value>(expected)
        .with_context(|| expected.to_string())?;
    assert_eq!(read, value, "serde_yaml reading {expected:?}");
    Ok(())
}

fn mapping(
    input: &str,
    edit: impl FnOnce(MappingMut<'_>),
    expected: &str,
    value: &str,
) -> Result<()> {
    let mut doc = yaml::from_slice(input)?;
    edit(doc.as_mut().into_mapping_mut().context("not a mapping")?);
    check(&doc, expected, value)
}

fn sequence(
    input: &str,
    edit: impl FnOnce(SequenceMut<'_>),
    expected: &str,
    value: &str,
) -> Result<()> {
    let mut doc = yaml::from_slice(input)?;
    edit(doc.as_mut().into_sequence_mut().context("not a sequence")?);
    check(&doc, expected, value)
}

#[test]
fn make_collections() -> Result<()> {
    mapping(
        "{a: 1, b: 2}",
        |m| {
            let mut inner = m.get_into_mut("a").expect("a").make_mapping();
            inner.insert_u32("x", 1);
            let mut nested = inner.insert("y", Separator::Auto).make_sequence();
            nested.push_u32(2);
            nested.push_u32(3);
        },
        "{a: {x: 1, y: [2, 3]}, b: 2}",
        r#"{"a": {"x": 1, "y": [2, 3]}, "b": 2}"#,
    )?;

    mapping(
        "{a: &x 1, b}",
        |mut m| {
            m.get_mut("a").expect("a").make_sequence().push_u32(1);
            let _ = m.get_mut("b").expect("b").make_mapping();
        },
        "{a: &x [1], b: {}}",
        r#"{"a": [1], "b": {}}"#,
    )?;

    sequence(
        "[1, 2]",
        |mut s| {
            let _ = s.get_mut(0).expect("item").make_mapping();
            let _ = s.push(Separator::Auto).make_sequence();
            s.insert(1, Separator::Auto)
                .make_mapping()
                .insert_string("k", "x, y");
        },
        "[{}, {k: 'x, y'}, 2, []]",
        r#"[{}, {"k": "x, y"}, 2, []]"#,
    )?;

    sequence(
        "[a: 1]",
        |mut s| {
            let mut pair = s
                .get_mut(0)
                .expect("item")
                .into_mapping_mut()
                .expect("pair");
            pair.get_mut("a").expect("a").make_sequence().push_u32(1);
        },
        "[a: [1]]",
        r#"[{"a": [1]}]"#,
    )?;

    // A flow collection in a block collection is replaced by a block one.
    mapping(
        "a: [1]\nb: {c: 1}\n",
        |mut m| {
            m.get_mut("a").expect("a").make_mapping().insert_u32("x", 1);
            m.get_mut("b").expect("b").make_sequence().push_u32(1);
        },
        "a:\n  x: 1\nb:\n  - 1\n",
        r#"{"a": {"x": 1}, "b": [1]}"#,
    )
}

#[test]
fn blocks_are_quoted() -> Result<()> {
    mapping(
        "{a: 1, b: 2}",
        |mut m| {
            m.get_mut("a")
                .expect("a")
                .set_block(["x", "y"], Block::Literal(Chomp::Clip));
            m.insert_block("b", ["x+", "y"], Block::Folded(Chomp::Strip));
            m.insert_block("c", ["x", ""], Block::Literal(Chomp::Keep));
            m.insert_block_at(0, "d", ["x"], Block::Literal(Chomp::Strip));
        },
        r#"{d: "x", a: "x\ny\n", b: "x+ y", c: "x\n\n"}"#,
        r#"{"d": "x", "a": "x\ny\n", "b": "x+ y", "c": "x\n\n"}"#,
    )?;

    sequence(
        "[1]",
        |mut s| {
            s.push_block(["x", "y"], Block::Literal(Chomp::Clip));
            s.insert_block(0, ["  x"], Block::Literal(Chomp::Strip));
        },
        r#"["  x", 1, "x\ny\n"]"#,
        r#"["  x", 1, "x\ny\n"]"#,
    )
}

#[test]
fn empty_nulls() -> Result<()> {
    sequence(
        "[1, 2]",
        |mut s| s.get_mut(0).expect("item").set_null(Null::Empty),
        "[null, 2]",
        "[null, 2]",
    )?;

    sequence(
        "[1, 3]",
        |mut s| {
            s.insert(1, Separator::Auto);
            s.insert_null(0, Null::Empty);
            s.push_null(Null::Empty);
            s.push(Separator::Auto);
        },
        "[null, 1, null, 3, null, null]",
        "[null, 1, null, 3, null, null]",
    )?;

    sequence(
        "[&x 1]",
        |mut s| s.get_mut(0).expect("item").set_null(Null::Empty),
        "[&x null]",
        "[null]",
    )?;

    // An entry of a mapping has its key.
    mapping(
        "{a: 1, b: 2}",
        |mut m| {
            m.get_mut("a").expect("a").set_null(Null::Empty);
            m.insert_null("c", Null::Empty);
        },
        "{a: , b: 2, c: }",
        r#"{"a": null, "b": 2, "c": null}"#,
    )?;

    mapping(
        "{a: }",
        |mut m| m.insert_u32("b", 1),
        "{a: , b: 1 }",
        r#"{"a": null, "b": 1}"#,
    )?;

    sequence(
        "[a: ]",
        |mut s| s.push_u32(1),
        "[a: , 1 ]",
        r#"[{"a": null}, 1]"#,
    )?;

    sequence(
        "[a: ]",
        |mut s| {
            let mut pair = s
                .get_mut(0)
                .expect("item")
                .into_mapping_mut()
                .expect("pair");
            pair.insert_u32_at(0, "b", 1);
        },
        "[{b: 1, a: } ]",
        r#"[{"b": 1, "a": null}]"#,
    )
}

/// An empty null written after an edit is laid out like a parsed one.
#[test]
fn pretty_empty_null() -> Result<()> {
    let mut doc = yaml::from_slice("{a: 1, b: 2}")?;
    let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    root.insert_null("a", Null::Empty);

    let format = yaml::Format::new();
    let expected = yaml::from_slice(doc.to_string())?
        .pretty(&format)
        .to_string();
    assert_eq!(doc.pretty(&format).to_string(), expected);
    Ok(())
}

#[test]
fn trailing_separator() -> Result<()> {
    for input in ["[1,]", "[1 ,]"] {
        sequence(input, |mut s| assert!(s.remove(0)), "[]", "[]")?;
        sequence(input, |mut s| s.clear(), "[]", "[]")?;
    }

    for input in ["{a: 1,}", "{a: 1 ,}"] {
        mapping(input, |mut m| assert!(m.remove("a")), "{}", "{}")?;
        mapping(input, |mut m| m.clear(), "{}", "{}")?;
    }

    sequence("[1, 2,]", |mut s| assert!(s.remove(1)), "[1,]", "[1]")?;
    sequence("[\n  1,\n]", |mut s| s.clear(), "[\n]", "[]")?;

    sequence(
        "[1,]",
        |mut s| {
            s.clear();
            s.push_u32(2);
        },
        "[2]",
        "[2]",
    )
}
