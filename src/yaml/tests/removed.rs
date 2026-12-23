//! Identifiers of values which have been removed.

use alloc::string::ToString;

use anyhow::{Context, Result};

use crate::yaml::{self, Block, Chomp, Id, Null, Separator, ValueMut};

const EDITS: &[fn(ValueMut<'_>)] = &[
    |mut v| v.set_u32(1),
    |mut v| v.set_string("x"),
    |mut v| v.set_null(Null::Empty),
    |mut v| v.set_block(["x"], Block::Literal(Chomp::Keep)),
    |v| {
        v.make_mapping().insert_u32("k", 1);
    },
    |v| {
        v.make_mapping()
            .insert_at(0, "k", Separator::Auto)
            .set_u32(1);
    },
    |v| v.make_mapping().clear(),
    |v| assert!(!v.make_mapping().remove("k")),
    |v| v.make_sequence().push_u32(1),
    |v| v.make_sequence().insert(0, Separator::Auto).set_u32(1),
    |v| v.make_sequence().clear(),
    |v| assert!(!v.make_sequence().remove(0)),
    |v| assert!(v.into_mapping_mut().is_none()),
];

fn id(doc: &yaml::Document, key: &str) -> Result<Id> {
    let root = doc.as_ref().as_mapping().context("not a mapping")?;
    Ok(root.get(key).context("missing key")?.id())
}

#[test]
fn edits_do_nothing() -> Result<()> {
    for input in [
        "a: [1, {b: 2}] # a\nc: 3 # c",
        "a:\n  - 1\nc: |+\n  x\n\n...\n",
    ] {
        for edit in EDITS {
            let mut doc = yaml::from_slice(input)?;
            let removed = id(&doc, "a")?;
            let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
            assert!(root.remove("a"));

            let expected = doc.to_string();
            edit(doc.value_mut(removed));
            assert_eq!(doc.to_string(), expected);

            let value = doc.value(removed);
            assert!(value.is_null());
            assert!(value.as_mapping().is_none() && value.as_sequence().is_none());
            assert_eq!(value.to_string(), "");
        }
    }

    Ok(())
}

/// The identifier can have been given to something else since.
#[test]
fn reused() -> Result<()> {
    for edit in EDITS {
        let mut doc = yaml::from_slice("a: [1, [2, 3], {b: 4}]\nc: 5\n")?;
        let mut ids = alloc::vec![id(&doc, "a")?];
        let a = doc
            .value(id(&doc, "a")?)
            .as_sequence()
            .context("not a sequence")?;
        ids.extend(a.iter().map(|value| value.id()));

        let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
        root.remove("a");

        for n in 0..4 {
            root.insert_u32(n.to_string(), n);
        }

        for id in ids {
            let is_mapping = |v: yaml::Value<'_>| v.as_mapping().is_some();
            let mut doc = doc.clone();

            if !is_mapping(doc.value(id)) && doc.value(id).as_sequence().is_none() {
                edit(doc.value_mut(id));
            }

            yaml::from_slice(doc.to_string())?;
            let root = doc.as_ref().as_mapping().context("not a mapping")?;
            assert_eq!(root.len(), 5);
        }
    }

    Ok(())
}
