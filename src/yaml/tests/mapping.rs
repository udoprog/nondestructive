use alloc::string::ToString;

use anyhow::{Context, Result};

use crate::yaml;

#[test]
fn mapping() -> Result<()> {
    let doc = yaml::from_slice(
        r"
        one: 1
        two: 2
        three:
          four: 4
          five: 5
        ",
    )?;

    assert_eq!(
        doc.to_string(),
        r"
        one: 1
        two: 2
        three:
          four: 4
          five: 5
        ",
    );

    Ok(())
}

#[test]
fn inline_mapping() -> Result<()> {
    let doc = yaml::from_slice(
        r"
        one: 1
        two: 2
        three:
          four: {inner: 10, inner2: 20}
          five: 5
        ",
    )?;

    assert_eq!(
        doc.to_string(),
        r"
        one: 1
        two: 2
        three:
          four: {inner: 10, inner2: 20}
          five: 5
        ",
    );

    Ok(())
}

#[test]
fn inline_mapping_only() -> Result<()> {
    let doc = yaml::from_slice(
        r"
        {one: one, two: two, three: 3,}
        ",
    )?;

    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    assert_eq!(root.get("one").and_then(|v| v.as_str()), Some("one"));
    assert_eq!(root.get("two").and_then(|v| v.as_str()), Some("two"));
    assert_eq!(root.get("three").and_then(|v| v.as_u32()), Some(3));

    assert_eq!(
        doc.to_string(),
        r"
        {one: one, two: two, three: 3,}
        ",
    );

    Ok(())
}

#[test]
fn make_preserve_whitespace() -> Result<()> {
    let mut doc = yaml::from_slice(
        r"
        string
        ",
    )?;

    let mut mapping = doc.as_mut().make_mapping();
    mapping.insert_u32("first", 1);
    mapping.insert_u32("second", 2);

    assert_eq!(
        doc.to_string(),
        r"
        first: 1
        second: 2
        "
    );

    Ok(())
}

#[test]
fn edit_element() -> Result<()> {
    let mut doc = yaml::from_slice("a:\nb:\nc:")?;

    let mapping = doc.as_ref().as_mapping().context("Missing root mapping")?;

    assert_eq!(mapping.len(), 3);

    let a = mapping.get("a").context("Missing a")?;

    let id = a.id();

    let _ = doc.value_mut(id).make_mapping();

    assert_eq!(doc.to_string(), "a:\nb:\nc:");

    let mut mapping = doc
        .value_mut(id)
        .into_mapping_mut()
        .context("Missing mapping")?;

    let mut sequence = mapping
        .insert("inner", yaml::Separator::Auto)
        .make_sequence();

    sequence.push_string("value");

    assert_eq!(doc.to_string(), "a:\n  inner:\n    - value\nb:\nc:");
    Ok(())
}

#[test]
fn mapping_nth_back() -> Result<()> {
    let doc = yaml::from_slice("a: 1\nb: 2\nc: 3\n")?;
    let map = doc.as_ref().as_mapping().context("missing mapping")?;

    assert_eq!(
        map.iter().nth_back(0).map(|(k, _)| k.as_ref()),
        Some(b"c".as_slice())
    );
    assert_eq!(
        map.iter().nth(1).map(|(k, _)| k.as_ref()),
        Some(b"b".as_slice())
    );
    assert_eq!(
        map.iter().rev().nth(1).map(|(k, _)| k.as_ref()),
        Some(b"b".as_slice())
    );
    Ok(())
}

#[test]
fn key_lexing() -> Result<()> {
    let cases: &[(&str, &[(&str, u32)])] = &[
        ("a: 1\n\"b\": 2\n'c': 3", &[("a", 1), ("b", 2), ("c", 3)]),
        ("\"a\" : 1\n'b'  : 2", &[("a", 1), ("b", 2)]),
        ("a : 1\nb\t: 2", &[("a", 1), ("b", 2)]),
        ("a: 1\nurl:x: 2", &[("a", 1), ("url:x", 2)]),
        ("a: 1\n\"b\\tc\": 2", &[("a", 1), ("b\tc", 2)]),
        (
            "{\"a\": 1, 'b': 2, \"c\" : 3, d : 4}",
            &[("a", 1), ("b", 2), ("c", 3), ("d", 4)],
        ),
    ];

    for (input, expected) in cases {
        let doc = yaml::from_slice(input)?;
        let root = doc.as_ref().as_mapping().context("missing root mapping")?;
        assert_eq!(root.len(), expected.len(), "{input:?}");

        for (key, value) in *expected {
            assert_eq!(
                root.get(key).and_then(|v| v.as_u32()),
                Some(*value),
                "{input:?}: {key:?}"
            );
        }

        assert_eq!(doc.to_string(), *input);
    }

    Ok(())
}

