//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/nondestructive-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/nondestructive)
//! [<img alt="crates.io" src="https://img.shields.io/crates/v/nondestructive.svg?style=for-the-badge&color=fc8d62&logo=rust" height="20">](https://crates.io/crates/nondestructive)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-nondestructive-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/nondestructive)
//!
//! Edit YAML and TOML while keeping everything you did not touch.
//!
//! Loading a configuration file, changing one value and serializing it again
//! usually loses the comments, the quoting and the layout its author chose. This
//! crate keeps the document as it was written and changes only the text of what
//! you edit, so the result is a minimal diff.
//!
//! * A document you did not change is written back byte for byte, comments and
//!   whitespace included.
//! * New entries follow the indentation and style of their neighbours.
//! * The parsers are checked against the [yaml-test-suite] and [toml-test]
//!   suites.
//! * Documents can also be pretty printed with a layout of your choice.
//!
//! ```
//! use anyhow::Context;
//! use nondestructive::{toml, yaml};
//!
//! let mut doc = yaml::from_slice("name: Descartes # Philosopher\ncountry:   Holland\n")?;
//! let mut root = doc.as_mut().into_mapping_mut().context("missing mapping")?;
//! root.insert_string("country", "France");
//! root.insert_u32("born", 1596);
//!
//! assert_eq!(
//!     doc.to_string(),
//!     "name: Descartes # Philosopher\ncountry:   France\nborn: 1596\n"
//! );
//!
//! let mut doc = toml::from_slice("[package]\nname = 'example' # The name.\n")?;
//! let mut root = doc.as_mut().into_table_mut().context("missing root")?;
//! let mut package = root.get_mut("package").and_then(|v| v.into_table_mut()).context("missing package")?;
//! package.insert_string("version", "1.0.0");
//!
//! assert_eq!(
//!     doc.to_string(),
//!     "[package]\nname = 'example' # The name.\nversion = \"1.0.0\"\n"
//! );
//! # Ok::<_, anyhow::Error>(())
//! ```
//!
//! See the module of each format for how to use it and how it relates to the
//! specification:
//!
//! * [YAML support][yaml].
//! * [TOML support][toml].
//!
//! <br>
//!
//! ## Features
//!
//! * `default`: enables `std`, `yaml` and `toml`.
//! * `yaml`: the [YAML module][yaml]. Implies `std`.
//! * `toml`: the [TOML module][toml]. Implies `std`.
//! * `std`: links the standard library. Implies `alloc`.
//! * `alloc`: links the `alloc` crate.
//! * `serde`: [`serde`] support in the YAML module: values can be serialized,
//!   and documents and values deserialized. Only takes effect together with
//!   `yaml`.
//! * `serde-edits`: derives [`serde`] implementations for a YAML document's
//!   internal data, so a parsed document and its edits can be serialized and
//!   restored as a whole. Implies `std`; only takes effect together with `yaml`.
//! * `musli02`: implements musli 0.2 `Encode` and `Decode` (through `musli-core`)
//!   for the same data as `serde-edits`, so a document and the ids into it can be
//!   stored with formats such as `musli::storage`. Only takes effect together
//!   with `yaml`.
//!
//! Without `yaml` or `toml` the crate is empty.
//!
//! <br>
//!
//! ## Working with documents
//!
//! A document owns all of its text, and values are views into it. All access and
//! mutation goes through the document, which makes the API a bit harder to use
//! than your typical serialization library.
//!
//! In particular, each method which provides mutable access to a collection comes
//! in two variations: `as_<something>_mut` and `into_<something>_mut`. The first,
//! such as [`ValueMut::as_mapping_mut`], borrows from the [`ValueMut`] it is
//! called on. The second, such as [`ValueMut::into_mapping_mut`], consumes it and
//! returns a [`MappingMut`] which borrows from the document instead. Use `into_*`
//! when the [`ValueMut`] is a temporary, as in the example above: with
//! `doc.as_mut().as_mapping_mut()` the compiler reports that a temporary value is
//! dropped while borrowed.
//!
//! Values can also be addressed through [identifiers][Id], which do not borrow
//! from the document. This makes it possible to collect modifications before
//! applying them:
//!
//! ```
//! use anyhow::Context;
//! use nondestructive::yaml;
//!
//! let mut doc = yaml::from_slice("- 10\n- 24\n- 30\n")?;
//!
//! let mut edits = Vec::new();
//!
//! for value in doc.as_ref().as_sequence().context("missing sequence")? {
//!     let Some(n) = value.as_u32() else {
//!         continue;
//!     };
//!
//!     if n % 10 == 0 {
//!         edits.push((value.id(), n / 10));
//!     }
//! }
//!
//! for (id, new_number) in edits {
//!     doc.value_mut(id).set_u32(new_number);
//! }
//!
//! assert_eq!(doc.to_string(), "- 1\n- 24\n- 3\n");
//! # Ok::<_, anyhow::Error>(())
//! ```
//!
//! [`MappingMut`]: crate::yaml::MappingMut
//! [`ValueMut::as_mapping_mut`]: crate::yaml::ValueMut::as_mapping_mut
//! [`ValueMut::into_mapping_mut`]: crate::yaml::ValueMut::into_mapping_mut
//! [`ValueMut`]: crate::yaml::ValueMut
//! [Id]: crate::yaml::Id
//! [`serde`]: https://docs.rs/serde
//! [toml-test]: https://github.com/toml-lang/toml-test
//! [toml]: crate::toml
//! [yaml-test-suite]: https://github.com/yaml/yaml-test-suite
//! [yaml]: crate::yaml

#![deny(missing_docs)]
#![allow(clippy::module_inception)]
#![allow(clippy::module_name_repetitions)]
#![allow(clippy::new_without_default)]
#![allow(clippy::too_many_lines)]
#![cfg_attr(doc_cfg, feature(doc_cfg))]
#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "yaml")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "yaml")))]
pub mod yaml;

#[cfg(feature = "toml")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "toml")))]
pub mod toml;
