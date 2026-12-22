use core::fmt::Write;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::toml::{self, Any, Format, Layout, Quotes, Value};

/// A canonical rendering of a value, to compare values across documents.
fn dump(value: Value<'_>, out: &mut String) {
    match value.as_any() {
        Any::Table(table) => {
            out.push('{');

            for (key, value) in table {
                _ = write!(out, "{key:?}=");
                dump(value, out);
                out.push(',');
            }

            out.push('}');
        }
        Any::Array(array) => {
            out.push('[');

            for value in array {
                dump(value, out);
                out.push(',');
            }

            out.push(']');
        }
        Any::String(s) => {
            _ = write!(out, "{s:?}");
        }
        Any::Integer(n) => {
            _ = write!(out, "{n}i");
        }
        Any::Float(f) => {
            _ = write!(out, "{:x}f", f.to_bits());
        }
        Any::Bool(b) => {
            _ = write!(out, "{b}");
        }
        Any::Datetime(dt) => {
            _ = write!(out, "{dt:?}");
        }
    }
}

fn values(doc: &toml::Document) -> String {
    let mut out = String::new();
    dump(doc.as_ref(), &mut out);
    out
}

/// Pretty print `input` with `format`, checking that the output parses to
/// the same values, agrees with `write_pretty_to`, is idempotent and leaves
/// the document as it was.
#[track_caller]
fn pretty(input: &str, format: &Format) -> String {
    let doc = toml::from_slice(input).unwrap();
    let output = doc.pretty(format).to_string();

    let mut written = Vec::new();
    doc.write_pretty_to(&mut written, format).unwrap();
    assert_eq!(written, output.as_bytes(), "write_pretty_to differs");

    let reparsed = toml::from_slice(&output)
        .unwrap_or_else(|e| panic!("output does not parse: {e}\n{output}"));
    assert_eq!(values(&reparsed), values(&doc), "values differ:\n{output}");
    assert_eq!(
        reparsed.pretty(format).to_string(),
        output,
        "not idempotent"
    );
    assert_eq!(doc.to_string(), input, "document changed");
    output
}

#[test]
fn spacing() {
    let format = Format::new();

    assert_eq!(pretty("", &format), "");
    assert_eq!(pretty("a=1", &format), "a = 1\n");
    assert_eq!(
        pretty("  a   =  1  \n\tb.c\t=\t2\n", &format),
        "a = 1\nb.c = 2\n"
    );
    assert_eq!(pretty("a . b . c = 1\n", &format), "a.b.c = 1\n");
    assert_eq!(pretty("[ a . b ]\n[[ c ]]\n", &format), "[a.b]\n\n[[c]]\n");
}

#[test]
fn line_endings() {
    let input = "# Title.\r\na = 1 # one\r\n\r\n\r\nb = [ # list\r\n1,\r\n\r\n# two\r\n2]\r\n\
                 [c]\r\ns = \"\"\"a\r\nb\"\"\"\r\nl = \'\'\'\r\nx\'\'\'\r\n# end\r\n";
    let output = "# Title.\r\na = 1 # one\r\n\r\nb = [ # list\r\n    1,\r\n\r\n    # two\r\n    2,\r\n]\r\n\r\n\
                  [c]\r\ns = \"\"\"a\r\nb\"\"\"\r\nl = \'\'\'\r\nx\'\'\'\r\n# end\r\n";
    assert_eq!(pretty(input, &Format::new()), output);

    for layout in [Layout::Preserve, Layout::Inline, Layout::Expanded] {
        for quotes in [Quotes::Preserve, Quotes::Basic, Quotes::Literal] {
            let format = Format::new().layout(layout).quotes(quotes);
            let output = pretty(input, &format);
            assert!(!output.replace("\r\n", "").contains('\n'), "{output:?}");

            // Only the line endings differ from a document with LF.
            let lf = pretty(&input.replace("\r\n", "\n"), &format);
            assert_eq!(output.replace("\r\n", "\n"), lf);
        }
    }

    // The first line decides, and strings keep their own line endings.
    let format = Format::new();
    assert_eq!(
        pretty("a = 1\r\nb = 2\nc = \'\'\'x\ny\'\'\'\n", &format),
        "a = 1\r\nb = 2\r\nc = \'\'\'x\ny\'\'\'\r\n"
    );
    assert_eq!(
        pretty("a = \'\'\'x\r\ny\'\'\'\nb = 2\r\n", &format),
        "a = \'\'\'x\r\ny\'\'\'\nb = 2\n"
    );
}