#[test]
fn key_lexing_edit_keeps_key_bytes() -> Result<()> {
    let mut doc = yaml::from_slice("a : 1\n'b'  : 2\n")?;
    let root = doc.as_ref().as_mapping().context("missing root mapping")?;
    let b = root.get("b").context("missing b")?.id();
    doc.value_mut(b).set_u32(3);
    assert_eq!(doc.to_string(), "a : 1\n'b'  : 3\n");
    Ok(())
}

#[test]
fn key_does_not_span_lines() {
    let err = yaml::from_slice("a: 1\nb\nc: 2").unwrap_err();
    assert_eq!(*err.kind(), yaml::ErrorKind::BadMappingSeparator);

    let err = yaml::from_slice("a: 1\n\"b\"\nc: 2").unwrap_err();
    assert_eq!(*err.kind(), yaml::ErrorKind::BadMappingSeparator);
}

#[test]
fn remove_first() -> Result<()> {
    fn remove(input: &str, path: &[&str]) -> Result<alloc::string::String> {
        let mut doc = yaml::from_slice(input)?;
        let (last, path) = path.split_last().context("empty path")?;
        let mut value = doc.as_mut();

        for key in path {
            value = value
                .into_mapping_mut()
                .context("missing mapping")?
                .get_into_mut(key)
                .context("missing key")?;
        }

        let mut mapping = value.into_mapping_mut().context("missing mapping")?;
        assert!(mapping.remove(last));
        let mut out = alloc::vec::Vec::new();
        doc.write_to(&mut out)?;
        assert_eq!(out, doc.to_string().as_bytes());
        Ok(doc.to_string())
    }

    assert_eq!(remove("a: 1\nb: 2\n", &["a"])?, "b: 2\n");
    assert_eq!(
        remove("x:\n  a: 1\n  b: 2\ny: 3\n", &["x", "a"])?,
        "x:\n  b: 2\ny: 3\n"
    );
    assert_eq!(remove("a: 1 # a\n# b\nb: 2\n", &["a"])?, "# b\nb: 2\n");
    assert_eq!(
        remove("x:\n  a: 1\n  # b\n  b: 2\n", &["x", "a"])?,
        "x:\n  # b\n  b: 2\n"
    );
    assert_eq!(remove("a: 1\r\nb: 2\r\n", &["a"])?, "b: 2\r\n");
    assert_eq!(remove("a: 1\nb: 2\nc: 3\n", &["b"])?, "a: 1\nc: 3\n");
    assert_eq!(remove("a: 1\n", &["a"])?, "\n");
    assert_eq!(remove("{a: 1, b: 2}", &["a"])?, "{b: 2}");
    assert_eq!(remove("{ a: 1 , b: 2 }", &["a"])?, "{ b: 2 }");
    assert_eq!(remove("{\n  a: 1,\n  b: 2,\n}", &["a"])?, "{\n  b: 2,\n}");
    Ok(())
}

#[test]
fn replace_value_keeps_trailing_comment() -> Result<()> {
    let mut doc = yaml::from_slice("a: hello # comment\r\nb: [x , y ]\n")?;

    let root = doc.as_ref().as_mapping().context("missing root")?;
    assert_eq!(root.get("a").and_then(|v| v.as_str()), Some("hello"));

    let mut root = doc.as_mut().into_mapping_mut().context("missing root")?;
    root.get_mut("a").context("missing a")?.set_string("world");

    let mut b = root
        .get_mut("b")
        .and_then(yaml::ValueMut::into_sequence_mut)
        .context("missing b")?;
    b.get_mut(0).context("missing b[0]")?.set_u32(1);

    assert_eq!(doc.to_string(), "a: world # comment\r\nb: [1 , y ]\n");
    Ok(())
}

