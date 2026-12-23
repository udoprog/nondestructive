use alloc::vec::Vec;

use crate::yaml::{self, ErrorKind};

#[track_caller]
fn round_trip(input: &[u8]) {
    let doc = yaml::from_slice(input).unwrap();
    let mut out = Vec::new();
    doc.write_to(&mut out).unwrap();
    assert_eq!(out, input);

    let stream = yaml::stream_from_slice(input).unwrap();
    let mut out = Vec::new();
    stream.write_to(&mut out).unwrap();
    assert_eq!(out, input);
}

#[test]
fn properties_without_a_key() {
    #[track_caller]
    fn check(input: &str, span: &str) {
        for error in [
            yaml::from_slice(input).unwrap_err(),
            yaml::stream_from_slice(input).unwrap_err(),
        ] {
            assert_eq!(*error.kind(), ErrorKind::BadMappingSeparator, "{input:?}");
            assert_eq!(&input[error.span()], span, "{input:?}");
        }
    }

    check("a: 1\n&x", "&x");
    check("a: 1\n&x\n", "&x");
    check("a: 1\n&x !t # b", "&x !t");
    check("a:\n!t", "!t");
    check("? a\n:\n&x", "&x");
    check(": \n&x ", "&x");
    check("a:\n  b: 1\n  &x", "&x");
    check("a: 1\n&x b\n", "&x b");
}

#[test]
fn comments_which_are_not_utf8() {
    round_trip(b"- a # \xff\n- b\n");
    round_trip(b"- - a # \xff\n  # \xfe\n  - b\n- c\n");
    round_trip(b"[a, # \xff\n b]");
    round_trip(b"[a # \xff\n , b # \xff\n ]");
    round_trip(b"a: 1 # \xff\nb: 2\n");
    round_trip(b"{a: 1, # \xff\n b: 2 # \xff\n }");
    round_trip(b"# \xff\n- a # \xff\n");
}

#[test]
fn text_which_is_not_utf8() {
    round_trip(b"- \xff\n- '\xff'\n- \"\xff\"\n- |\n  \xff\n- \xff: \xff\n- *\xff\n- &\xff a\n");
}
