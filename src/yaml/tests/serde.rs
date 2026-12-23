#![cfg(feature = "serde")]

use core::fmt;

use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use std::collections::{BTreeMap, HashMap};
use std::string::String;

use anyhow::{Context, Result};
use serde::de::{DeserializeOwned, IgnoredAny, IntoDeserializer, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_yaml::Value;

use crate::yaml;

/// Assert that `source` is read as `expected`, both here and by `serde_yaml`.
#[track_caller]
fn assert_reads<T>(source: &str, expected: &T)
where
    T: DeserializeOwned + PartialEq + fmt::Debug,
{
    let doc = yaml::from_slice(source).expect(source);
    let value = T::deserialize(doc.into_deserializer()).expect(source);
    assert_eq!(value, *expected, "{source:?}");

    let value = serde_yaml::from_str::<T>(source).expect(source);
    assert_eq!(value, *expected, "serde_yaml: {source:?}");
}

/// The error from reading `source`, which `serde_yaml` must reject as well.
#[track_caller]
fn read_error<T>(source: &str) -> String
where
    T: DeserializeOwned + fmt::Debug,
{
    assert!(serde_yaml::from_str::<T>(source).is_err(), "{source:?}");

    let doc = yaml::from_slice(source).expect(source);
    let error = T::deserialize(doc.into_deserializer()).expect_err(source);
    error.to_string()
}

#[derive(Debug, Deserialize)]
#[allow(unused)]
struct U64 {
    x: u64,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Str<'a> {
    x: &'a str,
}

#[test]
fn u64_overflow() -> Result<()> {
    let doc = yaml::from_slice("x: 99999999999999999999\n")?;
    IgnoredAny::deserialize(doc.into_deserializer())?;
    assert!(U64::deserialize(doc.into_deserializer()).is_err());
    Ok(())
}

#[test]
fn i64_overflow() -> Result<()> {
    let doc = yaml::from_slice("x: -99999999999999999999\n")?;
    IgnoredAny::deserialize(doc.into_deserializer())?;
    assert!(U64::deserialize(doc.into_deserializer()).is_err());
    Ok(())
}

#[test]
fn integer_overflow_widens_to_float() -> Result<()> {
    let doc = yaml::from_slice("999999999999999999999999999999999999999999\n")?;
    let value = f64::deserialize(doc.into_deserializer())?;
    assert!((value - 1e42).abs() < 1e27);
    Ok(())
}

#[test]
fn non_numbers() -> Result<()> {
    for (source, text) in [("x: .\n", "."), ("x: 1e\n", "1e")] {
        let doc = yaml::from_slice(source)?;
        IgnoredAny::deserialize(doc.into_deserializer())?;
        assert!(U64::deserialize(doc.into_deserializer()).is_err());
        assert_eq!(Str::deserialize(doc.into_deserializer())?, Str { x: text });
    }

    Ok(())
}

#[test]
fn unit() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Unit {
        u: (),
    }

    for source in ["u: ~\n", "u: null\n"] {
        let doc = yaml::from_slice(source)?;
        assert_eq!(Unit::deserialize(doc.into_deserializer())?, Unit { u: () });
    }

    let doc = yaml::from_slice("u: 1\n")?;
    assert!(Unit::deserialize(doc.into_deserializer()).is_err());
    Ok(())
}

#[test]
fn unit_struct() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    struct U;

    let doc = yaml::from_slice("~\n")?;
    assert_eq!(U::deserialize(doc.into_deserializer())?, U);
    Ok(())
}

#[test]
fn newtype_struct() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Nt(u32);

    let doc = yaml::from_slice("5\n")?;
    assert_eq!(Nt::deserialize(doc.into_deserializer())?, Nt(5));
    Ok(())
}

#[test]
fn u128_and_i128() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Wide {
        x: u128,
        y: i128,
    }

    let doc = yaml::from_slice("x: 5\ny: -5\n")?;
    assert_eq!(
        Wide::deserialize(doc.into_deserializer())?,
        Wide { x: 5, y: -5 }
    );

    let doc = yaml::from_slice(
        "x: 340282366920938463463374607431768211455\ny: -170141183460469231731687303715884105728\n",
    )?;
    assert_eq!(
        Wide::deserialize(doc.into_deserializer())?,
        Wide {
            x: u128::MAX,
            y: i128::MIN
        }
    );
    Ok(())
}