#[test]
fn non_utf8_key_lookup() -> Result<()> {
    const KEY: &[u8] = b"k\xff";

    let mut doc = yaml::from_slice("one: 1")?;
    let mut root = doc
        .as_mut()
        .into_mapping_mut()
        .context("missing root mapping")?;
    root.insert_u32(KEY, 2);

    assert!(root.contains_key(KEY));
    assert_eq!(root.get_mut(KEY).and_then(|v| v.as_ref().as_u32()), Some(2));

    let mapping = doc.as_ref().as_mapping().context("missing root mapping")?;
    assert_eq!(mapping.get(KEY).and_then(|v| v.as_u32()), Some(2));
    assert_eq!(mapping.get("one").and_then(|v| v.as_u32()), Some(1));

    let root = doc
        .as_mut()
        .into_mapping_mut()
        .context("missing root mapping")?;
    let value = root.get_into_mut(KEY).context("missing key")?;
    assert_eq!(value.as_ref().as_u32(), Some(2));

    let mut root = doc
        .as_mut()
        .into_mapping_mut()
        .context("missing root mapping")?;
    assert!(root.remove(KEY));
    assert!(!root.contains_key(KEY));
    assert_eq!(doc.to_string(), "one: 1");
    Ok(())
}

/// Insert `x: 0` at `index` into the root mapping of `input`, check the output
/// and that it reads back with `x` at `index`.
fn insert_at_case(input: &str, index: usize, expected: &str) -> Result<()> {
    let mut doc = yaml::from_slice(input)?;
    let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    let before = root
        .as_ref()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect::<alloc::vec::Vec<_>>();
    root.insert_u32_at(index, "x", 0);
    assert_eq!(doc.to_string(), expected, "insert {index} into {input:?}");

    let doc = yaml::from_slice(expected)?;
    let root = doc.as_ref().as_mapping().context("not a mapping")?;
    let mut after = root
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect::<alloc::vec::Vec<_>>();
    assert_eq!(after.remove(index), ("x".to_string(), "0".to_string()));
    assert_eq!(after, before);
    Ok(())
}

#[test]
fn insert_at_block() -> Result<()> {
    let input = "\na: 1\nb: 2\nc: 3\n";
    insert_at_case(input, 0, "\nx: 0\na: 1\nb: 2\nc: 3\n")?;
    insert_at_case(input, 1, "\na: 1\nx: 0\nb: 2\nc: 3\n")?;
    insert_at_case(input, 3, "\na: 1\nb: 2\nc: 3\nx: 0\n")?;

    insert_at_case("a: 1\n", 0, "x: 0\na: 1\n")?;
    insert_at_case("a: 1\r\nb: 2\r\n", 1, "a: 1\r\nx: 0\r\nb: 2\r\n")?;
    insert_at_case("a: 1\r\nb: 2\r\n", 0, "x: 0\r\na: 1\r\nb: 2\r\n")?;

    let input = "key:\n  a: 1\n  # about b\n  b: 2\n";
    let mut doc = yaml::from_slice(input)?;
    let mut root = doc.as_mut().into_mapping_mut().context("mapping")?;
    let mut inner = root
        .get_mut("key")
        .and_then(yaml::ValueMut::into_mapping_mut)
        .context("inner mapping")?;
    inner.insert_u32_at(0, "first", 0);
    inner.insert_u32_at(2, "mid", 1);
    inner.insert_u32_at(4, "last", 3);
    assert_eq!(
        doc.to_string(),
        "key:\n  first: 0\n  a: 1\n  mid: 1\n  # about b\n  b: 2\n  last: 3\n"
    );
    Ok(())
}

#[test]
fn insert_at_block_comments() -> Result<()> {
    let input = "# head\na: 1 # one\n\n# about b\nb: 2\n";
    insert_at_case(input, 0, "# head\nx: 0\na: 1 # one\n\n# about b\nb: 2\n")?;
    insert_at_case(input, 1, "# head\na: 1 # one\nx: 0\n\n# about b\nb: 2\n")?;
    insert_at_case(input, 2, "# head\na: 1 # one\n\n# about b\nb: 2\nx: 0\n")?;
    Ok(())
}

