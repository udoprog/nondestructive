use alloc::string::ToString;
use alloc::vec::Vec;

use anyhow::Result;

use crate::yaml::{self, Any, ErrorKind};

fn strings(stream: &yaml::Stream) -> Vec<Option<&str>> {
    stream
        .documents()
        .iter()
        .map(|d| d.as_ref().as_str())
        .collect()
}

#[test]
fn round_trip() -> Result<()> {
    for input in [
        "",
        "\n",
        "# only a comment\n",
        "...\n",
        "a\n",
        "--- a\n--- b\n",
        "%YAML 1.2\n---\na: 1\n...\n%YAML 1.2\n---\nb: 2\n",
        "- 1\n\n# between\n---\n- 2\n... # end\n",
        "---\n---\n",
        "a\n...\n# no document\n...\n--- b\n",
        "--- |\n%!PS\n...\n",
        "first\nsecond\n...\n",
    ] {
        let stream = yaml::stream_from_slice(input)?;
        assert_eq!(stream.to_string(), input, "{input:?}");

        let mut out = Vec::new();
        stream.write_to(&mut out)?;
        assert_eq!(out, input.as_bytes(), "{input:?}");
    }

    Ok(())
}

#[test]
fn documents() -> Result<()> {
    let stream = yaml::stream_from_slice("")?;
    assert!(stream.documents().is_empty());

    let stream = yaml::stream_from_slice("# comment\n...\n")?;
    assert!(stream.documents().is_empty());

    let stream = yaml::stream_from_slice("---\n---\n")?;
    let nulls = stream
        .documents()
        .iter()
        .all(|d| matches!(d.as_ref().as_any(), Any::Null));
    assert_eq!(stream.documents().len(), 2);
    assert!(nulls);

    let stream = yaml::stream_from_slice("a\n...\n# no document\n...\n--- b\n")?;
    assert_eq!(strings(&stream), [Some("a"), Some("b")]);

    let stream = yaml::stream_from_slice("first\nsecond\n...\n--- |\n%!PS\n")?;
    assert_eq!(strings(&stream), [Some("first second"), Some("%!PS\n")]);
    Ok(())
}

#[test]
fn edit_document() -> Result<()> {
    let mut stream = yaml::stream_from_slice("--- a\n--- b # keep\n...\n")?;

    if let Some(doc) = stream.documents_mut().get_mut(1) {
        doc.as_mut().set_u32(2);
    }

    assert_eq!(stream.to_string(), "--- a\n--- 2 # keep\n...\n");
    Ok(())
}

#[test]
fn errors() {
    for (input, kind) in [
        ("--- [a]\nb\n", ErrorKind::ExpectedDocumentEnd),
        ("a\n... b\n", ErrorKind::ExpectedDocumentEnd),
        ("a: 1\nb\nc: 2\n", ErrorKind::BadMappingSeparator),
    ] {
        let err = yaml::stream_from_slice(input).unwrap_err();
        assert_eq!(*err.kind(), kind, "{input:?}");
    }
}

#[test]
fn single_document() -> Result<()> {
    let doc = yaml::from_slice("a: 1\n...\n")?;
    assert_eq!(doc.to_string(), "a: 1\n...\n");

    let err = yaml::from_slice("a\n...\nb\n").unwrap_err();
    assert_eq!(*err.kind(), ErrorKind::ExpectedEof);
    Ok(())
}