#[test]
fn set_u128_deserialize_any() -> Result<()> {
    struct Any;

    impl serde::de::Visitor<'_> for Any {
        type Value = u128;

        fn expecting(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
            f.write_str("u128")
        }

        fn visit_u128<E>(self, value: u128) -> Result<u128, E> {
            Ok(value)
        }
    }

    let mut doc = yaml::from_slice("0\n")?;
    doc.as_mut().set_u128(u128::MAX);
    assert_eq!(u128::deserialize(doc.into_deserializer())?, u128::MAX);
    assert_eq!(
        serde::Deserializer::deserialize_any(doc.as_ref(), Any)?,
        u128::MAX
    );
    Ok(())
}

#[test]
fn borrowed_str_keys() -> Result<()> {
    let doc = yaml::from_slice("a: 1\nb: 2\n")?;
    let map = HashMap::<&str, u32>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, HashMap::from([("a", 1), ("b", 2)]));
    let map = HashMap::<String, u32>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, HashMap::from([("a".into(), 1), ("b".into(), 2)]));
    Ok(())
}

#[test]
fn integer_keys() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
    struct Id(u128);

    let doc = yaml::from_slice("1: a\n2: b\n")?;
    let map = BTreeMap::<u32, String>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(1, "a".into()), (2, "b".into())]));

    let doc = yaml::from_slice("-1: a\n")?;
    let map = BTreeMap::<i64, &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(-1, "a")]));

    let doc = yaml::from_slice("340282366920938463463374607431768211455: a\n")?;
    let map = BTreeMap::<u128, &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(u128::MAX, "a")]));
    assert!(BTreeMap::<u64, &str>::deserialize(doc.into_deserializer()).is_err());

    let doc = yaml::from_slice("7: a\n")?;
    let map = BTreeMap::<Id, &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(Id(7), "a")]));

    let doc = yaml::from_slice("x: a\n")?;
    assert!(BTreeMap::<u32, &str>::deserialize(doc.into_deserializer()).is_err());
    Ok(())
}

#[test]
fn bool_keys() -> Result<()> {
    let doc = yaml::from_slice("true: a\nFalse: b\n")?;
    let map = BTreeMap::<bool, &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(true, "a"), (false, "b")]));

    let doc = yaml::from_slice("TRUE: a\n")?;
    let map = BTreeMap::<bool, &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(true, "a")]));

    let doc = yaml::from_slice("tRuE: a\n")?;
    assert!(BTreeMap::<bool, &str>::deserialize(doc.into_deserializer()).is_err());
    Ok(())
}

#[test]
fn core_schema_keys() -> Result<()> {
    let doc = yaml::from_slice("0x1F: a\n0o17: b\n+3: c\n")?;
    let map = BTreeMap::<u32, &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(31, "a"), (15, "b"), (3, "c")]));
    Ok(())
}

#[test]
fn core_schema_values() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Values<'a> {
        hex: u32,
        oct: u8,
        plus: i32,
        inf: f64,
        neg_inf: f32,
        nan: f64,
        zero: &'a str,
        mixed: &'a str,
        null: Option<u32>,
    }

    let doc = yaml::from_slice(
        "hex: 0x1F\noct: 0o17\nplus: +1\ninf: .inf\nneg_inf: -.Inf\nnan: .NaN\nzero: 007\nmixed: tRuE\nnull: NULL\n",
    )?;
    let values = Values::deserialize(doc.into_deserializer())?;
    assert_eq!(values.hex, 31);
    assert_eq!(values.oct, 15);
    assert_eq!(values.plus, 1);
    assert_eq!(values.inf, f64::INFINITY);
    assert_eq!(values.neg_inf, f32::NEG_INFINITY);
    assert!(values.nan.is_nan());
    assert_eq!(values.zero, "007");
    assert_eq!(values.mixed, "tRuE");
    assert_eq!(values.null, None);
    Ok(())
}

