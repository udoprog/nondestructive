use alloc::string::ToString;
use alloc::vec::Vec;

use anyhow::{Context, Result};

use crate::yaml::{self, Block, Chomp, Null, ValueMut};

/// Where the value to edit is found.
#[derive(Clone, Copy)]
enum At {
    Root,
    Key(&'static str),
    Index(usize),
}

use At::{Index, Key, Root};

fn value_mut(doc: &mut yaml::Document, at: At) -> Result<ValueMut<'_>> {
    let root = doc.as_mut();

    match at {
        Root => Some(root),
        Key(key) => root.into_mapping_mut().and_then(|m| m.get_into_mut(key)),
        Index(index) => root.into_sequence_mut().and_then(|s| s.get_into_mut(index)),
    }
    .context("missing value")
}

/// Edit the value of `input` found by `at`, check the output, and that
/// `is_set` holds for the value both after the edit and when read back.
fn case(
    input: &str,
    at: At,
    edit: impl FnOnce(ValueMut<'_>),
    expected: &str,
    is_set: impl Fn(yaml::Value<'_>) -> bool,
) -> Result<()> {
    let mut doc = yaml::from_slice(input)?;
    edit(value_mut(&mut doc, at)?);
    assert_eq!(doc.to_string(), expected, "edit of {input:?}");

    let mut out = Vec::new();
    doc.write_to(&mut out)?;
    assert_eq!(out, expected.as_bytes(), "edit of {input:?}");

    assert!(is_set(value_mut(&mut doc, at)?.into_ref()), "{input:?}");

    let mut doc = yaml::from_slice(expected).with_context(|| expected.to_string())?;
    assert!(is_set(value_mut(&mut doc, at)?.into_ref()), "{expected:?}");

    serde_yaml::from_str::<serde_yaml::Value>(expected).with_context(|| expected.to_string())?;
    Ok(())
}

fn set_u32(input: &str, at: At, expected: &str) -> Result<()> {
    case(
        input,
        at,
        |mut v| v.set_u32(1),
        expected,
        |v| v.as_u32() == Some(1),
    )
}

/// Make the value a mapping with two keys.
fn make_mapping(input: &str, at: At, expected: &str) -> Result<()> {
    case(
        input,
        at,
        |v| {
            let mut mapping = v.make_mapping();
            mapping.insert_u32("k", 1);
            mapping.insert_u32("l", 2);
        },
        expected,
        |v| {
            v.as_mapping().is_some_and(|m| {
                m.len() == 2
                    && m.get("k").and_then(|v| v.as_u32()) == Some(1)
                    && m.get("l").and_then(|v| v.as_u32()) == Some(2)
            })
        },
    )
}

/// Make the value a sequence with two items.
fn make_sequence(input: &str, at: At, expected: &str) -> Result<()> {
    case(
        input,
        at,
        |v| {
            let mut sequence = v.make_sequence();
            sequence.push_u32(1);
            sequence.push_u32(2);
        },
        expected,
        |v| {
            v.as_sequence()
                .is_some_and(|s| s.iter().map(|v| v.as_u32()).eq([Some(1), Some(2)]))
        },
    )
}

#[test]
fn separate_from_properties() -> Result<()> {
    set_u32("a: &x", Key("a"), "a: &x 1")?;
    set_u32("a: &x\nb: 2\n", Key("a"), "a: &x 1\nb: 2\n")?;
    set_u32("- !t", Index(0), "- !t 1")?;
    set_u32("[&x , 1]", Index(0), "[&x 1 , 1]")?;
    set_u32("{a: 1, b: &x }", Key("b"), "{a: 1, b: &x 1 }")?;
    set_u32("a: &x\n  1\n", Key("a"), "a: &x\n  1\n")?;

    case(
        "- !!str",
        Index(0),
        |mut v| v.set_string("v"),
        "- !!str v",
        |v| v.as_str() == Some("v") && v.tag() == Some("!!str".into()),
    )?;

    case(
        "a: &x",
        Key("a"),
        |mut v| v.set_block(["x", "y"], Block::Literal(Chomp::Strip)),
        "a: &x |-\n  x\n  y",
        |v| v.as_str() == Some("x\ny") && v.anchor() == Some("x".into()),
    )?;

    case(
        "a:\n  &x 1\n",
        Key("a"),
        |mut v| v.set_block(["x", "y"], Block::Literal(Chomp::Clip)),
        "a:\n  &x |\n    x\n    y\n",
        |v| v.as_str() == Some("x\ny\n") && v.anchor() == Some("x".into()),
    )?;

    Ok(())
}

#[test]
fn separate_from_document_start() -> Result<()> {
    set_u32("---", Root, "--- 1")?;
    set_u32("---\n", Root, "---\n1")?;
    set_u32("--- !t", Root, "--- !t 1")?;
    set_u32("# comment", Root, "# comment\n1")?;
    set_u32("# comment\n", Root, "# comment\n1")?;
    set_u32("--- # comment", Root, "--- # comment\n1")?;

    case(
        "# c\n--- 1\n",
        Root,
        |mut v| v.set_block(["x", "y"], Block::Literal(Chomp::Clip)),
        "# c\n--- |\n  x\n  y\n",
        |v| v.as_str() == Some("x\ny\n"),
    )?;

    Ok(())
}

/// A sequence may be indented like its key, but no other value may.
#[test]
fn replace_block_collection() -> Result<()> {
    set_u32("a:\n- 1\n- 2\nb: 3\n", Key("a"), "a: 1\nb: 3\n")?;
    set_u32("a:\n  - 1\n  - 2\nb: 3\n", Key("a"), "a: 1\nb: 3\n")?;
    set_u32("a:\n  k: 1\nb: 3\n", Key("a"), "a: 1\nb: 3\n")?;
    set_u32("- - 1\n  - 2\n- 3\n", Index(0), "- 1\n- 3\n")?;
    set_u32("- a:\n  - 1\n", Index(0), "- 1\n")?;
    set_u32("a: &x\n- 1\n", Key("a"), "a: &x 1\n")?;
    set_u32("a: &x\n  k: 1\n", Key("a"), "a: &x 1\n")?;
    set_u32("a: # note\n- 1\n", Key("a"), "a: # note\n  1\n")?;
    set_u32("a: # note\n    k: 1\n", Key("a"), "a: # note\n    1\n")?;

    for chomp in [Chomp::Clip, Chomp::Strip] {
        let (mark, value) = match chomp {
            Chomp::Strip => ("|-", "x\ny"),
            _ => ("|", "x\ny\n"),
        };

        case(
            "a:\n- 1\n- 2\nb: 3\n",
            Key("a"),
            |mut v| v.set_block(["x", "y"], Block::Literal(chomp)),
            &alloc::format!("a: {mark}\n  x\n  y\nb: 3\n"),
            |v| v.as_str() == Some(value),
        )?;
    }

    make_mapping("a:\n- 1\nb: 3\n", Key("a"), "a:\n  k: 1\n  l: 2\nb: 3\n")?;
    make_mapping("- - 1\n- 3\n", Index(0), "- k: 1\n  l: 2\n- 3\n")?;
    make_sequence("a:\n  k: 1\nb: 3\n", Key("a"), "a:\n  - 1\n  - 2\nb: 3\n")?;
    Ok(())
}

#[test]
fn insert_over_existing_key() -> Result<()> {
    let input = "a:\n- 1\n- 2\nb: &x\n";

    let mut doc = yaml::from_slice(input)?;
    let mut root = doc.as_mut().into_mapping_mut().context("mapping")?;
    root.insert_u32("a", 5);
    root.insert_string_at(0, "b", "v");
    assert_eq!(doc.to_string(), "a: 5\nb: &x v\n");

    let mut doc = yaml::from_slice(input)?;
    let mut root = doc.as_mut().into_mapping_mut().context("mapping")?;
    root.insert("a", yaml::Separator::Auto).set_bool(true);
    let mut inner = root.insert("b", yaml::Separator::Auto).make_sequence();
    inner.push_u32(1);
    assert_eq!(doc.to_string(), "a: true\nb: &x\n  - 1\n");

    let mut doc = yaml::from_slice(input)?;
    let mut root = doc.as_mut().into_mapping_mut().context("mapping")?;
    root.insert_block("a", ["x"], Block::Literal(Chomp::Clip));
    root.insert_block_at(0, "b", ["y"], Block::Literal(Chomp::Clip));
    assert_eq!(doc.to_string(), "a: |\n  x\nb: &x |\n  y\n");
    Ok(())
}

#[test]
fn make_collection_keeps_prefix() -> Result<()> {
    make_mapping(
        "a: &x 1\nb: *x\n",
        Key("a"),
        "a: &x\n  k: 1\n  l: 2\nb: *x\n",
    )?;
    make_sequence("a: &x 1\nb: *x\n", Key("a"), "a: &x\n  - 1\n  - 2\nb: *x\n")?;
    make_mapping("- !t 1", Index(0), "- !t\n  k: 1\n  l: 2")?;
    make_mapping("- - !t 1", Index(0), "- k: 1\n  l: 2")?;
    make_mapping("-   1\n", Index(0), "-   k: 1\n    l: 2\n")?;
    make_mapping("-\t1\n", Index(0), "- k: 1\n  l: 2\n")?;
    make_mapping("a: # note\n  1\n", Key("a"), "a: # note\n  k: 1\n  l: 2\n")?;
    make_sequence("- # note\n  1\n", Index(0), "- # note\n  - 1\n  - 2\n")?;
    make_mapping("a: &x", Key("a"), "a: &x\n  k: 1\n  l: 2")?;

    // Nothing is lost while the collection is empty.
    let mut doc = yaml::from_slice("a: &x 1\nb: *x\n")?;
    let _ = value_mut(&mut doc, Key("a"))?.make_mapping();
    assert_eq!(doc.to_string(), "a: &x\nb: *x\n");
    let mut out = Vec::new();
    doc.write_to(&mut out)?;
    assert_eq!(out, b"a: &x\nb: *x\n");

    let mut doc = yaml::from_slice("a: &x\n  - 1\nb: *x\n")?;
    value_mut(&mut doc, Key("a"))?
        .into_sequence_mut()
        .context("sequence")?
        .clear();
    assert_eq!(doc.to_string(), "a: &x\nb: *x\n");
    Ok(())
}

#[test]
fn make_root_collection() -> Result<()> {
    make_mapping("--- 1\n", Root, "---\nk: 1\nl: 2\n")?;
    make_sequence("--- 1\n", Root, "---\n- 1\n- 2\n")?;
    make_mapping("!t 1", Root, "!t\nk: 1\nl: 2")?;
    make_mapping("--- &x 1\n", Root, "--- &x\nk: 1\nl: 2\n")?;
    make_mapping("---", Root, "---\nk: 1\nl: 2")?;
    make_mapping("---\n", Root, "---\nk: 1\nl: 2")?;
    make_mapping("# comment", Root, "# comment\nk: 1\nl: 2")?;
    make_mapping("\n  &x 1\n  ", Root, "\n  &x\n  k: 1\n  l: 2\n  ")?;
    make_mapping("", Root, "k: 1\nl: 2")?;
    Ok(())
}

#[test]
fn set_empty_null() -> Result<()> {
    fn set_empty(input: &str, at: At, expected: &str) -> Result<()> {
        case(
            input,
            at,
            |mut v| v.set_null(Null::Empty),
            expected,
            |v| v.is_null(),
        )
    }

    set_empty("a: &x 1\nb: *x\n", Key("a"), "a: &x\nb: *x\n")?;
    set_empty("a: # note\n  1\nb: 2\n", Key("a"), "a: # note\nb: 2\n")?;
    set_empty("a:\n- 1\nb: 2\n", Key("a"), "a:\nb: 2\n")?;
    set_empty("- !t 1\n- 2\n", Index(0), "- !t\n- 2\n")?;
    set_empty("{a: &x 1, b: *x }", Key("a"), "{a: &x , b: *x }")?;
    set_empty("{a: # c\n 1, b: 2}", Key("a"), "{a: # c\n , b: 2}")?;
    set_empty("{\"a\":1}", Key("a"), "{\"a\": }")?;
    set_empty("{a, b: 1}", Key("a"), "{a, b: 1}")?;
    set_empty("---\n1\n", Root, "---\n\n")?;
    set_empty("--- &x 1\n", Root, "--- &x\n")?;

    // The value goes back to where it was.
    let mut doc = yaml::from_slice("a: &x 1\nb: # note\n  1\n")?;

    for key in ["a", "b"] {
        let mut value = value_mut(&mut doc, Key(key))?;
        value.set_null(Null::Empty);
        value.set_u32(2);
    }

    assert_eq!(doc.to_string(), "a: &x 2\nb: # note\n  2\n");
    Ok(())
}
