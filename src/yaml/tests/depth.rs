use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use std::thread;

use crate::yaml::{self, ErrorKind, Format, Layout};

const LIMIT: usize = 128;

type Nested = (&'static str, fn(usize) -> String);

/// Documents with a value inside of exactly `n` collections.
const NESTED: [Nested; 9] = [
    ("flow sequence", |n| {
        format!("{}a{}", "[".repeat(n), "]".repeat(n))
    }),
    ("flow mapping", |n| {
        format!("{}b{}", "{a: ".repeat(n), "}".repeat(n))
    }),
    ("flow pair", |n| {
        let (pairs, rest) = (n / 2, n % 2);
        let open = format!("{}{}", "[".repeat(rest), "[a: ".repeat(pairs));
        format!("{open}b{}", "]".repeat(pairs + rest))
    }),
    ("explicit flow pair", |n| {
        let (pairs, rest) = (n / 2, n % 2);
        let open = format!("{}{}", "[".repeat(rest), "[? a : ".repeat(pairs));
        format!("{open}b{}", "]".repeat(pairs + rest))
    }),
    ("compact block sequence", |n| {
        format!("{}a\n", "- ".repeat(n))
    }),
    ("block sequence", |n| {
        (0..n).fold(String::new(), |s, i| s + &"  ".repeat(i) + "-\n")
    }),
    ("block mapping", |n| {
        (0..n).fold(String::new(), |s, i| s + &"  ".repeat(i) + "a:\n")
    }),
    ("explicit key", |n| format!("{}a\n", "? ".repeat(n))),
    ("explicit value", |n| {
        let key = |i: usize| format!("? a\n{}: ", "  ".repeat(i));
        (0..n).map(key).collect::<String>() + "b\n"
    }),
];

/// Run `f` on a stack of 2 MB, which is what threads get by default.
fn on_thread(f: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn at_the_limit() {
    on_thread(|| {
        for (name, nested) in NESTED {
            let input = nested(LIMIT);
            let mut doc = yaml::from_slice(&input).unwrap_or_else(|e| panic!("{name}: {e}"));

            assert_eq!(doc.to_string(), input, "{name}");

            let mut out = Vec::new();
            doc.write_to(&mut out).unwrap();
            assert_eq!(out, input.as_bytes(), "{name}");

            assert!(!format!("{:?}", doc.as_ref()).is_empty(), "{name}");

            for layout in [Layout::Block, Layout::Flow, Layout::Preserve] {
                let format = Format::new().layout(layout);
                let pretty = doc.pretty(&format).to_string();
                assert!(yaml::from_slice(&pretty).is_ok(), "{name}: {layout:?}");
            }

            // Drops all of the nested values.
            doc.as_mut().set_u32(1);
            assert!(yaml::from_slice(doc.to_string()).is_ok(), "{name}");
        }
    });
}

#[test]
fn past_the_limit() {
    on_thread(|| {
        for (name, nested) in NESTED {
            for n in [LIMIT + 1, LIMIT + 2, 1000] {
                let input = nested(n);

                let error = yaml::from_slice(&input).unwrap_err();
                assert_eq!(*error.kind(), ErrorKind::TooDeep, "{name}: {n}");
                assert!(!input[error.span()].is_empty(), "{name}: {n}");

                let error = yaml::stream_from_slice(&input).unwrap_err();
                assert_eq!(*error.kind(), ErrorKind::TooDeep, "{name}: {n}");
            }
        }
    });
}

#[test]
fn unterminated() {
    on_thread(|| {
        for open in ["[", "{a: ", "[a: ", "[? a : ", "? ", "- "] {
            let error = yaml::from_slice(open.repeat(100_000)).unwrap_err();
            assert_eq!(*error.kind(), ErrorKind::TooDeep, "{open:?}");
        }
    });
}

#[test]
fn error_span() {
    #[track_caller]
    fn check(input: &str, span: &str, at: usize) {
        let error = yaml::from_slice(input).unwrap_err();
        assert_eq!(*error.kind(), ErrorKind::TooDeep);
        assert_eq!(&input[error.span()], span);
        assert_eq!(error.span().start, at);
    }

    let sequences = "- ".repeat(LIMIT);
    let at = sequences.len();
    check(&format!("{sequences}- a\n"), "-", at);
    check(&format!("{sequences}[a]\n"), "[", at);
    check(&format!("{sequences}{{a: b}}\n"), "{", at);
    check(&format!("{sequences}\"k\" : b\n"), "\"k\"", at);
    check(&format!("{sequences}&x key: b\n"), "&x key", at);
    check(&format!("{sequences}? key\n"), "?", at);
}

#[test]
fn empty_collection_at_the_limit() {
    for collection in ["[]", "{}", "[ ]", "{ }"] {
        let input = "- ".repeat(LIMIT) + collection + "\n";
        let doc = yaml::from_slice(&input).unwrap();
        assert_eq!(doc.to_string(), input);

        let input = "- ".repeat(LIMIT + 1) + collection + "\n";
        let error = yaml::from_slice(&input).unwrap_err();
        assert_eq!(*error.kind(), ErrorKind::TooDeep);
    }
}

#[test]
fn siblings_do_not_nest() {
    let nested = "[".repeat(LIMIT - 1) + &"]".repeat(LIMIT - 1);
    let input = format!("- {nested}\n").repeat(3) + "- [a: 1, b: {c: 2}, ? d]\n";
    let input = input.repeat(LIMIT);
    let doc = yaml::from_slice(&input).unwrap();
    assert_eq!(doc.to_string(), input);

    let input = format!("--- [{nested}]\n").repeat(3);
    let stream = yaml::stream_from_slice(&input).unwrap();
    assert_eq!(stream.documents().len(), 3);
}

#[test]
fn repeated_key_indicators() {
    on_thread(|| {
        // These are the text of one key and nest nothing.
        let input = format!("[{}a]", "? ".repeat(100_000));
        let doc = yaml::from_slice(&input).unwrap();
        assert_eq!(doc.to_string(), input);
    });
}

#[test]
fn edits_past_the_limit() {
    on_thread(|| {
        let mut doc = yaml::from_slice("a: 1\nb: 2\n").unwrap();
        let mut root = doc.as_mut().into_mapping_mut().unwrap();
        let mut id = root.get_mut("a").unwrap().as_ref().id();

        for _ in 1..LIMIT + 20 {
            let mut sequence = doc.value_mut(id).make_sequence();
            sequence.push_string("c");
            id = sequence.as_ref().get(0).unwrap().id();
        }

        let output = doc.to_string();
        assert_eq!(output.matches('-').count(), LIMIT + 19);
        let error = yaml::from_slice(&output).unwrap_err();
        assert_eq!(*error.kind(), ErrorKind::TooDeep);

        let mut root = doc.as_mut().into_mapping_mut().unwrap();
        assert!(root.remove("a"));
        assert!(yaml::from_slice(doc.to_string()).is_ok());
    });
}