#[test]
fn struct_field_keys() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Fields<'a> {
        name: &'a str,
        #[serde(rename = "1")]
        one: u32,
    }

    let doc = yaml::from_slice("name: x\n1: 2\nignored: [1, 2]\n")?;
    assert_eq!(
        Fields::deserialize(doc.into_deserializer())?,
        Fields { name: "x", one: 2 }
    );
    Ok(())
}

#[test]
fn non_utf8_keys() -> Result<()> {
    let doc = yaml::from_slice(b"\xff: a\n")?;
    let map = BTreeMap::<&[u8], &str>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(&b"\xff"[..], "a")]));
    Ok(())
}

#[derive(Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
enum Shape<'a> {
    Empty,
    Named(&'a str),
    Point(i32, i32),
    Circle { r: u32 },
}

#[test]
fn enum_variants() -> Result<()> {
    for (source, expected) in [
        ("Empty\n", Shape::Empty),
        ("Empty: ~\n", Shape::Empty),
        ("Named: x\n", Shape::Named("x")),
        ("Point: [1, -2]\n", Shape::Point(1, -2)),
        ("Point:\n- 1\n- -2\n", Shape::Point(1, -2)),
        ("Circle: {r: 2}\n", Shape::Circle { r: 2 }),
        ("Circle:\n  r: 2\n", Shape::Circle { r: 2 }),
    ] {
        let doc = yaml::from_slice(source)?;
        assert_eq!(Shape::deserialize(doc.into_deserializer())?, expected);
    }

    Ok(())
}

#[test]
fn enum_field() -> Result<()> {
    #[derive(Debug, Deserialize, PartialEq)]
    enum Color {
        Red,
        Green,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct C<'a> {
        color: Color,
        #[serde(borrow)]
        shape: Shape<'a>,
    }

    let doc = yaml::from_slice("color: Green\nshape:\n  Circle: {r: 2}\n")?;
    assert_eq!(
        C::deserialize(doc.into_deserializer())?,
        C {
            color: Color::Green,
            shape: Shape::Circle { r: 2 }
        }
    );

    let doc = yaml::from_slice("color: Red\nshape: Empty\n")?;
    assert_eq!(
        C::deserialize(doc.into_deserializer())?,
        C {
            color: Color::Red,
            shape: Shape::Empty
        }
    );
    Ok(())
}

#[test]
fn enum_keys() -> Result<()> {
    let doc = yaml::from_slice("Empty: 1\n")?;
    let map = BTreeMap::<Shape, u32>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([(Shape::Empty, 1)]));

    let doc = yaml::from_slice("Named: 1\n")?;
    assert!(BTreeMap::<Shape, u32>::deserialize(doc.into_deserializer()).is_err());
    Ok(())
}

#[test]
fn enum_errors() -> Result<()> {
    for source in [
        "Unknown\n",
        "Named\n",
        "Empty: 1\n",
        "Named: [1]\n",
        "Point: [1]\n",
        "Circle: 2\n",
        "{}\n",
        "Empty: ~\nNamed: x\n",
        "[Empty]\n",
        "1\n",
        "~\n",
    ] {
        let doc = yaml::from_slice(source)?;
        assert!(
            Shape::deserialize(doc.into_deserializer()).is_err(),
            "{source:?}"
        );
    }

    Ok(())
}

#[test]
fn serialize_out_of_range_numbers() -> Result<()> {
    let doc = yaml::from_slice("x: 99999999999999999999\ny: -99999999999999999999\nz: 1e999\n")?;
    let out = serde_yaml::to_string(&doc.as_ref())?;
    assert_eq!(
        out,
        "x: 99999999999999999999\ny: -99999999999999999999\nz: .inf\n"
    );
    Ok(())
}

#[test]
fn serialize_integer_overflow_widens_to_float() -> Result<()> {
    let doc = yaml::from_slice("999999999999999999999999999999999999999999\n")?;
    let value = serde_yaml::to_value(doc.as_ref())?;
    let value = value.as_f64().expect("float");
    assert!((value - 1e42).abs() < 1e27);
    Ok(())
}

#[test]
fn serialize_non_numbers_as_strings() -> Result<()> {
    for (source, text) in [("x: .\n", "."), ("x: 1e\n", "1e")] {
        let doc = yaml::from_slice(source)?;
        let value = serde_yaml::to_value(doc.as_ref())?;
        assert_eq!(value["x"].as_str(), Some(text));
    }

    Ok(())
}

