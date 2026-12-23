//! The text between two entries stays with the entry it belongs to.

use alloc::string::ToString;

use anyhow::{Context, Result};

use crate::yaml::{self, Block, Chomp, Document, MappingMut, Null, SequenceMut};

#[track_caller]
fn mapping(input: &str, edit: impl FnOnce(MappingMut<'_>), expected: &str) {
    let mut doc = yaml::from_slice(input).unwrap();
    edit(doc.as_mut().into_mapping_mut().unwrap());
    check(&doc, expected);
}

#[track_caller]
fn sequence(input: &str, edit: impl FnOnce(SequenceMut<'_>), expected: &str) {
    let mut doc = yaml::from_slice(input).unwrap();
    edit(doc.as_mut().into_sequence_mut().unwrap());
    check(&doc, expected);
}

#[track_caller]
fn check(doc: &Document, expected: &str) {
    assert_eq!(doc.to_string(), expected);
    serde_yaml::from_str::<serde_yaml::Value>(expected).unwrap();
    yaml::from_slice(expected).unwrap();
}

fn string<'a>(doc: &'a Document, key: &str) -> Result<&'a str> {
    let root = doc.as_ref().as_mapping().context("not a mapping")?;
    let value = root.get(key).context("missing key")?;
    value.as_str().context("not a string")
}

#[test]
fn remove_takes_own_comment() {
    const ITEMS: &str = "- 1 # one\n- 2 # two\n- 3 # three\n";
    const INPUT: &str = "a: 1 # one\nb: 2 # two\nc: 3 # three\n";

    let remove = |key: &'static str| move |mut m: MappingMut<'_>| assert!(m.remove(key));
    mapping(INPUT, remove("a"), "b: 2 # two\nc: 3 # three\n");
    mapping(INPUT, remove("b"), "a: 1 # one\nc: 3 # three\n");
    mapping(INPUT, remove("c"), "a: 1 # one\nb: 2 # two\n");
    mapping("a: 1 # one\nb: 2 # two", remove("b"), "a: 1 # one");
    mapping(
        "a: 1\n\n# about b\nb: 2\n\n# about c\nc: 3\n",
        remove("b"),
        "a: 1\n\n# about c\nc: 3\n",
    );

    let remove = |index| move |mut s: SequenceMut<'_>| assert!(s.remove(index));
    sequence(ITEMS, remove(0), "- 2 # two\n- 3 # three\n");
    sequence(ITEMS, remove(1), "- 1 # one\n- 3 # three\n");
    sequence(ITEMS, remove(2), "- 1 # one\n- 2 # two\n");
}

#[test]
fn append_leaves_comment() {
    mapping(
        "a: 1 # one\n",
        |mut m| m.insert_u32("b", 2),
        "a: 1 # one\nb: 2\n",
    );
    mapping(
        "a: 1 # one",
        |mut m| m.insert_u32("b", 2),
        "a: 1 # one\nb: 2",
    );
    mapping(
        "a:  # one\n",
        |mut m| m.insert_u32("b", 2),
        "a:  # one\nb: 2\n",
    );
    sequence("- 1 # one\n", |mut s| s.push_u32(2), "- 1 # one\n- 2\n");

    mapping(
        "a:\n  b: 1 # one\nc: 3\n",
        |m| {
            let mut a = m.get_into_mut("a").unwrap().into_mapping_mut().unwrap();
            a.insert_u32("d", 2);
        },
        "a:\n  b: 1 # one\n  d: 2\nc: 3\n",
    );

    sequence(
        "- - 1 # one\n- 3\n",
        |s| {
            let mut first = s.get_into_mut(0).unwrap().into_sequence_mut().unwrap();
            first.push_u32(2);
        },
        "- - 1 # one\n  - 2\n- 3\n",
    );
}

#[test]
fn insert_between_leaves_comment() {
    mapping(
        "a: 1 # one\n# about c\nc: 3 # three\n",
        |mut m| m.insert_u32_at(1, "b", 2),
        "a: 1 # one\nb: 2\n# about c\nc: 3 # three\n",
    );
}

