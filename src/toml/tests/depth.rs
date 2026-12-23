use core::fmt::Write;

use alloc::format;
use alloc::string::{String, ToString};

use crate::toml::{self, ArrayMut, Document, ErrorKind};

/// The number of tables and arrays a value may be inside of.
const LIMIT: usize = 128;

/// A dotted key of `n` segments.
fn key(n: usize) -> String {
    alloc::vec!["a"; n].join(".")
}

/// `n` arrays inside of each other, the innermost one empty.
fn arrays(n: usize) -> String {
    format!("{}{}", "[".repeat(n), "]".repeat(n))
}

#[track_caller]
fn accept(input: &str) -> Document {
    let doc = toml::from_slice(input).unwrap();
    assert_eq!(doc.to_string(), input);
    // Walks the document recursively.
    assert_ne!(format!("{:?}", doc.as_ref()), "");
    doc
}

#[track_caller]
fn reject(input: &str) {
    let error = toml::from_slice(input).unwrap_err();
    assert_eq!(*error.kind(), ErrorKind::TooDeep);
}

#[test]
fn dotted_keys() {
    accept(&format!("{} = 1\n", key(LIMIT + 1)));
    reject(&format!("{} = 1\n", key(LIMIT + 2)));
    reject(&format!("{} = 1\n", key(100_000)));

    let input = format!("{} = 1\n", key(LIMIT + 2));
    let error = toml::from_slice(&input).unwrap_err();
    assert_eq!(error.span(), 2 * (LIMIT + 1)..2 * (LIMIT + 1) + 1);
}

/// The size of what is stored for a document should grow with its text, not
/// with its text times its depth.
#[test]
fn stored_size() {
    #[track_caller]
    fn check(input: impl Fn(&str) -> String, edit: impl Fn(&mut Document)) {
        let size = |n: usize| {
            // Long segments outweigh everything else stored for a table.
            let path = alloc::vec!["a".repeat(200); n].join(".");
            let mut doc = accept(&input(&path));
            edit(&mut doc);
            format!("{:?}", doc.data()).len()
        };

        let (half, full) = (size(LIMIT / 2), size(LIMIT));
        assert!(full < half / 2 * 5, "{half} to {full}");
    }

    check(|path| format!("{path} = 1\n"), |_| {});
    check(|path| format!("x = {{ {path} = 1 }}\n"), |_| {});
    check(|path| format!("[{path}]\n"), |_| {});
    check(|path| format!("[[{path}]]\n"), |_| {});

    // The first table gets a header, and the ones below it a new section.
    check(
        |path| format!("[{path}]\n"),
        |doc| {
            let mut root = doc.as_mut().into_table_mut().unwrap();
            let mut first = root.get_mut("a".repeat(200)).unwrap();
            first.as_table_mut().unwrap().insert_i64("b", 1);
        },
    );
}

#[test]
fn headers() {
    accept(&format!("[{}]\n", key(LIMIT + 1)));
    reject(&format!("[{}]\n", key(LIMIT + 2)));
    reject(&format!("[{}]\n", key(100_000)));

    accept(&format!("[{}]\nb = 1\n", key(LIMIT)));
    reject(&format!("[{}]\nb = 1\n", key(LIMIT + 1)));
    accept(&format!("[{}]\nb.c = 1\n", key(LIMIT - 1)));
    reject(&format!("[{}]\nb.c = 1\n", key(LIMIT)));

    // The section of a table does not count for the ones after it.
    accept(&format!("[{}]\n[b]\n{} = 1\n", key(LIMIT), key(LIMIT)));
}

#[test]
fn arrays_of_tables() {
    accept(&format!("[[{}]]\n", key(LIMIT)));
    reject(&format!("[[{}]]\n", key(LIMIT + 1)));
    accept(&format!("[[{}]]\nb = 1\n", key(LIMIT - 1)));
    reject(&format!("[[{}]]\nb = 1\n", key(LIMIT)));

    // Each array a header goes through is a level of its own.
    let nested = |n: usize| {
        (1..=n).fold(String::new(), |mut out, n| {
            _ = writeln!(out, "[[{}]]", key(n));
            out
        })
    };

    accept(&nested(LIMIT / 2));
    reject(&nested(LIMIT / 2 + 1));
    accept(&format!("{}[{}.b]\n", nested(LIMIT / 2), key(LIMIT / 2)));
    reject(&format!("{}[{}.b.c]\n", nested(LIMIT / 2), key(LIMIT / 2)));
}

#[test]
fn inline_values() {
    accept(&format!("a = {}\n", arrays(LIMIT + 1)));
    reject(&format!("a = {}\n", arrays(LIMIT + 2)));

    // Keys, headers, arrays and inline tables count together.
    accept(&format!("[a.a]\na.a = {}\n", arrays(LIMIT - 2)));
    reject(&format!("[a.a]\na.a = {}\n", arrays(LIMIT - 1)));
    accept(&format!("a = [{{ {} = 1 }}]\n", key(LIMIT - 1)));
    reject(&format!("a = [{{ {} = 1 }}]\n", key(LIMIT)));
    reject(&format!("a = {{ {} = 1 }}\n", key(100_000)));
}

#[test]
fn set_raw() {
    #[track_caller]
    fn check(input: &str, path: &[&str], n: usize) {
        let mut doc = toml::from_slice(input).unwrap();

        let mut set = |text: &str| {
            let mut value = doc.as_mut();

            for key in path {
                value = match *key {
                    "0" => value.into_array_mut().unwrap().get_into_mut(0).unwrap(),
                    key => value.into_table_mut().unwrap().get_into_mut(key).unwrap(),
                };
            }

            let result = value.set_raw(text);
            (result, doc.to_string())
        };

        let (result, output) = set(&arrays(n + 1));
        assert_eq!(*result.unwrap_err().kind(), ErrorKind::TooDeep);
        assert_eq!(output, input);

        let (result, output) = set(&arrays(n));
        result.unwrap();
        accept(&output);
    }

    check("a = 1\n", &["a"], LIMIT + 1);
    check("b = [2]\na = 1\n", &["a"], LIMIT + 1);
    check("[a.b]\nc.d = 1\n", &["a", "b", "c", "d"], LIMIT - 2);
    check("[a.b]\nc.d = 1\n", &["a", "b", "c"], LIMIT - 1);
    check("[[a]]\nb = 1\n", &["a", "0", "b"], LIMIT - 1);
    check("a = [{ b.c = 1 }]\n", &["a", "0", "b", "c"], LIMIT - 2);
}

#[test]
fn edits_past_the_limit() {
    fn nest(mut array: ArrayMut<'_>, n: usize) {
        if let Some(n) = n.checked_sub(1) {
            nest(array.push_array(), n);
        }
    }

    let mut doc = toml::from_slice("a = []\nb = 1\n").unwrap();
    let mut root = doc.as_mut().into_table_mut().unwrap();
    let entry = root.as_ref().copy_entry("b").unwrap();
    nest(root.get_mut("a").unwrap().into_array_mut().unwrap(), 200);

    let output = format!("a = {}\nb = 1\n", arrays(201));
    assert_eq!(doc.to_string(), output);
    reject(&output);

    // An edit which reads the document again gives the error.
    let mut root = doc.as_mut().into_table_mut().unwrap();
    let error = root.insert_entry("c", &entry).unwrap_err();
    assert_eq!(*error.kind(), ErrorKind::TooDeep);
    assert_eq!(doc.to_string(), output);

    let mut root = doc.as_mut().into_table_mut().unwrap();
    assert!(root.remove("a"));
    accept(&doc.to_string());
}
