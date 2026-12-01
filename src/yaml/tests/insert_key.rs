use std::format;
use std::string::{String, ToString};

use anyhow::{bail, Context, Result};

use crate::yaml;

use super::set_string::{BARE, FLOW_QUOTED, QUOTED};

/// Keys from the original report, inserted into `a: 1`.
const REPORTED: &[(&str, &str)] = &[
    ("a: b", "'a: b'"),
    ("#x", "'#x'"),
    ("", "''"),
    ("true", "'true'"),
    ("1", "'1'"),
    ("[x]", "'[x]'"),
    ("? x", "'? x'"),
    ("?", "'?'"),
];

/// Insert `key` into each kind of mapping and check that both parsers read
/// it back as a string key holding the inserted value. Returns the formatted
/// key in block and flow contexts.
fn round_trip(key: &str) -> Result<(String, String)> {
    let mut outputs = std::vec::Vec::new();

    for input in ["a: 1", "{a: 1}", "{}", "a:\n  b: 1"] {
        let mut doc = yaml::from_slice(input)?;
        let mut mapping = doc.as_mut().into_mapping_mut().context("mapping")?;
        mapping.insert_u32(key, 2);
        outputs.push(doc.to_string());
    }

    for text in &outputs {
        let value = serde_yaml::from_str::<serde_yaml::Value>(text)
            .with_context(|| format!("serde_yaml failed on {text:?}"))?;
        let serde_yaml::Value::Mapping(mapping) = value else {
            bail!("{text:?}: expected mapping, got {value:?}");
        };
        assert_eq!(
            mapping.get(key).and_then(serde_yaml::Value::as_u64),
            Some(2),
            "serde_yaml reading {key:?} from {text:?}"
        );

        let doc = yaml::from_slice(text).with_context(|| format!("failed to parse {text:?}"))?;
        let mapping = doc.as_ref().as_mapping().context("mapping")?;
        assert_eq!(
            mapping.get(key).and_then(|v| v.as_u32()),
            Some(2),
            "nondestructive reading {key:?} from {text:?}"
        );
    }

    let block = outputs[0]
        .strip_prefix("a: 1\n")
        .and_then(|rest| rest.strip_suffix(": 2"))
        .with_context(|| format!("unexpected block output {:?}", outputs[0]))?
        .to_string();
    let flow = outputs[1]
        .strip_prefix("{a: 1, ")
        .and_then(|rest| rest.strip_suffix(": 2}"))
        .with_context(|| format!("unexpected flow output {:?}", outputs[1]))?
        .to_string();
    Ok((block, flow))
}

#[test]
fn reported() -> Result<()> {
    for &(key, expected) in REPORTED {
        let (block, flow) = round_trip(key)?;
        assert_eq!(block, expected, "block output for {key:?}");
        assert_eq!(flow, expected, "flow output for {key:?}");
    }

    Ok(())
}

#[test]
fn quoted() -> Result<()> {
    for &(key, expected) in QUOTED {
        let (block, flow) = round_trip(key)?;
        assert_eq!(block, expected, "block output for {key:?}");
        assert_eq!(flow, expected, "flow output for {key:?}");
    }

    Ok(())
}

#[test]
fn flow_quoted() -> Result<()> {
    for &(key, expected) in FLOW_QUOTED {
        let (block, flow) = round_trip(key)?;
        assert_eq!(block, key, "block output for {key:?}");
        assert_eq!(flow, expected, "flow output for {key:?}");
    }

    Ok(())
}

#[test]
fn bare() -> Result<()> {
    for &key in BARE {
        let (block, flow) = round_trip(key)?;
        assert_eq!(block, key, "block output for {key:?}");
        assert_eq!(flow, key, "flow output for {key:?}");
    }

    Ok(())
}

#[test]
fn replace_quoted_key() -> Result<()> {
    let mut doc = yaml::from_slice("'a: b': 1\n'true': 2")?;
    let mut mapping = doc.as_mut().into_mapping_mut().context("mapping")?;
    mapping.insert_u32("a: b", 3);
    mapping.insert_u32("true", 4);
    assert_eq!(doc.to_string(), "'a: b': 3\n'true': 4");
    Ok(())
}
