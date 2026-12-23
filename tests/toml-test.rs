//! Runs every case of the vendored [toml-test] against the TOML parser.
//!
//! [toml-test]: https://github.com/toml-lang/toml-test
//!
//! Cases are `valid/**/*.toml` with a tagged JSON file beside each, and
//! `invalid/**/*.toml`. Per case the following checks run:
//!
//! * `error`: an invalid case parsed successfully.
//! * `parse`: a valid case failed to parse.
//! * `panic`: parsing panicked (always a bug, invalid case or not).
//! * `roundtrip`: `write_to` or `Display` does not reproduce the input byte
//!   for byte.
//! * `json`: the parsed document does not match the case's tagged JSON.
//! * `edit`: after inserting a key into every table, inserting a key at the
//!   start and a table in the middle of every table, or removing the last key
//!   of every table, the output does not parse back to the edited values.
//! * `pretty`: pretty printed under several formats, the output does not
//!   parse back to the same values, differs between `Display` and
//!   `write_pretty_to`, or changes when it is pretty printed again.
//!
//! Failures that are known are listed in `tests/toml-test/known-failures.txt`
//! as `<case> <check>` lines. The test fails when an unlisted check fails or
//! a listed one starts passing.
//!
//! Environment variables:
//!
//! * `TOML_TEST_REPORT=1` prints every failure with its reason.
//! * `TOML_TEST_BLESS=1` rewrites the known-failures list from the current
//!   results.

#![cfg(feature = "toml")]

use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::panic;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use bstr::ByteSlice;
use nondestructive::toml;
use serde_json::Value as J;

const KNOWN_FAILURES: &str = "known-failures.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Check {
    Error,
    Parse,
    Panic,
    Roundtrip,
    Json,
    Edit,
    Pretty,
}

impl Check {
    const ALL: [Check; 7] = [
        Check::Error,
        Check::Parse,
        Check::Panic,
        Check::Roundtrip,
        Check::Json,
        Check::Edit,
        Check::Pretty,
    ];

    fn name(self) -> &'static str {
        match self {
            Check::Error => "error",
            Check::Parse => "parse",
            Check::Panic => "panic",
            Check::Roundtrip => "roundtrip",
            Check::Json => "json",
            Check::Edit => "edit",
            Check::Pretty => "pretty",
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
fn toml_test() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("toml-test");
    let data = root.join("data");

    if !data.is_dir() {
        println!(
            "skipping: {} is missing, see tests/toml-test/README.md",
            data.display()
        );
        return Ok(());
    }

    let mut cases = Vec::new();
    collect_cases(&data, &data, &mut cases)?;
    cases.sort();

    // Silence the default panic output for parser panics, they are recorded.
    let hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));

    let mut failures = Vec::new();
    let mut counts = [(0usize, 0usize); Check::ALL.len()];

    for (id, path) in &cases {
        run_case(id, path, &mut failures, &mut counts).with_context(|| format!("case {id}"))?;
    }

    panic::set_hook(hook);

    let known_path = root.join(KNOWN_FAILURES);
    let known = read_known(&known_path)?;
    let actual = failures
        .iter()
        .map(|f| (f.case.clone(), f.check))
        .collect::<BTreeSet<_>>();

    let mut summary = String::new();
    writeln!(summary, "toml-test: {} cases", cases.len())?;

    for check in Check::ALL {
        let (pass, total) = counts[check as usize];
        writeln!(summary, "  {:<9} {pass}/{total} passed", check.name())?;
    }

    if env::var_os("TOML_TEST_REPORT").is_some() {
        for f in &failures {
            let reason = f.reason.replace('\n', "\n    ");
            writeln!(summary, "{} {}: {reason}", f.case, f.check.name())?;
        }
    }

    println!("{summary}");

    if env::var_os("TOML_TEST_BLESS").is_some() {
        let mut out = String::from(
            "# Known toml-test failures as `<case> <check>`.\n\
             # Regenerate with `TOML_TEST_BLESS=1 cargo test --test toml-test`.\n",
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
        bail!("{problems}\nUpdate the list with `TOML_TEST_BLESS=1 cargo test --test toml-test`");
    }

    Ok(())
}