#[test]
fn insert_at_nested_mapping() -> Result<()> {
    let input = "name: CI\non:\n  push: {}\n\njobs:\n  test:\n    runs-on: ubuntu-latest\n";
    let mut doc = yaml::from_slice(input)?;
    let mut root = doc.as_mut().into_mapping_mut().context("mapping")?;
    let index = root
        .as_ref()
        .iter()
        .position(|(k, _)| k == "jobs")
        .context("missing jobs")?;
    let mut env = root
        .insert_at(index, "env", yaml::Separator::Auto)
        .make_mapping();
    env.insert_string("RUSTFLAGS", "-D warnings");
    env.insert_string("RUSTDOCFLAGS", "-D warnings");

    assert_eq!(
        doc.to_string(),
        "name: CI\non:\n  push: {}\nenv:\n  RUSTFLAGS: -D warnings\n  RUSTDOCFLAGS: -D warnings\n\njobs:\n  test:\n    runs-on: ubuntu-latest\n"
    );
    Ok(())
}

#[test]
fn insert_at_existing_key_replaces_in_place() -> Result<()> {
    let mut doc = yaml::from_slice("a: 1\nb: 2\nc: 3\n")?;
    let mut root = doc.as_mut().into_mapping_mut().context("mapping")?;
    root.insert_u32_at(0, "c", 30);
    assert_eq!(doc.to_string(), "a: 1\nb: 2\nc: 30\n");
    Ok(())
}

#[test]
fn insert_at_flow() -> Result<()> {
    let input = "{a: 1, b: 2, c: 3}";
    insert_at_case(input, 0, "{x: 0, a: 1, b: 2, c: 3}")?;
    insert_at_case(input, 1, "{a: 1, x: 0, b: 2, c: 3}")?;
    insert_at_case(input, 3, "{a: 1, b: 2, c: 3, x: 0}")?;

    insert_at_case("{a: 1,b: 2}", 0, "{x: 0,a: 1,b: 2}")?;
    insert_at_case("{a: 1,b: 2}", 1, "{a: 1,x: 0,b: 2}")?;
    insert_at_case("{ a: 1 , b: 2 }", 0, "{ x: 0 , a: 1 , b: 2 }")?;
    insert_at_case("{ a: 1 , b: 2 }", 1, "{ a: 1 , x: 0 , b: 2 }")?;
    insert_at_case("{ a: 1 , b: 2 }", 2, "{ a: 1 , b: 2, x: 0 }")?;
    insert_at_case("{a: 1}", 0, "{x: 0, a: 1}")?;
    insert_at_case("{ a: 1 }", 0, "{ x: 0, a: 1 }")?;
    insert_at_case("{a: 1, b: 2,}", 0, "{x: 0, a: 1, b: 2,}")?;
    insert_at_case("{a: 1, b: 2,}", 2, "{a: 1, b: 2, x: 0,}")?;
    insert_at_case("{a: 1 ,}", 0, "{x: 0 , a: 1 ,}")?;
    insert_at_case("{a: 1, # c\n b: 2}", 1, "{a: 1, # c\n x: 0,\n b: 2}")?;
    Ok(())
}

#[test]
fn insert_at_flow_multiline() -> Result<()> {
    let input = "{\n  a: 1,\n  # about b\n  b: 2,\n}";
    insert_at_case(input, 0, "{\n  x: 0,\n  a: 1,\n  # about b\n  b: 2,\n}")?;
    insert_at_case(input, 1, "{\n  a: 1,\n  x: 0,\n  # about b\n  b: 2,\n}")?;
    insert_at_case(input, 2, "{\n  a: 1,\n  # about b\n  b: 2,\n  x: 0,\n}")?;

    let input = "{ # first\n  a: 1,\n  b: 2\n}";
    insert_at_case(input, 0, "{ # first\n  x: 0,\n  a: 1,\n  b: 2\n}")?;
    insert_at_case(input, 1, "{ # first\n  a: 1,\n  x: 0,\n  b: 2\n}")?;
    insert_at_case(input, 2, "{ # first\n  a: 1,\n  b: 2,\n  x: 0\n}")?;
    Ok(())
}

/// An index past the end appends instead of panicking.
#[test]
fn insert_at_out_of_bounds() -> Result<()> {
    for (input, expected) in [
        ("{a: 1}", "{a: 1, b: true, c: ~}"),
        ("a: 1\n", "a: 1\nb: true\nc: ~\n"),
        ("{}", "{b: true, c: ~}"),
    ] {
        let mut doc = yaml::from_slice(input)?;
        let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
        root.insert_bool_at(2, "b", true);
        root.insert_null_at(usize::MAX, "c", yaml::Null::Tilde);
        assert_eq!(doc.to_string(), expected, "insert into {input:?}");
    }

    Ok(())
}
