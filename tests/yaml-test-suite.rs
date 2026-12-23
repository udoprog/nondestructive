//! Runs every case of the vendored [yaml-test-suite] against the YAML parser.
//!
//! [yaml-test-suite]: https://github.com/yaml/yaml-test-suite
//!
//! Each case directory holds `in.yaml` and optionally `in.json`, `out.yaml`
//! and `error`. Every case is parsed as a stream of documents. Per case the
//! following checks run:
//!
//! * `error`: the case has an `error` file but parsing succeeded.
//! * `parse`: the case is valid YAML but parsing failed.
//! * `panic`: parsing panicked (always a bug, error case or not).
//! * `roundtrip`: `write_to` or `Display` does not reproduce `in.yaml` byte
//!   for byte.
//! * `json`: the parsed documents do not match the values of `in.json`.
//!
//! Failures that are known are listed in
//! `tests/yaml-test-suite/known-failures.txt` as `<case> <check>` lines. The
//! test fails when an unlisted check fails or a listed one starts passing.
//!
//! Environment variables:
//!
//! * `YAML_TEST_SUITE_REPORT=1` prints every failure with its reason.
//! * `YAML_TEST_SUITE_BLESS=1` rewrites the known-failures list from the
//!   current results.

#![cfg(feature = "yaml")]

use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::panic;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use bstr::ByteSlice;
use nondestructive::yaml;

const KNOWN_FAILURES: &str = "known-failures.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Check {
    Error,
    Parse,
    Panic,
    Roundtrip,
    Json,
}

impl Check {
    const ALL: [Check; 5] = [
        Check::Error,
        Check::Parse,
        Check::Panic,
        Check::Roundtrip,
        Check::Json,
    ];

    fn name(self) -> &'static str {
        match self {
            Check::Error => "error",
            Check::Parse => "parse",
            Check::Panic => "panic",
            Check::Roundtrip => "roundtrip",
            Check::Json => "json",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == s)
    }
}

struct Failure {
    case: String,
    check: Check,
    reason: String,
}

#[test]
fn yaml_test_suite() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("yaml-test-suite");
    let data = root.join("data");

    ensure!(
        data.is_dir(),
        "{} is missing, see tests/yaml-test-suite/README.md",
        data.display()
    );

    let mut cases = Vec::new();
    collect_cases(&data, &data, &mut cases)?;
    cases.sort();

    // Silence the default panic output for parser panics, they are recorded.
    let hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));

    let mut failures = Vec::new();
    let mut counts = [(0usize, 0usize); Check::ALL.len()];

    for (id, dir) in &cases {
        run_case(id, dir, &mut failures, &mut counts).with_context(|| format!("case {id}"))?;
    }

    panic::set_hook(hook);

    let known_path = root.join(KNOWN_FAILURES);
    let known = read_known(&known_path)?;
    let actual = failures
        .iter()
        .map(|f| (f.case.clone(), f.check))
        .collect::<BTreeSet<_>>();

    let mut summary = String::new();
    writeln!(summary, "yaml-test-suite: {} cases", cases.len())?;

    for check in Check::ALL {
        let (pass, total) = counts[check as usize];
        writeln!(summary, "  {:<9} {pass}/{total} passed", check.name())?;
    }

    if env::var_os("YAML_TEST_SUITE_REPORT").is_some() {
        for f in &failures {
            let reason = f.reason.replace('\n', "\n    ");
            writeln!(summary, "{} {}: {reason}", f.case, f.check.name())?;
        }
    }

    println!("{summary}");

    if env::var_os("YAML_TEST_SUITE_BLESS").is_some() {
        let mut out = String::from(
            "# Known yaml-test-suite failures as `<case> <check>`.\n\
             # Regenerate with `YAML_TEST_SUITE_BLESS=1 cargo test --test yaml-test-suite`.\n",
        );

        for (case, check) in &actual {
            writeln!(out, "{case} {}", check.name())?;
        }

        fs::write(&known_path, out)?;
        return Ok(());
    }

    let mut problems = String::new();

    for f in &failures {
        if !known.contains(&(f.case.clone(), f.check)) {
            let reason = f.reason.replace('\n', "\n    ");
            writeln!(
                problems,
                "new failure: {} {}: {reason}",
                f.case,
                f.check.name()
            )?;
        }
    }

    for (case, check) in known.difference(&actual) {
        writeln!(
            problems,
            "now passing, remove from {KNOWN_FAILURES}: {case} {}",
            check.name()
        )?;
    }

    if !problems.is_empty() {
        bail!(
            "{problems}\nUpdate the list with `YAML_TEST_SUITE_BLESS=1 cargo test --test yaml-test-suite`"
        );
    }

    Ok(())
}