#[test]
fn comment_moves_to_block_header() {
    const LINES: [&str; 2] = ["x", "y"];
    const CLIP: Block = Block::Literal(Chomp::Clip);

    let set = |mut m: MappingMut<'_>| m.get_mut("a").unwrap().set_block(LINES, CLIP);
    mapping("a: 1 # c\nb: 2\n", set, "a: | # c\n  x\n  y\nb: 2\n");
    mapping("a: 1 # c", set, "a: | # c\n  x\n  y\n");
    mapping("a: # c\nb: 2\n", set, "a: | # c\n  x\n  y\nb: 2\n");
    mapping("a: 1  \nb: 2\n", set, "a: |\n  x\n  y\nb: 2\n");

    let insert = |mut m: MappingMut<'_>| m.insert_block("a", LINES, CLIP);
    mapping("a: 1 # c+\nb: 2\n", insert, "a: | # c+\n  x\n  y\nb: 2\n");

    sequence(
        "- 1 # c\n\n- 2\n",
        |s| {
            let mut first = s.get_into_mut(0).unwrap().make_mapping();
            first.insert_block("k", LINES, Block::Literal(Chomp::Strip));
        },
        "- k: |- # c\n    x\n    y\n\n- 2\n",
    );

    let mut doc = yaml::from_slice("--- &r '' \n").unwrap();
    doc.as_mut().set_block(["x"], Block::Literal(Chomp::Strip));
    check(&doc, "--- &r |-\n  x\n");
}

#[test]
fn comment_stays_on_the_line_of_a_key() {
    mapping(
        "a: 1 # c\nb: 2\n",
        |m| {
            m.get_into_mut("a")
                .unwrap()
                .make_mapping()
                .insert_u32("k", 1);
        },
        "a: # c\n  k: 1\nb: 2\n",
    );
    mapping(
        "a: # c\nb: 2\n",
        |m| m.get_into_mut("a").unwrap().make_sequence().push_u32(1),
        "a: # c\n  - 1\nb: 2\n",
    );
}

/// The comment after the last entry of a collection goes away with it.
#[test]
fn replacing_a_collection_drops_its_last_comment() {
    mapping(
        "a: # c\n  k: 1 # one\n# about b\nb: 2\n",
        |mut m| m.get_mut("a").unwrap().set_u32(1),
        "a: # c\n  1\n# about b\nb: 2\n",
    );
    mapping(
        "a: [1] # c\nb: 2\n",
        |mut m| m.get_mut("a").unwrap().set_u32(1),
        "a: 1 # c\nb: 2\n",
    );
}

#[test]
fn removal_next_to_a_block() -> Result<()> {
    let remove = |key: &'static str| move |mut m: MappingMut<'_>| assert!(m.remove(key));
    mapping(
        "a: |\n  x\n  y\nb: 1 # c\n",
        remove("b"),
        "a: |\n  x\n  y\n",
    );
    mapping("a: |\n  x\nb:", remove("b"), "a: |\n  x\n");
    mapping(
        "a: |+\n  x\n\nb: 1\n\n\nc: 2\n",
        remove("b"),
        "a: |+\n  x\n\nc: 2\n",
    );
    mapping("a: |+\n  x\n\nb: 1", remove("b"), "a: |+\n  x\n\n");
    mapping("a: |+\n  x\n\n\nb: 1\n", remove("a"), "b: 1\n");

    for input in [
        "a: |+\n  x\n\nb: 1\n\n\nc: 2\n",
        "a: |+\n  x\n\nb: 1",
        "a: |+\n  x\n\nb: 1\n\n",
    ] {
        let mut doc = yaml::from_slice(input)?;
        doc.as_mut()
            .as_mapping_mut()
            .context("not a mapping")?
            .remove("b");
        assert_eq!(string(&doc, "a")?, "x\n\n");
        assert_eq!(string(&yaml::from_slice(doc.to_string())?, "a")?, "x\n\n");
    }

    Ok(())
}

