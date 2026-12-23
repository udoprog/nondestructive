use alloc::string::{String, ToString};
use alloc::vec::Vec;

use anyhow::Result;

use crate::yaml::{self, Format, Layout, Quotes};

#[track_caller]
fn pretty(input: &str, format: &Format) -> String {
    let doc = yaml::from_slice(input).expect("input should parse");
    let output = doc.pretty(format).to_string();

    let mut bytes = Vec::new();
    doc.write_pretty_to(&mut bytes, format)
        .expect("writing should work");
    assert_eq!(
        output.as_bytes(),
        bytes,
        "Display and write_pretty_to differ"
    );

    // The document itself is untouched.
    assert_eq!(doc.to_string(), input);

    // Pretty printing is idempotent.
    let again = yaml::from_slice(&output).expect("output should parse");
    assert_eq!(again.pretty(format).to_string(), output, "not idempotent");
    output
}

#[test]
fn defaults() {
    assert_eq!(Format::new(), Format::default());

    let input = "a:   1\nb:\n    c:  [1,2]\n    d:\n    -   x\n";
    assert_eq!(
        pretty(input, &Format::new()),
        "a: 1\nb:\n  c:\n    - 1\n    - 2\n  d:\n    - x\n"
    );
}

#[test]
fn line_endings() {
    let input = "# top\n---\na: {b: 1,   c: [1, 2]} # one\n\n# own line\nd:\n    - |\n     x\n      y\n\n\
                 \u{20}   - >-\n     p\n     q\n    - |+\n     z\n\n    - \"m\n      n\"\ne: 'x\n\n  y'\n\
                 f: p\n  q\n# end\n";
    let crlf = input.replace('\n', "\r\n");

    let strings = |input: &str| {
        let doc = yaml::from_slice(input).unwrap();
        let root = doc.as_ref().as_mapping().unwrap();
        let mut out = root
            .get("d")
            .unwrap()
            .as_sequence()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        out.push(root.get("e").unwrap().as_str().unwrap().to_string());
        out.push(root.get("f").unwrap().as_str().unwrap().to_string());
        out
    };

    for layout in [Layout::Block, Layout::Flow, Layout::Preserve] {
        for quotes in [Quotes::Preserve, Quotes::Single, Quotes::Double] {
            let format = Format::new().layout(layout).quotes(quotes);
            let output = pretty(&crlf, &format);
            assert!(!output.replace("\r\n", "").contains('\n'), "{output:?}");
            assert_eq!(strings(&output), strings(input));

            // Only the line endings differ from a document with LF.
            assert_eq!(output.replace("\r\n", "\n"), pretty(input, &format));
        }
    }

    let format = Format::new();
    assert_eq!(pretty("a:   1\r\nb:   2\n", &format), "a: 1\r\nb: 2\r\n");
    assert_eq!(pretty("a:   1\nb:   2\r\n", &format), "a: 1\nb: 2\n");

    let stream = yaml::stream_from_slice("--- {a: 1}\r\n--- [1]\r\n...\r\n# end\r\n").unwrap();
    assert_eq!(
        stream.pretty(&format).to_string(),
        "---\r\na: 1\r\n---\r\n- 1\r\n...\r\n# end\r\n"
    );
}

#[test]
fn indent() {
    let input = "a:\n b:\n  - c: 1\n    d: 2\n";

    assert_eq!(
        pretty(input, &Format::new().indent(4)),
        "a:\n    b:\n        - c: 1\n          d: 2\n"
    );

    // An indentation of zero is taken as one.
    assert_eq!(
        pretty(input, &Format::new().indent(0)),
        "a:\n b:\n  - c: 1\n    d: 2\n"
    );
}

#[test]
fn indent_sequences() {
    let input = "a:\n  - 1\n  - b:\n      - 2\n";

    assert_eq!(
        pretty(input, &Format::new().indent_sequences(false)),
        "a:\n- 1\n- b:\n  - 2\n"
    );

    assert_eq!(
        pretty(input, &Format::new().indent_sequences(true)),
        "a:\n  - 1\n  - b:\n      - 2\n"
    );
}

#[test]
fn layout_block() {
    let input = "a: {b: [1, 2], c: {}}\nd: [[x, y], {e: f}]\ng: []\n";

    assert_eq!(
        pretty(input, &Format::new().layout(Layout::Block)),
        "a:\n  b:\n    - 1\n    - 2\n  c: {}\nd:\n  - - x\n    - y\n  - e: f\ng: []\n"
    );
}