#[test]
fn aliases() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct One {
        a: u32,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Unit;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Newtype(u32);

    #[derive(Debug, Deserialize, PartialEq)]
    struct Pair(u32, String);

    #[derive(Debug, Deserialize, PartialEq)]
    struct All {
        a: u32,
        b: u32,
        any: Value,
        some: Option<u32>,
        none: Option<u32>,
        unit: Unit,
        newtype: Newtype,
        string: String,
        char: char,
        bool: bool,
        float: f64,
        seq: Vec<u32>,
        tuple: (u32, u32),
        pair: Pair,
        map: BTreeMap<String, u32>,
        one: One,
        variant: Color,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    enum Color {
        Red,
    }

    assert_reads(
        "a: &x 2\nb: *x\n",
        &BTreeMap::from([("a".to_string(), 2), ("b".into(), 2)]),
    );
    // In a field which is not read.
    assert_reads("a: 1\nb: &x 2\nc: *x\n", &One { a: 1 });
    assert_reads(
        "[&x [1, 2], *x, &x [3], *x]",
        &vec![vec![1, 2], vec![1, 2], vec![3], vec![3]],
    );

    assert_reads(
        "a: &n 2\nb: *n\nany: *n\nsome: *n\nnull: &null ~\nnone: *null\nunit: *null\n\
         newtype: *n\ns: &s x\nstring: *s\nchar: *s\nt: &t true\nbool: *t\nf: &f 1.5\n\
         float: *f\nl: &l [1, 2]\nseq: *l\ntuple: *l\np: &p [*n, *s]\npair: *p\n\
         m: &m {a: *n}\nmap: *m\none: *m\nr: &r Red\nvariant: *r\n",
        &All {
            a: 2,
            b: 2,
            any: 2.into(),
            some: Some(2),
            none: None,
            unit: Unit,
            newtype: Newtype(2),
            string: "x".into(),
            char: 'x',
            bool: true,
            float: 1.5,
            seq: vec![1, 2],
            tuple: (1, 2),
            pair: Pair(2, "x".into()),
            map: BTreeMap::from([("a".into(), 2)]),
            one: One { a: 2 },
            variant: Color::Red,
        },
    );
}

#[test]
fn alias_in_enum() -> Result<()> {
    let doc = yaml::from_slice(
        "- &x {Named: &n hi}\n- *x\n- Named: *n\n- Circle: &c {r: 1}\n- Circle: *c\n",
    )?;
    assert_eq!(
        Vec::<Shape>::deserialize(doc.into_deserializer())?,
        [
            Shape::Named("hi"),
            Shape::Named("hi"),
            Shape::Named("hi"),
            Shape::Circle { r: 1 },
            Shape::Circle { r: 1 },
        ]
    );
    Ok(())
}

#[test]
fn aliases_are_what_resolve_alias_finds() -> Result<()> {
    for source in [
        // The last anchor wins.
        "[&a 1, &a 2, *a, &a 3, *a]",
        // Also when it is inside of another with the same name.
        "[&a [1, &a 2, *a], *a, 3]",
        "[&a [&a 1, [&a 2]], *a]",
        // An anchor is not visible in its own value, nor before it.
        "[&a 1, &a [*a, &b 2, *b], *b]",
        "[*a, &a 1]",
        "&a [*a]",
        "&k one: &v 1\nb: [*k, *v]\n*v : *k\n",
    ] {
        let doc = yaml::from_slice(source)?;
        let mut stack = vec![doc.as_ref()];
        let mut aliases = 0;

        while let Some(value) = stack.pop() {
            match value.into_any() {
                yaml::Any::Sequence(sequence) => stack.extend(sequence),
                yaml::Any::Mapping(mapping) => stack.extend(mapping.iter().map(|(_, value)| value)),
                yaml::Any::Raw(alias) => {
                    aliases += 1;

                    let target = alias
                        .resolve_alias()
                        .and_then(|value| serde_yaml::to_value(value).ok());
                    assert_eq!(serde_yaml::to_value(alias).ok(), target, "{source:?}");
                }
                _ => {}
            }
        }

        assert!(aliases > 0, "{source:?}");
    }

    Ok(())
}

#[test]
fn serialize_aliases() -> Result<()> {
    for source in [
        "a: &x 2\nb: *x\n",
        "a: &x [1, two, ~]\nb: *x\nc: {d: *x}\n",
        "&a one: 1\nb: {*a : 2}\n",
    ] {
        let doc = yaml::from_slice(source)?;
        let expected = serde_yaml::from_str::<Value>(source)?;
        assert_eq!(serde_yaml::to_value(doc.as_ref())?, expected, "{source:?}");
    }

    let doc = yaml::from_slice("a: &x 2\nb: *x\nc: [*x]\n")?;
    let root = doc.as_ref().as_mapping().context("missing mapping")?;
    assert_eq!(serde_yaml::to_string(&root)?, "a: 2\nb: 2\nc:\n- 2\n");

    let sequence = root.get("c").and_then(|v| v.as_sequence());
    assert_eq!(serde_yaml::to_string(&sequence)?, "- 2\n");
    Ok(())
}

#[test]
fn unknown_alias() -> Result<()> {
    const ERROR: &str = "alias `*x` refers to an unknown anchor";

    // An anchor is not in scope before it, nor in its own value.
    for source in ["[*x]", "[*x, &x 1]", "&x [*x]"] {
        let doc = yaml::from_slice(source)?;

        let error = Vec::<u32>::deserialize(doc.into_deserializer()).unwrap_err();
        assert_eq!(error.to_string(), ERROR, "{source:?}");

        let error = serde_yaml::to_string(&doc.as_ref()).unwrap_err();
        assert_eq!(error.to_string(), ERROR, "{source:?}");

        IgnoredAny::deserialize(doc.into_deserializer())?;
    }

    Ok(())
}

#[test]
fn alias_keys() -> Result<()> {
    assert_reads(
        "a: &x one\n*x : two\n",
        &BTreeMap::from([
            ("a".to_string(), "one".to_string()),
            ("one".into(), "two".into()),
        ]),
    );
    assert_reads(
        "- &x 5\n- &y true\n- {*x : 1}\n- {*y : 2}\n",
        &(
            5,
            true,
            BTreeMap::from([(5, 1)]),
            BTreeMap::from([(true, 2)]),
        ),
    );

    // In a flow mapping, also as a pair and with an anchor which is reused.
    assert_reads(
        "[&y d, [*y : 3], &x a, {*x : 1, b: &x c, *x : 2}]",
        &(
            "d".to_string(),
            vec![BTreeMap::from([("d".to_string(), 3)])],
            "a".to_string(),
            BTreeMap::from([
                ("a".to_string(), Value::from(1)),
                ("b".into(), "c".into()),
                ("c".into(), 2.into()),
            ]),
        ),
    );

    // Not an alias.
    assert_reads(
        "- &x a\n- {'*x': 1}\n- \"*x\": 2\n",
        &(
            "a".to_string(),
            BTreeMap::from([("*x".to_string(), 1)]),
            BTreeMap::from([("*x".to_string(), 2)]),
        ),
    );

    // Neither of these refers to a scalar.
    let doc = yaml::from_slice("[&x [1], {*x : 1, *y : 2}]")?;
    let (_, map) = <(IgnoredAny, BTreeMap<&str, u32>)>::deserialize(doc.into_deserializer())?;
    assert_eq!(map, BTreeMap::from([("*x", 1), ("*y", 2)]));
    Ok(())
}

/// A document where each level refers to the one before it `width` times.
fn nested_aliases(levels: usize, width: usize) -> String {
    let mut lines = vec![String::from("a0: &a0 [x]\n")];

    for n in 1..levels {
        let items = vec![format!("*a{}", n - 1); width].join(", ");
        lines.push(format!("a{n}: &a{n} [{items}]\n"));
    }

    lines.concat()
}

#[test]
fn alias_expansion_depth() -> Result<()> {
    // The mapping is a level of its own.
    let source = nested_aliases(127, 1);
    let doc = yaml::from_slice(&source)?;
    let value = Value::deserialize(doc.into_deserializer())?;
    assert_eq!(value, serde_yaml::from_str::<Value>(&source)?);
    assert_eq!(value, serde_yaml::to_value(doc.as_ref())?);

    let source = nested_aliases(128, 1);
    assert_eq!(
        read_error::<Value>(&source),
        "alias expands to more than 128 nested levels"
    );

    let doc = yaml::from_slice(&source)?;
    let error = serde_yaml::to_value(doc.as_ref()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "alias expands to more than 128 nested levels"
    );
    Ok(())
}

#[test]
fn alias_expansion_size() -> Result<()> {
    const ERROR: &str = "aliases expand to too much data";

    let source = nested_aliases(30, 9);
    assert_eq!(read_error::<Value>(&source), ERROR);

    let doc = yaml::from_slice(&source)?;
    let error = serde_yaml::to_value(doc.as_ref()).unwrap_err();
    assert_eq!(error.to_string(), ERROR);

    // Few values, but a lot of text.
    let source = format!(
        "a: &a {}\nb: &b [{}]\nc: [{}]\n",
        "x".repeat(100_000),
        ["*a"; 100].join(", "),
        ["*b"; 100].join(", ")
    );
    let doc = yaml::from_slice(&source)?;
    let error = BTreeMap::<&str, Value>::deserialize(doc.into_deserializer());
    assert_eq!(error.unwrap_err().to_string(), ERROR);

    // Aliases used as keys, in mappings which are not themselves aliased.
    for entry in ["- {*a : 1}\n", "- *a : 1\n"] {
        let source = format!("- &a {}\n{}", "x".repeat(100_000), entry.repeat(2_000));
        let doc = yaml::from_slice(&source)?;

        let error = Value::deserialize(doc.as_ref().into_deserializer()).unwrap_err();
        assert_eq!(error.to_string(), ERROR, "{entry:?}");

        let error = serde_yaml::to_value(doc.as_ref()).unwrap_err();
        assert_eq!(error.to_string(), ERROR, "{entry:?}");
    }

    // A value which is used a lot is fine.
    let items = ["x"; 500].join(", ");
    let uses = ["*a"; 500].join(", ");
    assert_reads(
        &format!("[&a [{items}], {uses}]"),
        &vec![vec!["x".to_string(); 500]; 501],
    );
    Ok(())
}

#[test]
fn leftover_elements() -> Result<()> {
    #[derive(Debug, Deserialize)]
    #[allow(unused)]
    struct Tuple(u32, u32);

    #[derive(Debug, Deserialize, PartialEq)]
    struct Two {
        a: u32,
        b: u32,
    }

    const ERROR: &str = "invalid length 3, expected sequence of 2 elements";

    for source in ["[1, 2, 3]", "- 1\n- 2\n- 3\n"] {
        for error in [
            read_error::<(u32, u32)>(source),
            read_error::<[u32; 2]>(source),
            read_error::<Tuple>(source),
            // Unlike `serde_yaml`, a struct can be read from a sequence.
            read_error::<Two>(source),
        ] {
            assert_eq!(error, ERROR, "{source:?}");
        }
    }

    assert_eq!(
        read_error::<(u32,)>("[1, 2]"),
        "invalid length 2, expected sequence of 1 element"
    );

    let doc = yaml::from_slice("[1, 2]")?;
    let two = Two::deserialize(doc.into_deserializer())?;
    assert_eq!(two, Two { a: 1, b: 2 });

    for source in ["Point: [1, 2, 3]", "Circle: [1, 2]"] {
        let doc = yaml::from_slice(source)?;
        let error = Shape::deserialize(doc.into_deserializer()).unwrap_err();
        assert!(error.to_string().starts_with("invalid length"), "{error}");
    }

    // All of a sequence is read when it is ignored.
    assert_reads::<(u32, IgnoredElements)>("[1, [2, 3]]", &(1, IgnoredElements));
    Ok(())
}

#[derive(Debug, PartialEq)]
struct IgnoredElements;

impl<'de> Deserialize<'de> for IgnoredElements {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        IgnoredAny::deserialize(deserializer).map(|_| IgnoredElements)
    }
}