#[test]
fn additions_next_to_a_block() -> Result<()> {
    let append = |mut m: MappingMut<'_>| m.insert_u32("b", 1);
    mapping("a: |+\n  x\n\n\n", append, "a: |+\n  x\n\n\nb: 1\n");
    mapping("a: |+\n  x\n\n# c\n", append, "a: |+\n  x\n\nb: 1\n# c\n");
    mapping(
        "a: |+\n  x\n\n\nc: 1\n",
        |mut m| m.insert_u32_at(1, "b", 1),
        "a: |+\n  x\n\n\nb: 1\nc: 1\n",
    );
    sequence(
        "- |+\n  x\n\n\n",
        |mut s| s.push_u32(1),
        "- |+\n  x\n\n\n- 1\n",
    );

    // Without a final line break, the value has none either.
    mapping("a: |\n  x", append, "a: |-\n  x\nb: 1");
    mapping("a: >+ # c\n  x", append, "a: >- # c\n  x\nb: 1");
    mapping("a: |-\n  x", append, "a: |-\n  x\nb: 1");

    // One which was built, as opposed to parsed.
    let mut doc = yaml::from_slice("k: 1\n\n\nz: 2\n")?;
    let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
    root.insert_block_at(1, "a", ["x"], Block::Literal(Chomp::Keep));
    root.insert_u32_at(2, "b", 1);
    root.remove("z");
    assert_eq!(doc.to_string(), "k: 1\na: |+\n  x\n\n\nb: 1\n");
    assert_eq!(string(&doc, "a")?, "x\n\n\n");
    Ok(())
}

/// A `...` marker needs a document to end.
#[test]
fn empty_root_before_a_document_end() {
    for input in ["a: 1\n...\n", "a: 1 # c\n...\n"] {
        let mut doc = yaml::from_slice(input).unwrap();
        doc.as_mut().set_null(Null::Empty);
        check(&doc, "---\n...\n");
        doc.as_mut().set_u32(1);
        check(&doc, "--- 1\n...\n");
    }

    for (input, expected) in [
        ("---\n...\n", "---\n1\n...\n"),
        ("# c\n...\n", "# c\n1\n...\n"),
        ("...\n", "1\n...\n"),
    ] {
        let mut doc = yaml::from_slice(input).unwrap();
        doc.as_mut().set_u32(1);
        check(&doc, expected);
    }

    let mut doc = yaml::from_slice("# c\na: 1\n...\n").unwrap();
    doc.as_mut().into_mapping_mut().unwrap().clear();
    check(&doc, "# c\n---\n\n...\n");
    doc.as_mut().into_mapping_mut().unwrap().insert_u32("b", 1);
    check(&doc, "# c\n---\nb: 1\n...\n");
}

#[test]
fn crlf() {
    const CLIP: Block = Block::Literal(Chomp::Clip);

    mapping(
        "a: 1\r\nb: 2\r\n",
        |mut m| m.insert_u32("c", 3),
        "a: 1\r\nb: 2\r\nc: 3\r\n",
    );
    sequence(
        "- 1\r\n- 2\r\n",
        |mut s| s.push_u32(3),
        "- 1\r\n- 2\r\n- 3\r\n",
    );
    sequence("- 1 # c\r\n", |mut s| s.push_u32(2), "- 1 # c\r\n- 2\r\n");
    mapping(
        "a: 1\r\nb: 2\r\n",
        |m| {
            m.get_into_mut("a")
                .unwrap()
                .make_mapping()
                .insert_u32("k", 1);
        },
        "a:\r\n  k: 1\r\nb: 2\r\n",
    );
    mapping(
        "a: 1\r\nb: 2\r\n",
        |m| m.get_into_mut("a").unwrap().make_sequence().push_u32(1),
        "a:\r\n  - 1\r\nb: 2\r\n",
    );
    mapping(
        "a: 1 # c\r\nb: 2\r\n",
        |mut m| m.get_mut("a").unwrap().set_block(["x", "y"], CLIP),
        "a: | # c\r\n  x\r\n  y\r\nb: 2\r\n",
    );
    mapping(
        "a: |\r\n  x\r\n",
        |mut m| m.insert_u32("b", 1),
        "a: |\r\n  x\r\nb: 1\r\n",
    );
    mapping(
        "a: |+\r\n  x\r\n\r\n",
        |mut m| m.insert_u32("b", 1),
        "a: |+\r\n  x\r\n\r\nb: 1\r\n",
    );
    mapping(
        "a: |\r\n  x\r\nb: 1",
        |mut m| assert!(m.remove("b")),
        "a: |\r\n  x\r\n",
    );
    // The value of an explicit key goes on a line of its own.
    mapping(
        "? a\r\n",
        |mut m| m.get_mut("a").unwrap().set_u32(1),
        "? a\r\n: 1\r\n",
    );
}
