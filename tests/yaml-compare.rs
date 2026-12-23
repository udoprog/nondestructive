#![cfg(feature = "yaml")]

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::{env, mem};

use anyhow::{anyhow, bail, ensure, Context, Result};
use bstr::{BStr, BString, ByteSlice};
use nondestructive::yaml;

/// Compare the processing of some document with a known good source, in this
/// instance `serde_yaml` which is based on `LibYAML`.
#[test]
fn compare_with_libyaml() -> Result<()> {
    let manifest_path =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").context("missing CARGO_MANIFEST_DIR")?)
            .join("tests")
            .join("yaml");

    let mut errors = Vec::new();

    for e in fs::read_dir(manifest_path)? {
        let e = e?;
        let path = e.path();

        if let Err(error) = compare_path(&path) {
            errors.push(format!("{}: {error:?}", path.display()));
        }
    }

    ensure!(errors.is_empty(), "{}", errors.join("\n\n"));
    Ok(())
}

enum Step {
    Key(String),
    Index(usize),
}

#[derive(Default)]
struct Trace {
    path: Vec<Step>,
}

impl fmt::Display for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut leading = true;

        for step in &self.path {
            let leading = !mem::take(&mut leading);

            match step {
                Step::Key(key) => {
                    if !leading {
                        write!(f, ".")?;
                    }

                    write!(f, "{key}")?;
                }
                Step::Index(index) => {
                    write!(f, "[{index}]")?;
                }
            }
        }

        Ok(())
    }
}

fn compare_path(path: &Path) -> Result<()> {
    let input = fs::read(path)?;

    let reference: serde_yaml::Value =
        serde_yaml::from_slice(&input).context("serde_yaml failed to deserialize")?;

    let document = yaml::from_slice(&input).context("nondestructive failed to deserialize")?;
    let a = document.as_ref();
    let mut trace = Trace::default();
    compare(&mut trace, &a, &reference)?;

    let mut output = Vec::new();

    document
        .write_to(&mut output)
        .context("nondestructive failed to serialize")?;

    if output != input {
        bail!("nondestructive failed to serialize to the same value");
    }

    let c = yaml::from_slice(&output)
        .context("nondestructive failed to deserialize serialized value")?;
    let c = c.as_ref();

    let mut trace = Trace::default();
    compare(&mut trace, &c, &reference)?;

    for format in formats() {
        compare_pretty(&document, &format, &reference)
            .with_context(|| anyhow!("pretty printing with {format:?}"))?;
    }

    let mut output = Vec::new();
    document.write_to(&mut output)?;
    ensure!(output == input, "pretty printing changed the document");
    Ok(())
}

fn formats() -> [yaml::Format; 8] {
    [
        yaml::Format::new(),
        yaml::Format::new().indent(4),
        yaml::Format::new().indent(1).indent_sequences(false),
        yaml::Format::new().layout(yaml::Layout::Flow),
        yaml::Format::new().layout(yaml::Layout::Preserve).indent(3),
        yaml::Format::new()
            .quotes(yaml::Quotes::Plain)
            .layout(yaml::Layout::Flow),
        yaml::Format::new().quotes(yaml::Quotes::Single),
        yaml::Format::new()
            .quotes(yaml::Quotes::Double)
            .layout(yaml::Layout::Preserve),
    ]
}

/// Pretty print `document`, which must read back as `reference` and print the
/// same again.
fn compare_pretty(
    document: &yaml::Document,
    format: &yaml::Format,
    reference: &serde_yaml::Value,
) -> Result<()> {
    let mut pretty = Vec::new();
    document.write_pretty_to(&mut pretty, format)?;

    ensure!(
        document.pretty(format).to_string().as_bytes() == pretty,
        "Display and write_pretty_to differ"
    );

    let context = || anyhow!("output:\n{}", BStr::new(&pretty));

    let reparsed: serde_yaml::Value = serde_yaml::from_slice(&pretty)
        .context("serde_yaml failed to deserialize pretty output")
        .with_context(context)?;

    ensure!(
        reparsed == *reference,
        "serde_yaml reads the pretty output differently\n{}",
        context()
    );

    let doc = yaml::from_slice(&pretty)
        .context("nondestructive failed to deserialize pretty output")
        .with_context(context)?;

    compare(&mut Trace::default(), &doc.as_ref(), reference).with_context(context)?;

    let mut again = Vec::new();
    doc.write_pretty_to(&mut again, format)?;

    ensure!(
        again == pretty,
        "pretty printing is not idempotent\nfirst:\n{}\nsecond:\n{}",
        BStr::new(&pretty),
        BStr::new(&again)
    );

    Ok(())
}