#[test]
fn layout_flow() {
    let input = "a:\n  b:\n    - 1\n    - 2\n  c: x\nd:\n  - - y\n";

    assert_eq!(
        pretty(input, &Format::new().layout(Layout::Flow)),
        "a: {b: [1, 2], c: x}\nd: [[y]]\n"
    );

    // The root stays in block style.
    assert_eq!(
        pretty("[1, {a: b}]\n", &Format::new().layout(Layout::Flow)),
        "- 1\n- {a: b}\n"
    );

    // Block scalars and scalars which would read differently in a flow
    // collection keep theirs in block style.
    assert_eq!(
        pretty(
            "a:\n  b: |\n    text\nc:\n  - x, y\n",
            &Format::new().layout(Layout::Flow)
        ),
        "a:\n  b: |\n    text\nc:\n  - x, y\n"
    );
}

#[test]
fn layout_preserve() {
    let input = "a:   [1,   2]\nb:\n    c: {d:   e}\n    f:\n    - g\n";

    assert_eq!(
        pretty(input, &Format::new().layout(Layout::Preserve)),
        "a: [1, 2]\nb:\n  c: {d: e}\n  f:\n    - g\n"
    );
}

#[test]
fn flow_pairs() {
    let input = "- [a: 1, b]\n- {x, y: }\n";

    assert_eq!(
        pretty(input, &Format::new().layout(Layout::Preserve)),
        "- [a: 1, b]\n- {x, y: }\n"
    );

    assert_eq!(
        pretty(input, &Format::new()),
        "- - a: 1\n  - b\n- x:\n  y:\n"
    );
}

#[test]
fn comments() {
    let input = r"# Leading.
a: 1 # Trailing.
# Before b.
b:
    # Before c.
    c: 2
    d: # After d.
        - 3 # After 3.
        # Before 4.
        - 4
# Final.
";

    assert_eq!(
        pretty(input, &Format::new()),
        r"# Leading.
a: 1 # Trailing.
# Before b.
b:
  # Before c.
  c: 2
  d: # After d.
    - 3 # After 3.
    # Before 4.
    - 4
# Final.
"
    );
}

#[test]
fn comments_keep_block_style() {
    let input = "a: [1, # One.\n  2]\nb:\n  - 3 # Three.\n  - 4\nc:\n  # Before.\n  - 5\n";

    assert_eq!(
        pretty(input, &Format::new().layout(Layout::Flow)),
        "a:\n  - 1 # One.\n  - 2\nb:\n  - 3 # Three.\n  - 4\nc:\n  # Before.\n  - 5\n"
    );
}

#[test]
fn comment_before_value() {
    let input = "a: # About a.\n  1\nb:\n- # About c.\n    c\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "a: # About a.\n  1\nb:\n  - # About c.\n    c\n"
    );
}

#[test]
fn nested_and_empty() {
    let input = "a:\n  b:\n    c:\n      d: []\n      e: {}\n      f:\n      g: ''\n";

    assert_eq!(
        pretty(input, &Format::new().indent(3)),
        "a:\n   b:\n      c:\n         d: []\n         e: {}\n         f:\n         g: ''\n"
    );

    assert_eq!(pretty("[]\n", &Format::new()), "[]\n");
    assert_eq!(pretty("{}", &Format::new()), "{}");
    assert_eq!(pretty("- \n-\n", &Format::new()), "-\n-\n");
}

#[test]
fn scalars_keep_their_text() {
    let input =
        "a:   'single'\nb:  \"double\\n\"\nc:   0x1F\nd: ~\ne:   *anchor\nf:   plain\n  folded\n";

    assert_eq!(
        pretty(input, &Format::new().indent(4)),
        "a: 'single'\nb: \"double\\n\"\nc: 0x1F\nd: ~\ne: *anchor\nf: plain\n    folded\n"
    );
}

#[test]
fn properties() {
    let input = "a: &x !!map\n    b: &y [1, 2]\nc: !!str\n- &z\n  d: 1\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "a: &x !!map\n  b: &y\n    - 1\n    - 2\nc: !!str\n  - &z\n    d: 1\n"
    );
}

#[test]
fn block_scalars() {
    let input = "a:\n    b: |\n        one\n          two\n\n        three\n    c: >-\n        folded\n        text\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "a:\n  b: |\n    one\n      two\n\n    three\n  c: >-\n    folded\n    text\n"
    );

    // An explicit indentation is kept relative to the parent.
    let input = "a:\n    b: |2\n         more\n        indented\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "a:\n  b: |2\n       more\n      indented\n"
    );

    // The empty lines a keeping block ends in are part of its value.
    let input = "a:\n    - |+\n        text\n\n\n    - b\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "a:\n  - |+\n    text\n\n\n  - b\n"
    );
}