/// Collect every `.toml` file, identified by its path relative to the data
/// root without the extension (`valid/array/array`).
fn collect_cases(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for e in fs::read_dir(dir)? {
        let path = e?.path();

        if path.is_dir() {
            collect_cases(root, &path, out)?;
        } else if path.extension().is_some_and(|e| e == "toml") {
            let id = path
                .with_extension("")
                .strip_prefix(root)?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((id, path));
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
    path: &Path,
    failures: &mut Vec<Failure>,
    counts: &mut [(usize, usize); Check::ALL.len()],
) -> Result<()> {
    let input = fs::read(path)?;
    let expect_error = id.starts_with("invalid/");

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

    let parsed = match panic::catch_unwind(|| toml::from_slice(&input)) {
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
                Ok(_) => Err(String::from("accepted invalid toml")),
                Err(_) => Ok(()),
            },
        );

        return Ok(());
    }

    let doc = match parsed {
        Ok(doc) => {
            record(Check::Parse, Ok(()));
            doc
        }
        Err(error) => {
            record(Check::Parse, Err(error.to_string()));
            return Ok(());
        }
    };

    record(Check::Roundtrip, check_roundtrip(&doc, &input));

    let json = path.with_extension("json");

    if json.is_file() {
        let json = fs::read(json)?;
        record(Check::Json, check_json(&doc, &json));
        record(Check::Edit, check_edit(&doc));
        record(Check::Pretty, check_pretty(&doc));
    }

    Ok(())
}

fn tables(value: toml::Value<'_>, out: &mut Vec<toml::Id>) {
    match value.as_any() {
        toml::Any::Table(table) => {
            out.push(table.id());

            for (_, value) in table {
                tables(value, out);
            }
        }
        toml::Any::Array(array) => {
            for value in array {
                tables(value, out);
            }
        }
        _ => {}
    }
}

fn check_edit(doc: &toml::Document) -> Result<(), String> {
    let mut ids = Vec::new();
    tables(doc.as_ref(), &mut ids);

    let mut inserted = doc.clone();

    for &id in &ids {
        if let Some(mut table) = inserted.value_mut(id).into_table_mut() {
            table.insert_i64("toml-test-edit", 1);
        }
    }

    let mut inserted_at = doc.clone();

    for &id in &ids {
        if let Some(mut table) = inserted_at.value_mut(id).into_table_mut() {
            table.insert_i64_at(0, "toml-test-edit", 1);
            let middle = table.len() / 2;
            table
                .insert_table_at(middle, "toml-test-table")
                .insert_i64("k", 2);
        }
    }

    let mut removed = doc.clone();

    for &id in &ids {
        if let Some(mut table) = removed.value_mut(id).into_table_mut() {
            let last = table.as_ref().iter().next_back().map(|(k, _)| k.to_owned());

            if let Some(last) = last {
                table.remove(last);
            }
        }
    }

    for (what, doc) in [
        ("insert", inserted),
        ("insert at", inserted_at),
        ("remove", removed),
    ] {
        let output = doc.to_string();
        let reparsed = toml::from_slice(&output)
            .map_err(|e| format!("{what}: output does not parse: {e}\n{output}"))?;
        let expected = to_json(&doc.as_ref())?;
        let actual = to_json(&reparsed.as_ref())?;

        if !json_eq(&actual, &expected) {
            return Err(format!(
                "{what}: output differs:\n expected: {expected}\n   actual: {actual}\n{output}"
            ));
        }
    }

    Ok(())
}

fn formats() -> [toml::Format; 5] {
    use toml::{Format, Layout, Quotes};

    [
        Format::new(),
        Format::new().layout(Layout::Inline).quotes(Quotes::Basic),
        Format::new()
            .layout(Layout::Expanded)
            .quotes(Quotes::Literal)
            .indent(2)
            .indent_tables(true),
        Format::new().quotes(Quotes::Literal).bare_keys(false),
        Format::new()
            .layout(Layout::Expanded)
            .quotes(Quotes::Basic)
            .indent(0),
    ]
}

fn check_pretty(doc: &toml::Document) -> Result<(), String> {
    let expected = to_json(&doc.as_ref())?;

    for format in formats() {
        let output = doc.pretty(&format).to_string();

        let mut written = Vec::new();

        if let Err(error) = doc.write_pretty_to(&mut written, &format) {
            return Err(format!("{format:?}: write_pretty_to failed: {error}"));
        }

        if written != output.as_bytes() {
            return Err(format!(
                "{format:?}: write_pretty_to differs from Display:\n Display: {output:?}\n   write: {:?}",
                written.as_bstr()
            ));
        }

        let reparsed = toml::from_slice(&output)
            .map_err(|e| format!("{format:?}: output does not parse: {e}\n{output}"))?;
        let actual = to_json(&reparsed.as_ref())?;

        if !json_eq(&actual, &expected) {
            return Err(format!(
                "{format:?}: output differs:\n expected: {expected}\n   actual: {actual}\n{output}"
            ));
        }

        let again = reparsed.pretty(&format).to_string();

        if again != output {
            return Err(format!(
                "{format:?}: not idempotent:\n  first: {output:?}\n second: {again:?}"
            ));
        }
    }

    Ok(())
}

