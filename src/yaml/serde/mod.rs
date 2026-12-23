//! Serde support for YAML.
//!
//! There are two serde related features available in this crate:
//! * `serde`, which serializes and deserializes the values in a document. This
//!   module documents it.
//! * `serde-edits`, which serializes a [`Document`] as a whole, formatting and
//!   edits included, so that a snapshot of it can be restored later.
//!
//! With the `serde` feature [`Value`] implements [`Serialize`], and both
//! [`Value`] and `&Document` implement [`IntoDeserializer`], which is used to
//! deserialize them into other types.
//!
//! [`Serialize`]: serde::Serialize
//! [`IntoDeserializer`]: serde::de::IntoDeserializer
//! [`Value`]: crate::yaml::Value
//! [`Document`]: crate::yaml::Document
//!
//! ```
//! use anyhow::Context;
//! use nondestructive::yaml;
//! use serde::Deserialize;
//! use serde::de::IntoDeserializer;
//!
//! const SOURCE: &str = r#"
//! name: Descartes
//! year: 1596
//! books:
//! - year: 1618
//!   title: Musicae Compendium
//! - year: 1628
//!   title: Regulae ad directionem ingenii
//! - year: 1630
//!   title: De solidorum elementis
//! - year: 1631
//!   title: La recherche de la vérité par la lumière naturelle
//! - year: 1633
//!   title: Le Monde and L'Homme
//! - year: 1637
//!   title: Discours de la méthode
//! - year: 1637
//!   title: La Géométrie
//! - year: 1641
//!   title: Meditationes de prima philosophia
//! - year: 1644
//!   title: Principia philosophiae
//! - year: 1647
//!   title: Notae in programma
//! - year: 1648
//!   title: La description du corps humain
//! - year: 1648
//!   title: Responsiones Renati Des Cartes...
//! - year: 1649
//!   title: Les passions de l'âme
//! - year: 1657
//!   title: Correspondance
//! "#;
//!
//! let doc = yaml::from_slice(SOURCE)?;
//!
//! let string = serde_yaml::to_string(&doc.as_ref())?;
//! assert_eq!(string.trim(), SOURCE.trim());
//!
//! #[derive(Deserialize)]
//! struct Book<'a> {
//!     title: &'a str,
//!     year: u32,
//! }
//!
//! #[derive(Deserialize)]
//! struct Record<'a> {
//!     name: &'a str,
//!     year: u32,
//!     #[serde(borrow)]
//!     books: Vec<Book<'a>>,
//! }
//!
//! let record = Record::deserialize(doc.into_deserializer())?;
//! assert_eq!(record.name, "Descartes");
//! assert_eq!(record.year, 1596);
//! assert_eq!(record.books.len(), 14);
//!
//! for book in &record.books {
//!     assert!(book.year >= 1600 && book.year < 1700);
//! }
//!
//! # Ok::<_, Box<dyn std::error::Error>>(())
//! ```
//!
//! ## Scalars
//!
//! How a scalar is read is up to the type it is read into. A number, boolean or
//! null can be read as a string, which is then its text as written, and a
//! missing value can be read as an empty string, sequence or mapping:
//!
//! ```
//! use nondestructive::yaml;
//! use serde::Deserialize;
//! use serde::de::IntoDeserializer;
//!
//! #[derive(Deserialize)]
//! struct Package {
//!     version: String,
//!     keywords: Vec<String>,
//! }
//!
//! let doc = yaml::from_slice("version: 1.0\nkeywords:\n")?;
//!
//! let package = Package::deserialize(doc.into_deserializer())?;
//! assert_eq!(package.version, "1.0");
//! assert!(package.keywords.is_empty());
//! # Ok::<_, Box<dyn std::error::Error>>(())
//! ```
//!
//! ## Aliases
//!
//! An alias such as `*a` is deserialized and serialized as the value it refers
//! to, which is the one [`Value::resolve_alias`] finds:
//!
//! ```
//! use std::collections::BTreeMap;
//!
//! use nondestructive::yaml;
//! use serde::Deserialize;
//! use serde::de::IntoDeserializer;
//!
//! let doc = yaml::from_slice("a: &ports [80, 443]\nb: *ports\n")?;
//!
//! let map = BTreeMap::<&str, Vec<u16>>::deserialize(doc.into_deserializer())?;
//! assert_eq!(map["b"], [80, 443]);
//!
//! let string = serde_yaml::to_string(&doc.as_ref())?;
//! assert_eq!(string, "a:\n- 80\n- 443\nb:\n- 80\n- 443\n");
//! # Ok::<_, Box<dyn std::error::Error>>(())
//! ```
//!
//! * An alias to an unknown anchor is an error, unless it is in something which
//!   is ignored.
//! * An alias used as a mapping key is the text of the scalar it refers to. If
//!   it refers to a collection or an unknown anchor, it is the text of the
//!   alias itself, such as `*a`.
//! * It is an error if an alias expands to something nested more than 128
//!   levels deep, or if the aliases together expand to far more than the size
//!   of the document. This protects against small documents which expand to
//!   enormous ones.
//!
//! [`Value::resolve_alias`]: crate::yaml::Value::resolve_alias

mod de;
mod error;
mod node;
mod number;
mod ser;

pub use self::error::Error;