/// Collect every directory holding an `in.yaml`, identified by its path
/// relative to the data root (`ABCD` or `ABCD/00`).
fn collect_cases(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    if dir.join("in.yaml").is_file() {
        let id = dir
            .strip_prefix(root)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        out.push((id, dir.to_owned()));
    }

    for e in fs::read_dir(dir)? {
        let path = e?.path();

        if path.is_dir() {
            collect_cases(root, &path, out)?;
        }
    }

    Ok(())
}

fn read_known(path: &Path) -> Result<BTreeSet<(String, Check)>> {
    let mut known = BTreeSet::new();

    let Ok(text) = fs::read_to_string(path) else {
        return Ok(known);
    };

    for (n, line) in text.lines().enumerate() {
        let line = line.trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let (case, check) = line
            .split_once(' ')
            .with_context(|| format!("{}:{}: expected `<case> <check>`", path.display(), n + 1))?;
        let check = Check::parse(check.trim())
            .with_context(|| format!("{}:{}: unknown check {check}", path.display(), n + 1))?;
        known.insert((case.to_owned(), check));
    }

    Ok(known)
}

fn run_case(
    id: &str,
    dir: &Path,
    failures: &mut Vec<Failure>,
    counts: &mut [(usize, usize); Check::ALL.len()],
) -> Result<()> {
    let input = fs::read(dir.join("in.yaml"))?;
    let expect_error = dir.join("error").is_file();

    let mut record = |check: Check, result: Result<(), String>| {
        let count = &mut counts[check as usize];
        count.1 += 1;

        match result {
            Ok(()) => count.0 += 1,
            Err(reason) => failures.push(Failure {
                case: id.to_owned(),
                check,
                reason,
            }),
        }
    };

    let parsed = panic::catch_unwind(|| yaml::stream_from_slice(&input));

    let parsed = match parsed {
        Ok(parsed) => {
            record(Check::Panic, Ok(()));
            parsed
        }
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| String::from("<non-string panic>"));
            record(Check::Panic, Err(message));
            return Ok(());
        }
    };

    if expect_error {
        record(
            Check::Error,
            match parsed {
                Ok(_) => Err(String::from("accepted invalid yaml")),
                Err(_) => Ok(()),
            },
        );

        return Ok(());
    }

    let stream = match parsed {
        Ok(stream) => {
            record(Check::Parse, Ok(()));
            stream
        }
        Err(error) => {
            record(Check::Parse, Err(error.to_string()));
            return Ok(());
        }
    };

    record(Check::Roundtrip, check_roundtrip(&stream, &input));

    let json = dir.join("in.json");

    if json.is_file() {
        let json = fs::read(json)?;
        record(Check::Json, check_json(&stream, &json));
    }

    Ok(())
}

fn check_roundtrip(stream: &yaml::Stream, input: &[u8]) -> Result<(), String> {
    let mut written = Vec::new();

    if let Err(error) = stream.write_to(&mut written) {
        return Err(format!("write_to failed: {error}"));
    }

    if written != input {
        return Err(format!(
            "write_to differs:\n expected: {:?}\n   actual: {:?}",
            input.as_bstr(),
            written.as_bstr()
        ));
    }

    let displayed = stream.to_string();

    if displayed.as_bytes() != input {
        return Err(format!(
            "Display differs:\n expected: {:?}\n   actual: {:?}",
            input.as_bstr(),
            displayed.as_bytes().as_bstr()
        ));
    }

    Ok(())
}