#[test]
fn inline_tables() {
    let format = Format::new();

    assert_eq!(pretty("a={}\n", &format), "a = {}\n");
    assert_eq!(pretty("a={   }\n", &format), "a = {}\n");
    assert_eq!(
        pretty("a={b=1,c.d   =   'x'}\n", &format),
        "a = { b = 1, c.d = 'x' }\n"
    );
    assert_eq!(
        pretty("a = {b={c=[1,2]},d=[]}\n", &format),
        "a = { b = { c = [1, 2] }, d = [] }\n"
    );

    // Arrays in inline tables stay on one line, unless they hold comments.
    let format = Format::new().layout(Layout::Expanded);
    assert_eq!(
        pretty("a = { b = [1, 2] }\n", &format),
        "a = { b = [1, 2] }\n"
    );
    assert_eq!(
        pretty("a = { b = [1, # one\n2] }\n", &format),
        "a = { b = [\n    1, # one\n    2,\n] }\n"
    );
}

#[test]
fn layout_preserve() {
    let format = Format::new();

    assert_eq!(pretty("a = [ 1,2 , 3, ]\n", &format), "a = [1, 2, 3]\n");
    assert_eq!(
        pretty("a = [\n  1,\n  2\n]\n", &format),
        "a = [\n    1,\n    2,\n]\n"
    );
    assert_eq!(pretty("a = [\n]\n", &format), "a = []\n");
    assert_eq!(
        pretty("a = [[1, 2], [\n3]]\n", &format),
        "a = [[1, 2], [\n    3,\n]]\n"
    );
    assert_eq!(
        pretty("a = [\n[1, 2], [3]]\n", &format),
        "a = [\n    [1, 2],\n    [3],\n]\n"
    );
}

#[test]
fn layout_inline() {
    let format = Format::new().layout(Layout::Inline);

    assert_eq!(pretty("a = [\n  1,\n  2,\n]\n", &format), "a = [1, 2]\n");
    assert_eq!(
        pretty("a = [\n  [\n    1,\n  ],\n  { b = [\n2] },\n]\n", &format),
        "a = [[1], { b = [2] }]\n"
    );
    assert_eq!(pretty("a = [\n\n]\n", &format), "a = []\n");
}

#[test]
fn layout_expanded() {
    let format = Format::new().layout(Layout::Expanded);

    assert_eq!(
        pretty("a = [1, 2]\n", &format),
        "a = [\n    1,\n    2,\n]\n"
    );
    assert_eq!(pretty("a = []\n", &format), "a = []\n");
    assert_eq!(
        pretty("a = [[1], [], { b = [2] }]\n", &format),
        "a = [\n    [\n        1,\n    ],\n    [],\n    { b = [2] },\n]\n"
    );
}

#[test]
fn arrays_with_comments() {
    // Arrays holding comments stay expanded whatever the layout.
    for layout in [Layout::Preserve, Layout::Inline, Layout::Expanded] {
        let format = Format::new().layout(layout);

        assert_eq!(
            pretty("a = [ # open\n  1, # one\n\n\n  # two\n  2 # after\n  , 3\n  # end\n\n] # close\n", &format),
            "a = [ # open\n    1, # one\n\n    # two\n    2, # after\n    3,\n    # end\n] # close\n",
        );

        assert_eq!(pretty("a = [ # empty\n]\n", &format), "a = [ # empty\n]\n");
        assert_eq!(
            pretty("a = [\n\n  # empty\n\n]\n", &format),
            "a = [\n    # empty\n]\n"
        );

        // An array holding an array with comments is expanded too.
        assert_eq!(
            pretty("a = [1, [2, # two\n]]\n", &format),
            "a = [\n    1,\n    [\n        2, # two\n    ],\n]\n"
        );
    }
}