#[test]
fn block_scalars_from_edits() -> Result<()> {
    let mut doc = yaml::from_slice("a:\n    b: 1\n")?;

    doc.as_mut()
        .into_mapping_mut()
        .and_then(|m| m.get_into_mut("a"))
        .and_then(yaml::ValueMut::into_mapping_mut)
        .and_then(|m| m.get_into_mut("b"))
        .expect("missing a.b")
        .set_block(["first", "second"], yaml::Block::Literal(yaml::Chomp::Clip));

    assert_eq!(
        doc.pretty(&Format::new()).to_string(),
        "a:\n  b: |\n    first\n    second\n"
    );
    Ok(())
}

#[test]
fn explicit_keys() {
    let input = "a:\n    ? b\n    : c\n    ? d\n";

    assert_eq!(pretty(input, &Format::new()), "a:\n  ? b\n  : c\n  ? d\n");
}

/// Every format keeps what a document holds.
#[track_caller]
fn keeps_values(input: &str) {
    let expected = serde_yaml::from_str::<serde_yaml::Value>(input).expect("input should parse");

    for layout in [Layout::Block, Layout::Flow, Layout::Preserve] {
        for quotes in [Quotes::Preserve, Quotes::Plain, Quotes::Single] {
            let output = pretty(input, &Format::new().layout(layout).quotes(quotes));

            let found = serde_yaml::from_str::<serde_yaml::Value>(&output)
                .unwrap_or_else(|error| panic!("{layout:?}: {error}: {output:?}"));
            assert_eq!(found, expected, "{layout:?}, {quotes:?}: {output:?}");
        }
    }
}

#[test]
fn explicit_keys_keep_empty_lines() {
    for input in [
        "? |2\n\n    x\n: 1\n",
        "? \"a\n\n  b\"\n: 1\n",
        "? 'a\n\n\n  b'\n: 1\n",
        "? >\n  a\n\n  b\n\n: 1\n",
        "? |+\n  a\n\n: 1\n",
        "? |+\n  a\n\n\nb: 1\n",
        "a:\n    ? |\n      x\n\n        y\n    : 1\n    b: 2\n",
        "? - |\n    x\n\n    y\n  - z\n: 1\n",
    ] {
        keeps_values(input);
    }

    assert_eq!(
        pretty("? |\n  x\n\n\n: 1\n", &Format::new()),
        "? |\n  x\n: 1\n"
    );
}

#[test]
fn scalars_like_document_markers() {
    for input in [
        " ---\n",
        " ...\nb\n",
        " --- a\n",
        " --- a: 1\n b: 2\n",
        " ... : 1\n",
        "a: ---\nb: ...\n",
    ] {
        keeps_values(input);
    }

    assert_eq!(pretty(" ---\n", &Format::new()), " ---\n");
    assert_eq!(pretty("  ---x\n", &Format::new()), "---x\n");
}

#[test]
fn flow_for_libyaml() {
    for input in [
        "a:\n  :a:\n",
        "a:\n  - :a\n",
        "a:\n  b: :a\n",
        "a:\n  - !t\n  - &b\n  - 1\n",
        "a:\n  b: !t\n",
    ] {
        keeps_values(input);
    }
}

#[test]
fn document_prefix_and_suffix() {
    let input = "%YAML 1.2   \n--- # Start.\n{a: 1}\n...   \n# End.\n\n\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "%YAML 1.2\n--- # Start.\na: 1\n...\n# End.\n"
    );

    assert_eq!(pretty("--- text", &Format::new()), "--- text");
    assert_eq!(pretty("a: 1", &Format::new()), "a: 1");
}

#[test]
fn stream() -> Result<()> {
    let stream = yaml::stream_from_slice("--- {a: 1}\n---\n[1, 2]\n...\n# Done.\n")?;
    let format = Format::new();

    let output = stream.pretty(&format).to_string();
    assert_eq!(output, "---\na: 1\n---\n- 1\n- 2\n...\n# Done.\n");

    let mut bytes = Vec::new();
    stream.write_pretty_to(&mut bytes, &format)?;
    assert_eq!(output.as_bytes(), bytes);
    Ok(())
}

