use alloc::string::ToString;

use crate::yaml::{self, ErrorKind};

#[track_caller]
fn rejects(input: &str, kind: &ErrorKind) {
    let error = yaml::stream_from_slice(input).unwrap_err();
    assert_eq!(error.kind(), kind, "{input:?}");
}

#[track_caller]
fn accepts(input: &str) {
    let stream = yaml::stream_from_slice(input).unwrap_or_else(|e| panic!("{input:?}: {e}"));
    assert_eq!(stream.to_string(), input);
}

#[test]
fn block_collections() {
    rejects("key: - a\n", &ErrorKind::UnexpectedBlockCollection);
    rejects("a: b: c\n", &ErrorKind::UnexpectedBlockCollection);
    rejects("--- a: b\n", &ErrorKind::UnexpectedBlockCollection);
    rejects("&x - a\n", &ErrorKind::UnexpectedBlockCollection);
    rejects("a:\n\tb: c\n", &ErrorKind::BadIndentation);
    rejects("-\t- a\n", &ErrorKind::BadIndentation);

    accepts("- a: b\n  c: d\n");
    accepts("- - a\n  - b\n");
    accepts("? - a\n: - b\n");
    accepts("key:\n- a\n- b\n");
    accepts("&x a: b\n");
    accepts("--- &x\na: b\n");
    accepts("- \ta\n");
}

#[test]
fn flow_and_quoted() {
    rejects("[a, , b]\n", &ErrorKind::UnexpectedIndicator);
    rejects("[-]\n", &ErrorKind::UnexpectedIndicator);
    rejects("- , a\n", &ErrorKind::UnexpectedIndicator);
    rejects("[a]#c\n", &ErrorKind::BadComment);
    rejects("[a,#c\n]\n", &ErrorKind::BadComment);
    rejects("key: [a,\nb]\n", &ErrorKind::BadIndentation);
    rejects("key: \"a\nb\"\n", &ErrorKind::BadIndentation);
    rejects("\"a\n--- b\"\n", &ErrorKind::UnexpectedDocumentMarker);
    rejects("\"a\nb\": c\n", &ErrorKind::MultilineImplicitKey);

    accepts("key: [a,\n  b]\n");
    accepts("key: \"a\n  b\"\n");
    accepts("[a] # c\n");
    accepts("[-a, a-]\n");
    accepts("{\"a\nb\": c}\n");
}

#[test]
fn properties() {
    rejects("key: &a\n  &b value\n", &ErrorKind::DuplicateProperty);
    rejects("key: !a !b value\n", &ErrorKind::DuplicateProperty);
    rejects("key: &a *b\n", &ErrorKind::AliasWithProperties);
    rejects("a: &x 1\n&y *x : 2\n", &ErrorKind::AliasWithProperties);

    accepts("key: &a\n  &b k: v\n");
    accepts("key: &a !t value\n");
}

#[test]
fn block_scalars() {
    rejects("a: |0\n  x\n", &ErrorKind::BadBlockScalarHeader);
    rejects("a: |10\n  x\n", &ErrorKind::BadBlockScalarHeader);
    rejects("a: >#c\n  x\n", &ErrorKind::BadBlockScalarHeader);
    rejects("a: > x\n  y\n", &ErrorKind::BadBlockScalarHeader);
    rejects("a: >\n   \n  x\n", &ErrorKind::BadIndentation);
    rejects("a: |\n\t\nb: 1\n", &ErrorKind::BadIndentation);

    accepts("a: |2- # c\n   x\n");
    accepts("a: |\n  x\n\nb: 1\n");
    accepts("a: |\n\tx\n");
}

#[test]
fn directives() {
    rejects("%YAML 1.2 x\n---\n", &ErrorKind::BadDirective);
    rejects("%YAML 1.2#c\n---\n", &ErrorKind::BadDirective);
    rejects("%YAML 1.2\n%YAML 1.2\n---\n", &ErrorKind::BadDirective);
    rejects("%YAML 1.2\n", &ErrorKind::ExpectedDocumentStart);
    rejects("%YAML 1.2\n...\n", &ErrorKind::ExpectedDocumentStart);

    accepts("%YAML 1.2 # c\n---\na\n");
    accepts("%FOO bar baz\n---\na\n");
}