#[test]
fn leftover_entries() {
    /// Reads a single entry of a mapping, and its value if `VALUE` is set.
    #[derive(Debug)]
    struct First<const VALUE: bool>;

    impl<'de, const VALUE: bool> Deserialize<'de> for First<VALUE> {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_map(First)
        }
    }

    impl<'de, const VALUE: bool> Visitor<'de> for First<VALUE> {
        type Value = Self;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a mapping")
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self, A::Error>
        where
            A: MapAccess<'de>,
        {
            map.next_key::<String>()?;

            if VALUE {
                map.next_value::<u32>()?;
            }

            Ok(self)
        }
    }

    assert_eq!(
        read_error::<First<true>>("{a: 1, b: 2}"),
        "invalid length 2, expected map containing 1 entry"
    );

    let doc = yaml::from_slice("{a: 1}").unwrap();
    First::<true>::deserialize(doc.into_deserializer()).unwrap();

    // The value is left behind.
    let error = First::<false>::deserialize(doc.into_deserializer()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid length 1, expected map containing 0 entries"
    );
}

#[test]
fn plain_scalars_as_strings() {
    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(transparent)]
    struct Newtype(String);

    for text in [
        "1.0", "12", "0x1F", "0o17", "+1", "1e3", ".inf", "true", "False", "~", "null", "NULL",
        "007", "x",
    ] {
        let source = format!("v: {text}\n");
        assert_reads(
            &source,
            &BTreeMap::from([("v".to_string(), text.to_string())]),
        );
        assert_reads(
            &source,
            &BTreeMap::from([("v".to_string(), Newtype(text.into()))]),
        );
    }

    assert_reads("v:\n", &BTreeMap::from([("v".to_string(), String::new())]));
    assert_reads("[&a 1.0, *a]", &["1.0".to_string(), "1.0".into()]);

    assert_eq!(
        read_error::<String>("[1]"),
        "invalid type: sequence, expected a string"
    );
    assert_eq!(
        read_error::<String>("{a: 1}"),
        "invalid type: map, expected a string"
    );
}