/// Structurally compare two values.
fn compare(trace: &mut Trace, a: &yaml::Value<'_>, b: &serde_yaml::Value) -> Result<()> {
    match (a.as_any(), b) {
        (yaml::Any::Null, serde_yaml::Value::Null) => {}
        (yaml::Any::Sequence(a), serde_yaml::Value::Sequence(b)) => {
            compare_sequences(trace, &a, b)?;
        }
        (yaml::Any::Mapping(a), serde_yaml::Value::Mapping(b)) => {
            compare_mappings(trace, &a, b)?;
        }
        (yaml::Any::Bool(a), serde_yaml::Value::Bool(b)) => {
            ensure!(a == *b, "{trace}: {a} != {b}");
        }
        (yaml::Any::String(a), serde_yaml::Value::String(b)) => {
            let Ok(a) = a.to_str() else {
                bail!("{trace}: nondestructive is not a utf-8 string, but is a {a:?}");
            };

            ensure!(a == *b, "{trace}: {a} != {b}");
        }
        (yaml::Any::Number(a), serde_yaml::Value::Number(n)) => 'ok: {
            if let Some(b) = n.as_u64() {
                let Some(a) = a.as_u64() else {
                    bail!("{trace}: nondestructive is not a u64, but is a {a:?}");
                };

                ensure!(a == b, "{trace}: {a} != {b}");
                break 'ok;
            }

            if let Some(b) = n.as_i64() {
                let Some(a) = a.as_i64() else {
                    bail!("{trace}: nondestructive is not a i64, but is a {a:?}");
                };

                ensure!(a == b, "{trace}: {a} != {b}");
                break 'ok;
            }

            if let Some(b) = n.as_f64() {
                const ERROR_MARGIN: f64 = 1e-6;

                let Some(a) = a.as_f64() else {
                    bail!("{trace}: nondestructive is not a f64, but is a {a:?}");
                };

                ensure!(
                    (a.is_nan() && b.is_nan())
                        || a.total_cmp(&b).is_eq()
                        || (a - b).abs() < ERROR_MARGIN,
                    "{trace}: {a} != {b}"
                );
                break 'ok;
            }

            bail!("{trace}: not comparable: {a:?} == {b:?}");
        }
        _ => {
            bail!("{trace}: not comparable: {a:?} == {b:?}");
        }
    }

    Ok(())
}

/// Structurally compare two sequences.
fn compare_sequences(
    trace: &mut Trace,
    a: &yaml::Sequence<'_>,
    b: &serde_yaml::Sequence,
) -> Result<()> {
    let mut a = a.iter();

    for (index, b) in b.iter().enumerate() {
        let a = a
            .next()
            .with_context(|| anyhow!("{trace}: index {index} missing in nondestructive"))?;

        trace.path.push(Step::Index(index));
        compare(trace, &a, b)?;
        trace.path.pop();
    }

    if let Some(a) = a.next() {
        bail!(
            "{trace}: index {} missing in libyaml: {a:?} != {b:?}",
            b.len()
        );
    }

    Ok(())
}

/// Structurally compare two mappings.
fn compare_mappings(
    trace: &mut Trace,
    a: &yaml::Mapping<'_>,
    b: &serde_yaml::Mapping,
) -> Result<()> {
    let mut expected = a
        .iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect::<HashMap<_, _>>();

    for (key, b) in b {
        let key = match key {
            serde_yaml::Value::String(key) => key.clone(),
            key => find_scalar_key(expected.keys(), key)
                .with_context(|| anyhow!("{trace}: key {key:?} missing in nondestructive"))?,
        };

        let a = expected
            .remove(BStr::new(key.as_bytes()))
            .with_context(|| anyhow!("{trace}: key {key} missing in nondestructive"))?;

        trace.path.push(Step::Key(key));
        compare(trace, &a, b)?;
        trace.path.pop();
    }

    if !expected.is_empty() {
        let missing = expected
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");

        bail!("keys `{missing}` missing in libyaml: {a:?} != {b:?}");
    }

    Ok(())
}

/// Find the nondestructive key whose text resolves to the non-string libyaml
/// key, since nondestructive keys are only available as text.
fn find_scalar_key<'a, I>(keys: I, key: &serde_yaml::Value) -> Option<String>
where
    I: IntoIterator<Item = &'a BString>,
{
    keys.into_iter().find_map(|text| {
        let text = text.to_str().ok()?;
        let doc = yaml::from_slice(text).ok()?;
        compare(&mut Trace::default(), &doc.as_ref(), key).ok()?;
        Some(text.to_owned())
    })
}