fn check_json(stream: &yaml::Stream, json: &[u8]) -> Result<(), String> {
    let expected = serde_json::Deserializer::from_slice(json)
        .into_iter::<serde_json::Value>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("bad in.json: {e}"))?;

    let actual = stream
        .documents()
        .iter()
        .map(|doc| to_json(&doc.as_ref(), 0))
        .collect::<Result<Vec<_>, _>>()?;

    let same =
        actual.len() == expected.len() && actual.iter().zip(&expected).all(|(a, b)| json_eq(a, b));

    if !same {
        let expected = serde_json::Value::Array(expected);
        let actual = serde_json::Value::Array(actual);
        return Err(format!(
            "documents differ:\n expected: {expected}\n   actual: {actual}"
        ));
    }

    Ok(())
}

/// Aliases nested deeper than this are taken to be recursive.
const MAX_DEPTH: usize = 128;

/// Tags which make a scalar a string under the core schema. The non-specific
/// tag `!` does the same for a plain scalar.
const STR_TAGS: [&str; 3] = ["!!str", "!<tag:yaml.org,2002:str>", "!"];

fn to_json(value: &yaml::Value<'_>, depth: usize) -> Result<serde_json::Value, String> {
    use serde_json::Value as J;

    if depth > MAX_DEPTH {
        return Err(String::from("aliases nested too deep"));
    }

    if let Some(name) = value.alias() {
        let Some(target) = value.resolve_alias() else {
            return Err(format!("unresolved alias: *{name}"));
        };

        return to_json(&target, depth + 1);
    }

    let is_scalar = !matches!(
        value.as_any(),
        yaml::Any::Mapping(..) | yaml::Any::Sequence(..)
    );

    if is_scalar
        && value
            .tag()
            .is_some_and(|t| STR_TAGS.iter().any(|s| t == *s))
    {
        let text = match value.as_bstr() {
            Some(s) => s.to_str_lossy().into_owned(),
            None => value.to_string(),
        };

        return Ok(J::String(text));
    }

    Ok(match value.as_any() {
        yaml::Any::Null => J::Null,
        yaml::Any::Bool(b) => J::Bool(b),
        yaml::Any::Number(n) => {
            if let Some(n) = n.as_u64() {
                J::from(n)
            } else if let Some(n) = n.as_i64() {
                J::from(n)
            } else if let Some(n) = n.as_f64() {
                serde_json::Number::from_f64(n).map_or(J::Null, J::Number)
            } else {
                return Err(format!("number out of range: {:?}", n.as_raw()));
            }
        }
        yaml::Any::String(s) => J::String(s.to_str_lossy().into_owned()),
        yaml::Any::Sequence(seq) => J::Array(
            seq.iter()
                .map(|v| to_json(&v, depth + 1))
                .collect::<Result<_, _>>()?,
        ),
        yaml::Any::Mapping(map) => {
            let mut out = serde_json::Map::new();

            for (key, value) in map.entries() {
                let key = match key.as_value() {
                    Some(key) if key.alias().is_some() => json_key(&key, depth + 1)?,
                    _ => key.as_bstr().to_str_lossy().into_owned(),
                };

                out.insert(key, to_json(&value, depth + 1)?);
            }

            J::Object(out)
        }
        yaml::Any::Raw(raw) => {
            return Err(format!("raw value: {:?}", raw.as_bstr()));
        }
        any => return Err(format!("unsupported value: {any:?}")),
    })
}

/// The JSON key for an alias used as a key, which names a scalar.
fn json_key(key: &yaml::Value<'_>, depth: usize) -> Result<String, String> {
    match to_json(key, depth)? {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Null => Ok(String::new()),
        other => Ok(other.to_string()),
    }
}

/// Compare JSON values, treating numbers by value (`1` == `1.0`).
fn json_eq(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value as J;

    match (a, b) {
        (J::Number(a), J::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => a == b || x == y,
            _ => a == b,
        },
        (J::Array(a), J::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| json_eq(a, b))
        }
        (J::Object(a), J::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|w| json_eq(v, w)))
        }
        _ => a == b,
    }
}