#[test]
fn indent() {
    let format = Format::new().indent(2).layout(Layout::Expanded);

    assert_eq!(
        pretty("a = [[1], 2]\n", &format),
        "a = [\n  [\n    1,\n  ],\n  2,\n]\n"
    );

    let format = Format::new().indent(0).layout(Layout::Expanded);
    assert_eq!(pretty("a = [1, 2]\n", &format), "a = [\n1,\n2,\n]\n");
}

#[test]
fn indent_tables() {
    let format = Format::new().indent(2).indent_tables(true);

    assert_eq!(
        pretty(
            "a = 1\n[b]\nc = 2\n# About d.\n[b.d]\ne = [\n1]\n[[b.d.f]]\n# g\ng = 3\n[h]\n",
            &format
        ),
        "a = 1\n\n[b]\nc = 2\n\n  # About d.\n  [b.d]\n  e = [\n    1,\n  ]\n\n    [[b.d.f]]\n    # g\n    g = 3\n\n[h]\n"
    );

    // Indentation as written is replaced.
    let format = Format::new();
    assert_eq!(
        pretty("  [a]\n    # c\n    b = 1\n", &format),
        "[a]\n# c\nb = 1\n"
    );
}

#[test]
fn quotes() {
    let input = "a = \"x\"\nb = 'C:\\x'\nc = \"it's\"\nd = \"tab\\there\"\ne = \"nl\\n\"\nf = ''\n";

    assert_eq!(pretty(input, &Format::new()), input);

    assert_eq!(
        pretty(input, &Format::new().quotes(Quotes::Basic)),
        "a = \"x\"\nb = \"C:\\\\x\"\nc = \"it's\"\nd = \"tab\\there\"\ne = \"nl\\n\"\nf = \"\"\n"
    );

    // Strings a literal string cannot hold stay as they are.
    assert_eq!(
        pretty(input, &Format::new().quotes(Quotes::Literal)),
        "a = 'x'\nb = 'C:\\x'\nc = \"it's\"\nd = 'tab\there'\ne = \"nl\\n\"\nf = ''\n"
    );

    // Strings in arrays and inline tables are quoted too, but keys are not.
    assert_eq!(
        pretty(
            "'k' = { \"l\" = ['x', \"y\"] }\n",
            &Format::new().quotes(Quotes::Basic)
        ),
        "k = { l = [\"x\", \"y\"] }\n"
    );
}

#[test]
fn multiline_strings() {
    let input = "a = '''\nC:\\x\nline'''\nb = \"\"\"\nx \\\n  y\"\"\"\nc = \"\"\"\nq\"\"\"\"\"\nd = \"\"\"\\u0001\n\"\"\"\n";

    assert_eq!(pretty(input, &Format::new()), input);

    assert_eq!(
        pretty(input, &Format::new().quotes(Quotes::Basic)),
        "a = \"\"\"\nC:\\\\x\nline\"\"\"\nb = \"\"\"\nx \\\n  y\"\"\"\nc = \"\"\"\nq\"\"\"\"\"\nd = \"\"\"\\u0001\n\"\"\"\n"
    );

    assert_eq!(
        pretty(input, &Format::new().quotes(Quotes::Literal)),
        "a = '''\nC:\\x\nline'''\nb = '''\nx y'''\nc = '''\nq\"\"'''\nd = \"\"\"\\u0001\n\"\"\"\n"
    );

    // A value starting with a newline keeps it after the opening quotes.
    assert_eq!(
        pretty(
            "a = '''\n\nx'''\nb = \"\"\"\\nx\"\"\"\n",
            &Format::new().quotes(Quotes::Basic)
        ),
        "a = \"\"\"\n\nx\"\"\"\nb = \"\"\"\\nx\"\"\"\n"
    );
    assert_eq!(
        pretty(
            "b = \"\"\"\\nx\"\"\"\n",
            &Format::new().quotes(Quotes::Literal)
        ),
        "b = '''\n\nx'''\n"
    );
}