fn check_roundtrip(doc: &toml::Document, input: &[u8]) -> Result<(), String> {
    let mut written = Vec::new();

    if let Err(error) = doc.write_to(&mut written) {
        return Err(format!("write_to failed: {error}"));
    }

    if written != input {
        return Err(format!(
            "write_to differs:\n expected: {:?}\n   actual: {:?}",
            input.as_bstr(),
            written.as_bstr()
        ));
    }

    let displayed = doc.to_string();

    if displayed.as_bytes() != input {
        return Err(format!(
            "Display differs:\n expected: {:?}\n   actual: {:?}",
            input.as_bstr(),
            displayed.as_bytes().as_bstr()
        ));
    }

    Ok(())
}

fn check_json(doc: &toml::Document, json: &[u8]) -> Result<(), String> {
    let expected: J = serde_json::from_slice(json).map_err(|e| format!("bad json: {e}"))?;
    let actual = to_json(&doc.as_ref())?;

    if !json_eq(&actual, &expected) {
        return Err(format!(
            "document differs:\n expected: {expected}\n   actual: {actual}"
        ));
    }

    Ok(())
}

fn tagged(ty: &str, value: &str) -> J {
    serde_json::json!({ "type": ty, "value": value })
}

/// Convert a value into toml-test's tagged JSON.
fn to_json(value: &toml::Value<'_>) -> Result<J, String> {
    Ok(match value.as_any() {
        toml::Any::Table(table) => J::Object(
            table
                .iter()
                .map(|(k, v)| Ok((k.to_owned(), to_json(&v)?)))
                .collect::<Result<_, String>>()?,
        ),
        toml::Any::Array(array) => J::Array(
            array
                .iter()
                .map(|v| to_json(&v))
                .collect::<Result<_, _>>()?,
        ),
        toml::Any::String(s) => tagged("string", s),
        toml::Any::Integer(n) => tagged("integer", &n.to_string()),
        toml::Any::Float(f) => tagged("float", &f.to_string()),
        toml::Any::Bool(b) => tagged("bool", &b.to_string()),
        toml::Any::Datetime(dt) => {
            let ty = match (dt.date, dt.time, dt.offset) {
                (Some(_), Some(_), Some(_)) => "datetime",
                (Some(_), Some(_), None) => "datetime-local",
                (Some(_), None, _) => "date-local",
                _ => "time-local",
            };

            tagged(ty, &dt.to_string())
        }
        any => return Err(format!("unsupported value: {any:?}")),
    })
}

fn parse_float(s: &str) -> Option<f64> {
    match s.strip_prefix('+').unwrap_or(s) {
        "inf" => Some(f64::INFINITY),
        "-inf" => Some(f64::NEG_INFINITY),
        "nan" | "-nan" => Some(f64::NAN),
        s => s.replace('_', "").parse().ok(),
    }
}

/// Compare tagged JSON, with floats and integers by value.
fn json_eq(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Array(a), J::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| json_eq(a, b))
        }
        (J::Object(a), J::Object(b)) => {
            let (Some(J::String(ta)), Some(J::String(tb))) = (a.get("type"), b.get("type")) else {
                return a.len() == b.len()
                    && a.iter()
                        .all(|(k, v)| b.get(k).is_some_and(|w| json_eq(v, w)));
            };

            let (Some(J::String(va)), Some(J::String(vb))) = (a.get("value"), b.get("value"))
            else {
                return false;
            };

            if ta != tb || a.len() != 2 || b.len() != 2 {
                return false;
            }

            match ta.as_str() {
                "float" => match (parse_float(va), parse_float(vb)) {
                    (Some(x), Some(y)) => x == y || (x.is_nan() && y.is_nan()),
                    _ => false,
                },
                "integer" => match (va.parse::<i64>(), vb.parse::<i64>()) {
                    (Ok(x), Ok(y)) => x == y,
                    _ => false,
                },
                _ => va == vb,
            }
        }
        _ => a == b,
    }
}
