#![cfg(feature = "alloc")]
#![allow(clippy::string_slice, clippy::unreachable)]

mod actions;
mod block;
mod bom;
mod depth;
mod entry_text;
mod escape;
mod explicit_key;
mod float_output;
mod flow;
mod flow_edits;
mod insert_key;
mod mapping;
mod multiline;
mod null;
mod number;
mod pretty;
mod random_edits;
mod removed;
mod round_trip;
mod sequence;
mod serde;
mod set_string;
mod set_value;
mod stream;
mod strictness;
mod unterminated;

use alloc::string::ToString;

use anyhow::{Context, Result};

use crate::yaml;

#[test]
fn make_mapping() -> Result<()> {
    let mut doc = yaml::from_slice(
        r"
        first: second
        ",
    )?;
    let mut mapping = doc
        .as_mut()
        .into_mapping_mut()
        .and_then(|m| Some(m.get_into_mut("first")?.make_mapping()))
        .context("missing first")?;
    mapping.insert_u32("second", 2);
    mapping.insert_u32("third", 3);

    assert_eq!(
        doc.to_string(),
        r"
        first:
          second: 2
          third: 3
        "
    );
    Ok(())
}

#[test]
fn test_property_eol() -> Result<()> {
    let doc = yaml::from_slice(
        r#"
        mapping:
            inner: so this is as a matter of @ course, a large document
        string3: "I am a quoted string!"
        "#,
    )?;

    let root = doc.as_ref().as_mapping().context("missing root mapping")?;

    let mapping = root
        .get("mapping")
        .and_then(|v| v.as_mapping())
        .context("missing inner mapping")?;

    let string = mapping.get("inner").and_then(|v| v.as_str());
    assert_eq!(
        string,
        Some("so this is as a matter of @ course, a large document")
    );
    Ok(())
}

#[test]
fn test_sequences() -> Result<()> {
    let doc = yaml::from_slice(
        r"
        - one
        - two
        - - three
          - four: 2
            five: 1
        - six
        ",
    )?;

    let root = doc
        .as_ref()
        .as_sequence()
        .context("missing root sequence")?;

    assert_eq!(root.get(0).and_then(|v| v.as_str()), Some("one"));
    assert_eq!(root.get(1).and_then(|v| v.as_str()), Some("two"));

    let three = root
        .get(2)
        .and_then(|v| v.as_sequence())
        .context("missing three")?;

    assert_eq!(three.get(0).and_then(|v| v.as_str()), Some("three"));

    let four = three
        .get(1)
        .and_then(|v| v.as_mapping())
        .context("missing four")?;

    assert_eq!(four.get("four").and_then(|v| v.as_u32()), Some(2));
    assert_eq!(four.get("five").and_then(|v| v.as_u32()), Some(1));

    assert_eq!(root.get(3).and_then(|v| v.as_str()), Some("six"));
    Ok(())
}

#[cfg(feature = "std")]
#[test]
fn write_to_empty_block_containers() -> Result<()> {
    fn write_to(doc: &yaml::Document) -> Result<alloc::string::String> {
        let mut out = alloc::vec::Vec::new();
        doc.write_to(&mut out)?;
        Ok(alloc::string::String::from_utf8(out)?)
    }

    let mut doc = yaml::from_slice("a:\nb:\nc:")?;
    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    let a = root.get("a").context("missing a")?.id();
    let b = root.get("b").context("missing b")?.id();
    let _ = doc.value_mut(a).make_mapping();
    let _ = doc.value_mut(b).make_sequence();
    assert_eq!(doc.to_string(), "a:\nb:\nc:");
    assert_eq!(write_to(&doc)?, doc.to_string());

    let mut doc = yaml::from_slice("- ~\n- ~\n- c")?;
    let root = doc
        .as_ref()
        .as_sequence()
        .context("missing root sequence")?;
    let first = root.get(0).context("missing first")?.id();
    let second = root.get(1).context("missing second")?.id();
    let _ = doc.value_mut(first).make_mapping();
    let _ = doc.value_mut(second).make_sequence();
    assert_eq!(doc.to_string(), "-\n-\n- c");
    assert_eq!(write_to(&doc)?, doc.to_string());
    Ok(())
}