#[test]
fn keys() {
    let input = "\"a\" = 1\n'b-c'.\"d e\" = 2\n\"\" = 3\n\"\\u0066\" = 4\n[\"t\" . 'u v']\n";

    assert_eq!(
        pretty(input, &Format::new()),
        "a = 1\nb-c.\"d e\" = 2\n\"\" = 3\nf = 4\n\n[t.'u v']\n"
    );

    assert_eq!(
        pretty(input, &Format::new().bare_keys(false)),
        "\"a\" = 1\n'b-c'.\"d e\" = 2\n\"\" = 3\n\"\\u0066\" = 4\n\n[\"t\".'u v']\n"
    );
}

#[test]
fn blank_lines() {
    let format = Format::new();

    // One empty line before each header, none at the start of a table and
    // runs of empty lines collapsed elsewhere.
    assert_eq!(
        pretty(
            "\n\n\na = 1\n\n\n\nb = 2\n[t]\n\n\nc = 3\n\n\n[u]\n[v]\n\n\n",
            &format
        ),
        "a = 1\n\nb = 2\n\n[t]\nc = 3\n\n[u]\n\n[v]\n"
    );

    // Comments right above a header move with it.
    assert_eq!(
        pretty(
            "a = 1\n# About t.\n[t]\nb = 2\n# End of t.\n\n# About u.\n[u]\n",
            &format
        ),
        "a = 1\n\n# About t.\n[t]\nb = 2\n# End of t.\n\n# About u.\n[u]\n"
    );

    // A comment separated from the header keeps its empty line, but a table
    // starts without one.
    assert_eq!(
        pretty("a = 1\n\n# Detached.\n\n[u]\n", &format),
        "a = 1\n\n# Detached.\n\n[u]\n"
    );
    assert_eq!(
        pretty("[t]\n\n# Detached.\n\n[u]\n", &format),
        "[t]\n# Detached.\n\n[u]\n"
    );

    // The first header has nothing before it.
    assert_eq!(pretty("\n\n[t]\n", &format), "[t]\n");
    assert_eq!(pretty("# Title.\n[t]\n", &format), "# Title.\n[t]\n");
}

#[test]
fn comments() {
    let format = Format::new();

    assert_eq!(pretty("# only\n", &format), "# only\n");
    assert_eq!(pretty("\n\n  # only   \n\n\n", &format), "# only\n");
    assert_eq!(
        pretty(
            "a = 1   # one   \n  # own line\nb = 2\n\n\n# end\n\n",
            &format
        ),
        "a = 1 # one\n# own line\nb = 2\n\n# end\n"
    );
    assert_eq!(
        pretty("[t]   # header\n[[u]]#array\n", &format),
        "[t] # header\n\n[[u]] #array\n"
    );
    assert_eq!(
        pretty("a = 1 # no newline", &format),
        "a = 1 # no newline\n"
    );
}

#[test]
fn comments_are_kept() {
    let input = "# a\na = [ # b\n  1, # c\n  # d\n  [2, # e\n  ], # f\n  # g\n] # h\n# i\n[t] # j\n# k\nb = { c = [ # l\n] } # m\n# n\n";

    for layout in [Layout::Preserve, Layout::Inline, Layout::Expanded] {
        let output = pretty(input, &Format::new().layout(layout));
        let count = |s: &str| s.matches('#').count();
        assert_eq!(count(&output), count(input), "{output}");

        for c in "abcdefghijklmn".chars() {
            assert!(output.contains(&format!("# {c}\n")), "{c} in {output}");
        }
    }
}

#[test]
fn values_kept() {
    let input = "i = +1_000\nh = 0xDEAD\nf = 6.25e-1\ninf = -inf\nnan = nan\nt = true\n\
                 dt = 1979-05-27 07:32:00Z\nld = 1979-05-27\nlt = 07:32:00.5\n";
    assert_eq!(pretty(input, &Format::new()), input);
}

#[test]
fn document_unchanged() {
    let input = "a   =  [1,2]\n[ t ]\n";
    let doc = toml::from_slice(input).unwrap();
    let _ = doc
        .pretty(&Format::new().layout(Layout::Expanded))
        .to_string();
    assert_eq!(doc.to_string(), input);
}