#[test]
fn plain_scalars_as_chars() {
    assert_reads("7", &'7');
    assert_reads("~", &'~');
    assert_reads("x", &'x');
    read_error::<char>("12");
    read_error::<char>("true");
}

#[test]
fn plain_scalars_as_variants() {
    #[derive(Debug, Deserialize, PartialEq)]
    enum Version {
        #[serde(rename = "1.0")]
        One,
        #[serde(rename = "2")]
        Two,
        #[serde(rename = "true")]
        True,
        #[serde(rename = "~")]
        Null,
    }

    assert_reads("1.0", &Version::One);
    assert_reads("2", &Version::Two);
    assert_reads("true", &Version::True);
    assert_reads("~", &Version::Null);
    assert_reads("[&a 1.0, *a]", &[Version::One, Version::One]);

    for source in ["1", "false", "null", "v:\n"] {
        read_error::<Version>(source);
    }
}

#[test]
fn empty_values_as_collections() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Defaults {
        #[serde(default)]
        x: u32,
    }

    #[derive(Debug, Deserialize)]
    #[allow(unused)]
    struct Required {
        x: u32,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Collections {
        a: Vec<u32>,
        b: BTreeMap<String, u32>,
        c: Defaults,
        d: Option<Vec<u32>>,
        e: [u32; 0],
    }

    let expected = Collections {
        a: vec![],
        b: BTreeMap::new(),
        c: Defaults { x: 0 },
        d: None,
        e: [],
    };

    assert_reads("a:\nb:\nc:\nd:\ne:\n", &expected);
    assert_reads("{a: , b: , c: , d: , e: }", &expected);
    assert_reads("a: &x\nb: *x\nc: *x\nd: *x\ne: *x\n", &expected);

    // Only an empty value is.
    for source in ["a: ~", "a: null", "a: ''", "a: 1"] {
        read_error::<BTreeMap<String, Vec<u32>>>(source);
        read_error::<BTreeMap<String, BTreeMap<String, u32>>>(source);
        read_error::<BTreeMap<String, Defaults>>(source);
    }

    assert_eq!(
        read_error::<BTreeMap<String, (u32, u32)>>("a:"),
        "invalid length 0, expected a tuple of size 2"
    );
    assert!(read_error::<BTreeMap<String, Required>>("a:").starts_with("missing field `x`"));
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged)]
enum Untagged {
    Unsigned(u64),
    Signed(i64),
    Null(()),
    String(String),
}

