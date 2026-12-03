use alloc::string::ToString;
use alloc::vec::Vec;

use anyhow::{Context, Result};

use crate::yaml;

#[test]
fn explicit_keys() -> Result<()> {
    const INPUT: &str = "? a\n: 1\n? |\n  block\n: - x\n  - y\n? c\nd: 4\n";

    let doc = yaml::from_slice(INPUT)?;
    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    assert_eq!(root.len(), 4);
    assert_eq!(root.get("a").and_then(|v| v.as_u32()), Some(1));

    let block = root.get("block\n").and_then(|v| v.as_sequence());
    let block = block.context("missing block key")?;
    assert!(block.iter().filter_map(|v| v.as_str()).eq(["x", "y"]));

    assert!(root.get("c").context("missing c")?.as_any().is_null());
    assert_eq!(root.get("d").and_then(|v| v.as_u32()), Some(4));
    assert_eq!(doc.to_string(), INPUT);
    Ok(())
}

#[test]
fn collection_key() -> Result<()> {
    const INPUT: &str = "? - a\n  - b\n:\n  - c\n";

    let doc = yaml::from_slice(INPUT)?;
    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    let (key, value) = root.entries().next().context("missing entry")?;

    let key = key.as_value().and_then(|v| v.as_sequence());
    let key = key.context("missing key sequence")?;
    assert!(key.iter().filter_map(|v| v.as_str()).eq(["a", "b"]));

    let value = value.as_sequence().context("missing value sequence")?;
    assert!(value.iter().filter_map(|v| v.as_str()).eq(["c"]));
    assert_eq!(doc.to_string(), INPUT);
    Ok(())
}

#[test]
fn key_properties_and_aliases() -> Result<()> {
    const INPUT: &str = "&a a: &b b\n*b : *a\n!!str c: d\n";

    let doc = yaml::from_slice(INPUT)?;
    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    let entries = root.entries().collect::<Vec<_>>();

    let (key, _) = entries.first().context("missing a")?;
    assert_eq!(key.as_bstr(), "a");
    assert_eq!(key.as_value().and_then(|v| v.anchor()), Some("a".into()));

    let (key, value) = entries.get(1).context("missing alias key")?;
    let key = key.as_value().context("missing alias key node")?;
    assert_eq!(key.alias(), Some("b".into()));
    assert_eq!(
        key.resolve_alias().and_then(|v| v.as_str()),
        Some("b"),
        "an alias may name the value of an earlier entry"
    );
    assert_eq!(value.resolve_alias().and_then(|v| v.as_str()), Some("a"));

    let (key, _) = entries.get(2).context("missing c")?;
    assert_eq!(key.as_value().and_then(|v| v.tag()), Some("!!str".into()));
    assert_eq!(doc.to_string(), INPUT);
    Ok(())
}

#[test]
fn plain_key_has_no_node() -> Result<()> {
    let doc = yaml::from_slice("a: 1\n")?;
    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    let (key, _) = root.entries().next().context("missing entry")?;
    assert_eq!(key.as_bstr(), "a");
    assert!(key.as_value().is_none());
    Ok(())
}

#[test]
fn set_value_of_key_only_entry() -> Result<()> {
    let mut doc = yaml::from_slice("- ? a\n  ? b\n")?;

    let mut root = doc
        .as_mut()
        .into_sequence_mut()
        .context("missing sequence")?;
    let mut item = root.get_mut(0).context("missing item")?;
    let mut mapping = item.as_mapping_mut().context("missing mapping")?;
    mapping.get_mut("a").context("missing a")?.set_u32(1);

    assert_eq!(doc.to_string(), "- ? a\n  : 1\n  ? b\n");

    let doc = yaml::from_slice(doc.to_string())?;
    let root = doc.as_ref().as_sequence().context("missing sequence")?;
    let mapping = root.get(0).and_then(|v| v.as_mapping());
    let mapping = mapping.context("missing mapping")?;
    assert_eq!(mapping.get("a").and_then(|v| v.as_u32()), Some(1));
    Ok(())
}

#[test]
fn flow_explicit_keys() -> Result<()> {
    const INPUT: &str = "[\n? foo\n bar : baz\n]";

    let doc = yaml::from_slice(INPUT)?;
    let root = doc.as_ref().as_sequence().context("missing sequence")?;
    let pair = root.get(0).and_then(|v| v.as_mapping());
    let pair = pair.context("missing pair")?;
    assert_eq!(pair.get("foo bar").and_then(|v| v.as_str()), Some("baz"));
    assert_eq!(doc.to_string(), INPUT);

    let doc = yaml::from_slice("{? a: 1, ? b}")?;
    let root = doc.as_ref().as_mapping().context("missing mapping")?;
    assert_eq!(root.get("a").and_then(|v| v.as_u32()), Some(1));
    assert!(root.get("b").context("missing b")?.as_any().is_null());
    assert_eq!(doc.to_string(), "{? a: 1, ? b}");
    Ok(())
}

#[test]
fn tab_before_compact_collection() {
    assert!(yaml::from_slice("? -\n:\t-\n").is_err());
    assert!(yaml::from_slice("?\t- a\n").is_err());
    assert!(yaml::from_slice("? a\n: -\tb\n").is_ok());
}
