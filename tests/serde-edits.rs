#![cfg(all(feature = "yaml", feature = "serde-edits"))]

use anyhow::Result;
use nondestructive::yaml;

const INPUT: &str = "# c\na: 1 # x\nb: [1, 2]\nc:\n  - \"quoted\" # y\n  - 'single'\n";

#[test]
fn snapshot_json() -> Result<()> {
    let doc = yaml::from_slice(INPUT)?;
    let json = serde_json::to_string(&doc)?;
    let decoded: yaml::Document = serde_json::from_str(&json)?;
    assert_eq!(decoded.to_string(), INPUT);
    Ok(())
}

#[test]
fn snapshot_byte_order_mark() -> Result<()> {
    let input = format!("\u{feff}{INPUT}");
    let json = serde_json::to_string(&yaml::from_slice(&input)?)?;
    let decoded: yaml::Document = serde_json::from_str(&json)?;
    assert_eq!(decoded.to_string(), input);
    Ok(())
}

#[test]
fn snapshot_yaml() -> Result<()> {
    let doc = yaml::from_slice(INPUT)?;
    let yaml = serde_yaml::to_string(&doc)?;
    let decoded: yaml::Document = serde_yaml::from_str(&yaml)?;
    assert_eq!(decoded.to_string(), INPUT);
    Ok(())
}

#[test]
fn snapshot_after_edit() -> Result<()> {
    let mut doc = yaml::from_slice(INPUT)?;
    doc.as_mut()
        .into_mapping_mut()
        .expect("mapping")
        .insert_string("d", "new value");
    let expected = doc.to_string();

    let json = serde_json::to_string(&doc)?;
    let decoded: yaml::Document = serde_json::from_str(&json)?;
    assert_eq!(decoded.to_string(), expected);
    Ok(())
}

/// Use everything in a document, which must not panic.
fn exercise(mut doc: yaml::Document) {
    fn visit(value: yaml::Value<'_>, ids: &mut Vec<yaml::Id>) {
        ids.push(value.id());
        let _ = (
            value.as_str(),
            value.as_f64(),
            value.anchor(),
            value.resolve_alias(),
        );

        for (key, value) in value.as_mapping().iter().flat_map(yaml::Mapping::entries) {
            let _ = key.as_value().map(|key| key.to_string());
            visit(value, ids);
        }

        for value in value.as_sequence().iter().flatten() {
            visit(value, ids);
        }
    }

    let _ = doc.to_string();
    let _ = doc.pretty(&yaml::Format::new()).to_string();

    let mut ids = Vec::new();
    visit(doc.as_ref(), &mut ids);

    for id in ids {
        if let Some(mut mapping) = doc.value_mut(id).into_mapping_mut() {
            mapping.insert_u32("new", 1);
            mapping.insert_u32_at(0, "first", 1);
            mapping.remove("new");
        } else if let Some(mut sequence) = doc.value_mut(id).into_sequence_mut() {
            sequence.push_u32(1);
            sequence.insert_u32(0, 1);
            sequence.remove(1);
        } else {
            let block = yaml::Block::Literal(yaml::Chomp::Keep);
            doc.value_mut(id).set_block(["x"], block);
        }

        let _ = doc.to_string();
    }
}

/// Every place in `value`, as a path to look it up by.
fn paths(value: &serde_json::Value, path: &str, out: &mut Vec<String>) {
    out.push(path.to_string());

    match value {
        serde_json::Value::Object(object) => {
            for (key, value) in object {
                paths(value, &format!("{path}/{key}"), out);
            }
        }
        serde_json::Value::Array(array) => {
            for (n, value) in array.iter().enumerate() {
                paths(value, &format!("{path}/{n}"), out);
            }
        }
        _ => {}
    }
}

/// Change or remove each part of a snapshot in turn.
#[test]
fn damaged_snapshot() -> Result<()> {
    use serde_json::{json, Value};

    const INPUT: &str = "a: &x 1 # x\nb: [1, {c: *x}]\n? d\n: |+\n  - x\n\ne:\n  - 'y'\n";

    let snapshot = serde_json::to_value(yaml::from_slice(INPUT)?)?;
    exercise(serde_json::from_value(snapshot.clone())?);

    let mut all = Vec::new();
    paths(&snapshot, "", &mut all);

    let mut replacements = vec![Value::Null, json!([]), json!({}), json!("Tilde")];
    replacements.extend([0u64, 1, 2, 3, 5, 8, 13, 1 << 20, u64::MAX].map(Value::from));
    let (mut damaged, mut decoded) = (0, 0);

    for path in &all {
        let mut variants = Vec::new();

        for replacement in &replacements {
            let mut variant = snapshot.clone();
            *variant.pointer_mut(path).expect("missing path") = replacement.clone();
            variants.push(variant);
        }

        let (parent, key) = path.rsplit_once('/').unwrap_or_default();
        let mut variant = snapshot.clone();

        match variant.pointer_mut(parent) {
            Some(Value::Object(object)) => {
                object.remove(key);
            }
            Some(Value::Array(array)) => {
                array.remove(key.parse()?);
            }
            _ => {}
        }

        variants.push(variant);

        for variant in variants {
            match serde_json::from_value::<yaml::Document>(variant) {
                Ok(doc) => {
                    decoded += 1;
                    exercise(doc);
                }
                Err(..) => damaged += 1,
            }
        }
    }

    // Some changes still leave a document, such as another position.
    assert!(damaged > 1000 && decoded > 10, "{damaged}, {decoded}");
    Ok(())
}

#[test]
fn damaged_snapshot_errors() {
    let decode = |snapshot: &str| {
        let doc = serde_json::from_str::<yaml::Document>(snapshot);
        doc.expect_err("snapshot is damaged").to_string()
    };

    let missing = decode(r#"{"data":{"strings":{},"slab":{},"suffix":null},"root":1}"#);
    assert!(missing.contains("missing value"), "{missing}");

    let entry = r#"{"raw":{"kind":"Null","value":"Empty"},"layout":{"prefix":"00000000000000000000000000000000","parent":null}}"#;
    let string = decode(&format!(
        r#"{{"data":{{"strings":{{}},"slab":{{"0":{entry}}},"suffix":null}},"root":1}}"#
    ));
    assert!(string.contains("missing string"), "{string}");

    let index = decode(&format!(
        r#"{{"data":{{"strings":{{}},"slab":{{"99999999999999":{entry}}},"suffix":null}},"root":1}}"#
    ));
    assert!(index.contains("out of range"), "{index}");
}