#[test]
fn null_in_untagged_enum() {
    for source in ["~", "null"] {
        assert_reads(source, &Untagged::Null(()));
    }

    assert_reads("[~, ]", &vec![Untagged::Null(())]);
    assert_reads(
        "a:\n",
        &BTreeMap::from([("a".to_string(), Untagged::Null(()))]),
    );
    assert_reads("~", &Value::Null);
    assert_reads("~", &None::<Untagged>);
}

#[test]
fn optional_keys() {
    type Map<K> = BTreeMap<Option<K>, u32>;

    let key = |key: &str| Some(key.to_string());

    assert_reads("a: 1", &Map::from([(key("a"), 1)]));
    assert_reads("5: 1", &Map::from([(Some(5), 1)]));
    assert_reads("{a: 1, ~: 2}", &Map::from([(key("a"), 1), (None, 2)]));

    for source in [
        "~: 1",
        "null: 1",
        "~ : 1",
        "&a ~: 1",
        "? ~\n: 1\n",
        "{? ~ : 1}",
        "{~ : 1}",
    ] {
        assert_reads(source, &Map::<String>::from([(None, 1)]));
    }

    for (source, text) in [
        ("'~': 1", "~"),
        ("\"~\": 1", "~"),
        ("\"~\" : 1", "~"),
        ("'': 1", ""),
        ("&a 'null': 1", "null"),
        ("? '~'\n: 1\n", "~"),
        ("{'~' : 1}", "~"),
        ("{\"\": 1}", ""),
        ("{? 'null' : 1}", "null"),
    ] {
        assert_reads(source, &Map::from([(key(text), 1)]));
    }

    // Not accepted by `serde_yaml`.
    for source in [": 1", "{: 1}"] {
        let doc = yaml::from_slice(source).unwrap();
        let map = Map::<String>::deserialize(doc.into_deserializer()).unwrap();
        assert_eq!(map, Map::from([(None, 1)]), "{source:?}");
    }

    assert_reads("[&a ~, {*a : 1}]", &((), Map::<String>::from([(None, 1)])));
    assert_reads(
        "[&a '~', {*a : 1}]",
        &("~".to_string(), Map::from([(key("~"), 1)])),
    );
}