#[test]
fn quotes_preserve() {
    let input = "'a': plain\nb: 'single'\nc: \"double\"\n";

    assert_eq!(Format::new(), Format::new().quotes(Quotes::Preserve));
    assert_eq!(pretty(input, &Format::new()), input);
}

#[test]
fn quotes_plain() {
    let format = Format::new().quotes(Quotes::Plain);

    let input = "'a': 'text'\n\"b\": \"two words\"\nc: \"it's\"\nd: 'héllo ✓'\n";
    assert_eq!(
        pretty(input, &format),
        "a: text\nb: two words\nc: it's\nd: héllo ✓\n"
    );

    // Strings which would read back differently when plain stay quoted.
    let input = "a: 'true'\nb: 'null'\nc: '123'\nd: '~'\ne: 'x: y'\nf: '- x'\ng: '#x'\nh: '&x'\ni: '*x'\nj: '!x'\nk: '?x'\nl: ''\nm: ' x'\nn: 'x #y'\n'1': o\n'true': p\n";
    assert_eq!(pretty(input, &format), input);

    // Single quotes where possible, double quotes for escapes.
    let input = "a: \"'x\"\nb: \"line\\n\"\nc: 'tab\tx'\nd: \"\"\n";
    assert_eq!(
        pretty(input, &format),
        "a: '''x'\nb: \"line\\n\"\nc: \"tab\\tx\"\nd: ''\n"
    );

    // Multiline flow scalars are written on one line.
    let input = "a: \"one\n  two\"\nb: 'one\n\n  two'\nc: one\n  two\n";
    assert_eq!(
        pretty(input, &format),
        "a: one two\nb: \"one\\ntwo\"\nc: one two\n"
    );
}

#[test]
fn quotes_plain_in_flow() {
    let format = Format::new().quotes(Quotes::Plain).layout(Layout::Flow);

    // Flow indicators need quotes inside a flow collection, but not outside.
    let input = "a:\n  - 'x, y'\n  - \"[z]\"\n  - \"w\"\nb: 'x, y'\n";
    assert_eq!(pretty(input, &format), "a: ['x, y', '[z]', w]\nb: x, y\n");

    let input = "a:\n  - x, y\n  - {'k': 'v'}\n";
    assert_eq!(pretty(input, &format), "a: ['x, y', {k: v}]\n");
}

#[test]
fn quotes_single() {
    let format = Format::new().quotes(Quotes::Single);

    let input = "a: text\nb: \"it's\"\nc: \"line\\n\"\nd: ''\ne: \"héllo ✓\"\nf: \"\\u00e9\"\ng: \"\\0\"\nh: [\"x\", y]\n";
    assert_eq!(
        pretty(input, &format),
        "'a': 'text'\n'b': 'it''s'\n'c': \"line\\n\"\n'd': ''\n'e': 'héllo ✓'\n'f': 'é'\n'g': \"\\0\"\n'h':\n  - 'x'\n  - 'y'\n"
    );
}

#[test]
fn quotes_double() {
    let format = Format::new().quotes(Quotes::Double);

    let input = "a: text\nb: 'it''s'\nc: 'back\\slash \"q\"'\nd: ''\ne: 'héllo ✓'\nf: \"\\x1b\"\n";
    assert_eq!(
        pretty(input, &format),
        "\"a\": \"text\"\n\"b\": \"it's\"\n\"c\": \"back\\\\slash \\\"q\\\"\"\n\"d\": \"\"\n\"e\": \"héllo ✓\"\n\"f\": \"\\e\"\n"
    );
}

#[test]
fn quotes_keep_other_scalars() {
    // Scalars which are not strings, keys which do not read as strings, keys
    // with properties and block scalars keep their text under every option.
    let input =
        "1: a\ntrue: b\n~: c\nd: 1\ne: true\nf: ~\ng: |\n  text\nh: >-\n  folded\n&x i: j\n";

    assert_eq!(pretty(input, &Format::new().quotes(Quotes::Plain)), input);

    assert_eq!(
        pretty(input, &Format::new().quotes(Quotes::Single)),
        "1: 'a'\ntrue: 'b'\n~: 'c'\n'd': 1\n'e': true\n'f': ~\n'g': |\n  text\n'h': >-\n  folded\n&x i: 'j'\n"
    );

    assert_eq!(
        pretty(input, &Format::new().quotes(Quotes::Double)),
        "1: \"a\"\ntrue: \"b\"\n~: \"c\"\n\"d\": 1\n\"e\": true\n\"f\": ~\n\"g\": |\n  text\n\"h\": >-\n  folded\n&x i: \"j\"\n"
    );
}