#[test]
fn optional_keys_after_edit() -> Result<()> {
    let mut doc = yaml::from_slice("a: 1\n")?;
    let mut root = doc.as_mut().into_mapping_mut().context("missing mapping")?;
    root.insert_u32("~", 2);
    root.insert_u32("", 3);

    let map = BTreeMap::<Option<&str>, u32>::deserialize(doc.into_deserializer())?;
    let expected = BTreeMap::from([(Some("a"), 1), (Some("~"), 2), (Some(""), 3)]);
    assert_eq!(map, expected);
    Ok(())
}

#[test]
fn small_128_bit_numbers() -> Result<()> {
    let mut doc = yaml::from_slice("0\n")?;

    doc.as_mut().set_u128(5);
    let value = Untagged::deserialize(doc.into_deserializer())?;
    assert_eq!(value, Untagged::Unsigned(5));

    doc.as_mut().set_i128(5);
    let value = Untagged::deserialize(doc.into_deserializer())?;
    assert_eq!(value, Untagged::Unsigned(5));

    doc.as_mut().set_i128(-5);
    let value = Untagged::deserialize(doc.into_deserializer())?;
    assert_eq!(value, Untagged::Signed(-5));

    doc.as_mut().set_i128(u64::MAX.into());
    let value = Untagged::deserialize(doc.into_deserializer())?;
    assert_eq!(value, Untagged::Unsigned(u64::MAX));
    assert_eq!(serde_yaml::to_value(doc.as_ref())?, Value::from(u64::MAX));

    doc.as_mut().set_i128(i128::MIN);
    assert_eq!(i128::deserialize(doc.into_deserializer())?, i128::MIN);
    Ok(())
}
