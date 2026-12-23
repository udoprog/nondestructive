use core::fmt;

use bstr::{BStr, ByteSlice};
use serde::de::{
    self, EnumAccess, Error as _, Expected, IntoDeserializer, MapAccess, SeqAccess, Unexpected,
    VariantAccess, Visitor,
};
use serde::Deserializer;

use crate::yaml::raw;
use crate::yaml::serde::node::{AliasError, Key, Node, State};
use crate::yaml::serde::number::Number;
use crate::yaml::serde::Error;
use crate::yaml::{mapping, sequence, Document, Mapping, Sequence, Value};

impl From<AliasError<'_>> for Error {
    #[inline]
    fn from(error: AliasError<'_>) -> Self {
        Error::custom(error)
    }
}

impl<'de, 'a: 'de> IntoDeserializer<'de, Error> for &'a Document {
    type Deserializer = Value<'de>;

    #[inline]
    fn into_deserializer(self) -> Self::Deserializer {
        self.as_ref()
    }
}

impl<'de, 'a: 'de> IntoDeserializer<'de, Error> for Value<'a> {
    type Deserializer = Value<'de>;

    #[inline]
    fn into_deserializer(self) -> Self::Deserializer {
        self
    }
}

macro_rules! forward_to_node {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        $(
            #[inline]
            fn $method<V>(self, $($arg: $ty,)* visitor: V) -> Result<V::Value, Self::Error>
            where
                V: Visitor<'de>,
            {
                State::new(self).root().$method($($arg,)* visitor)
            }
        )*
    };
}

/// [`Deserializer`] implementation for [`Value`].
///
/// This allows a [`Value`] to be deserialized from any compatible type.
impl<'de> Deserializer<'de> for Value<'de> {
    type Error = Error;

    forward_to_node! {
        deserialize_any();
        deserialize_bool();
        deserialize_i8();
        deserialize_i16();
        deserialize_i32();
        deserialize_i64();
        deserialize_i128();
        deserialize_u8();
        deserialize_u16();
        deserialize_u32();
        deserialize_u64();
        deserialize_u128();
        deserialize_f32();
        deserialize_f64();
        deserialize_char();
        deserialize_str();
        deserialize_string();
        deserialize_bytes();
        deserialize_byte_buf();
        deserialize_option();
        deserialize_unit();
        deserialize_unit_struct(name: &'static str);
        deserialize_newtype_struct(name: &'static str);
        deserialize_seq();
        deserialize_tuple(len: usize);
        deserialize_tuple_struct(name: &'static str, len: usize);
        deserialize_map();
        deserialize_struct(name: &'static str, fields: &'static [&'static str]);
        deserialize_enum(name: &'static str, variants: &'static [&'static str]);
        deserialize_identifier();
        deserialize_ignored_any();
    }
}

impl<'de> Node<'de, '_> {
    fn visit_mapping<V>(self, mapping: Mapping<'de>, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        let len = mapping.len();
        let mut iter = MappingIter::new(self.enter()?, mapping.into_iter());
        let value = visitor.visit_map(&mut iter)?;

        if iter.read < len {
            return Err(Error::invalid_length(len, &ExpectedMapping(iter.read)));
        }

        Ok(value)
    }

    fn visit_sequence<V>(self, sequence: Sequence<'de>, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        let len = sequence.len();
        let mut iter = SequenceIter::new(self.enter()?, sequence.into_iter());
        let value = visitor.visit_seq(&mut iter)?;
        let read = len.saturating_sub(iter.iter.len());

        if read < len {
            return Err(Error::invalid_length(len, &ExpectedSequence(read)));
        }

        Ok(value)
    }
}

macro_rules! deserialize_scalar {
    ($($method:ident, $as:ident, $visit:ident;)*) => {
        $(
            #[inline]
            fn $method<V>(self, visitor: V) -> Result<V::Value, Self::Error>
            where
                V: Visitor<'de>,
            {
                let this = self.resolve()?;

                match this.value.$as() {
                    Some(value) => visitor.$visit(value),
                    None => this.deserialize_any(visitor),
                }
            }
        )*
    };
}

impl<'de> Deserializer<'de> for Node<'de, '_> {
    type Error = Error;

    #[inline]
    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;
        let value = this.value;

        match value.data.raw(value.id) {
            raw::Raw::Null(..) => visitor.visit_unit(),
            raw::Raw::Boolean(bool) => visitor.visit_bool(bool.value),
            raw::Raw::Number(raw) => match Number::parse(&value, raw.hint) {
                Some(Number::F32(value)) => visitor.visit_f32(value),
                Some(Number::F64(value)) => visitor.visit_f64(value),
                Some(Number::U8(value)) => visitor.visit_u8(value),
                Some(Number::U16(value)) => visitor.visit_u16(value),
                Some(Number::U32(value)) => visitor.visit_u32(value),
                Some(Number::U64(value)) => visitor.visit_u64(value),
                Some(Number::U128(value)) => visitor.visit_u128(value),
                Some(Number::I8(value)) => visitor.visit_i8(value),
                Some(Number::I16(value)) => visitor.visit_i16(value),
                Some(Number::I32(value)) => visitor.visit_i32(value),
                Some(Number::I64(value)) => visitor.visit_i64(value),
                Some(Number::I128(value)) => visitor.visit_i128(value),
                None => {
                    let string = value.data.str(raw.string);

                    if let Ok(string) = string.to_str() {
                        visitor.visit_borrowed_str(string)
                    } else {
                        visitor.visit_borrowed_bytes(string)
                    }
                }
            },
            raw::Raw::String(raw) => {
                let string = value.data.str(raw.id);

                if let Ok(string) = string.to_str() {
                    visitor.visit_borrowed_str(string)
                } else {
                    visitor.visit_borrowed_bytes(string)
                }
            }
            raw::Raw::Mapping(..) => {
                this.visit_mapping(Mapping::new(value.data, value.id), visitor)
            }
            raw::Raw::Sequence(..) => {
                this.visit_sequence(Sequence::new(value.data, value.id), visitor)
            }
            _ => Err(Self::Error::custom("cannot deserialize items")),
        }
    }

    deserialize_scalar! {
        deserialize_bool, as_bool, visit_bool;
        deserialize_i8, as_i8, visit_i8;
        deserialize_i16, as_i16, visit_i16;
        deserialize_i32, as_i32, visit_i32;
        deserialize_i64, as_i64, visit_i64;
        deserialize_i128, as_i128, visit_i128;
        deserialize_u8, as_u8, visit_u8;
        deserialize_u16, as_u16, visit_u16;
        deserialize_u32, as_u32, visit_u32;
        deserialize_u64, as_u64, visit_u64;
        deserialize_u128, as_u128, visit_u128;
        deserialize_f32, as_f32, visit_f32;
        deserialize_f64, as_f64, visit_f64;
        deserialize_bytes, as_bstr, visit_borrowed_bytes;
        deserialize_byte_buf, as_bstr, visit_borrowed_bytes;
    }

    #[inline]
    fn deserialize_char<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    #[inline]
    fn deserialize_str<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;

        match this.text().and_then(|text| text.to_str().ok()) {
            Some(value) => visitor.visit_borrowed_str(value),
            None => this.deserialize_any(visitor),
        }
    }

    #[inline]
    fn deserialize_string<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    #[inline]
    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;

        if this.value.is_null() {
            visitor.visit_none()
        } else {
            visitor.visit_some(this)
        }
    }

    #[inline]
    fn deserialize_unit<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;

        if this.value.is_null() {
            visitor.visit_unit()
        } else {
            this.deserialize_any(visitor)
        }
    }

    #[inline]
    fn deserialize_unit_struct<V>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_unit(visitor)
    }

    #[inline]
    fn deserialize_newtype_struct<V>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_newtype_struct(self)
    }

    #[inline]
    fn deserialize_seq<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;

        match this.value.as_sequence() {
            Some(sequence) => this.visit_sequence(sequence, visitor),
            None if this.is_empty() => {
                let iter = sequence::Iter::new(this.value.data, &[]);
                visitor.visit_seq(SequenceIter::new(this, iter))
            }
            None => this.deserialize_any(visitor),
        }
    }

    #[inline]
    fn deserialize_tuple<V>(self, _: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    #[inline]
    fn deserialize_tuple_struct<V>(
        self,
        _: &'static str,
        _: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    #[inline]
    fn deserialize_map<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;

        match this.value.as_mapping() {
            Some(mapping) => this.visit_mapping(mapping, visitor),
            None if this.is_empty() => {
                let iter = mapping::Iter::new(this.value.data, &[]);
                visitor.visit_map(MappingIter::new(this, iter))
            }
            None => this.deserialize_any(visitor),
        }
    }

    #[inline]
    fn deserialize_struct<V>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_map(visitor)
    }

    #[inline]
    fn deserialize_enum<V>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let this = self.resolve()?;

        if let Some(string) = this.text() {
            return visitor.visit_enum(UnitVariant { string });
        }

        let Some(mapping) = this.value.as_mapping() else {
            return this.deserialize_any(visitor);
        };

        let node = this.enter()?;
        let mut iter = mapping.iter();

        match (iter.next(), iter.next()) {
            (Some((variant, value)), None) => visitor.visit_enum(VariantValue {
                variant: KeyDeserializer::new(node.key(variant, value)?),
                value: node.child(value)?,
            }),
            _ => Err(Error::invalid_length(
                mapping.len(),
                &"a mapping with a single entry",
            )),
        }
    }

    #[inline]
    fn deserialize_identifier<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    #[inline]
    fn deserialize_ignored_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_unit()
    }
}

/// Deserializer for mapping keys, which are stored as text and only parsed
/// into numbers or booleans when the visitor asks for one.
struct KeyDeserializer<'de> {
    string: &'de BStr,
    null: bool,
}

impl<'de> KeyDeserializer<'de> {
    #[inline]
    fn new(key: Key<'de>) -> Self {
        Self {
            string: key.text,
            null: key.null,
        }
    }

    #[inline]
    fn parse<T>(&self) -> Option<T>
    where
        T: crate::yaml::number::FromYaml,
    {
        crate::yaml::number::parse(self.string)
    }
}

macro_rules! deserialize_key_number {
    ($($method:ident, $visit:ident, $ty:ty;)*) => {
        $(
            #[inline]
            fn $method<V>(self, visitor: V) -> Result<V::Value, Self::Error>
            where
                V: Visitor<'de>,
            {
                match self.parse::<$ty>() {
                    Some(value) => visitor.$visit(value),
                    None => self.deserialize_any(visitor),
                }
            }
        )*
    };
}

impl<'de> Deserializer<'de> for KeyDeserializer<'de> {
    type Error = Error;

    #[inline]
    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        if let Ok(string) = self.string.to_str() {
            visitor.visit_borrowed_str(string)
        } else {
            visitor.visit_borrowed_bytes(self.string)
        }
    }

    #[inline]
    fn deserialize_bool<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        if matches!(self.string.as_bytes(), b"true" | b"True" | b"TRUE") {
            visitor.visit_bool(true)
        } else if matches!(self.string.as_bytes(), b"false" | b"False" | b"FALSE") {
            visitor.visit_bool(false)
        } else {
            self.deserialize_any(visitor)
        }
    }

    deserialize_key_number! {
        deserialize_i8, visit_i8, i8;
        deserialize_i16, visit_i16, i16;
        deserialize_i32, visit_i32, i32;
        deserialize_i64, visit_i64, i64;
        deserialize_i128, visit_i128, i128;
        deserialize_u8, visit_u8, u8;
        deserialize_u16, visit_u16, u16;
        deserialize_u32, visit_u32, u32;
        deserialize_u64, visit_u64, u64;
        deserialize_u128, visit_u128, u128;
        deserialize_f32, visit_f32, f32;
        deserialize_f64, visit_f64, f64;
    }

    #[inline]
    fn deserialize_bytes<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_borrowed_bytes(self.string)
    }

    #[inline]
    fn deserialize_byte_buf<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_borrowed_bytes(self.string)
    }

    #[inline]
    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        if self.null {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    #[inline]
    fn deserialize_newtype_struct<V>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_newtype_struct(self)
    }

    #[inline]
    fn deserialize_enum<V>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_enum(UnitVariant {
            string: self.string,
        })
    }

    serde::forward_to_deserialize_any! {
        char str string unit unit_struct seq tuple tuple_struct map
        struct identifier ignored_any
    }
}

/// Enum given as a bare scalar, which can only name a unit variant.
struct UnitVariant<'de> {
    string: &'de BStr,
}

impl<'de> EnumAccess<'de> for UnitVariant<'de> {
    type Error = Error;
    type Variant = Self;

    #[inline]
    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let variant = seed.deserialize(KeyDeserializer {
            string: self.string,
            null: false,
        })?;
        Ok((variant, self))
    }
}

impl<'de> VariantAccess<'de> for UnitVariant<'de> {
    type Error = Error;

    #[inline]
    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }

    #[inline]
    fn newtype_variant_seed<T>(self, _: T) -> Result<T::Value, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        Err(Error::invalid_type(
            Unexpected::UnitVariant,
            &"newtype variant",
        ))
    }

    #[inline]
    fn tuple_variant<V>(self, _: usize, _: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        Err(Error::invalid_type(
            Unexpected::UnitVariant,
            &"tuple variant",
        ))
    }

    #[inline]
    fn struct_variant<V>(self, _: &'static [&'static str], _: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        Err(Error::invalid_type(
            Unexpected::UnitVariant,
            &"struct variant",
        ))
    }
}

/// Enum given as a single-entry mapping from variant name to its content.
struct VariantValue<'de, 's> {
    variant: KeyDeserializer<'de>,
    value: Node<'de, 's>,
}

impl<'de, 's> EnumAccess<'de> for VariantValue<'de, 's> {
    type Error = Error;
    type Variant = Node<'de, 's>;

    #[inline]
    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let variant = seed.deserialize(self.variant)?;
        Ok((variant, self.value))
    }
}

impl<'de> VariantAccess<'de> for Node<'de, '_> {
    type Error = Error;

    #[inline]
    fn unit_variant(self) -> Result<(), Self::Error> {
        de::Deserialize::deserialize(self)
    }

    #[inline]
    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        seed.deserialize(self)
    }

    #[inline]
    fn tuple_variant<V>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_tuple(len, visitor)
    }

    #[inline]
    fn struct_variant<V>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_struct("", fields, visitor)
    }
}

impl<'de> VariantAccess<'de> for Value<'de> {
    type Error = Error;

    #[inline]
    fn unit_variant(self) -> Result<(), Self::Error> {
        State::new(self).root().unit_variant()
    }

    #[inline]
    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        State::new(self).root().newtype_variant_seed(seed)
    }

    #[inline]
    fn tuple_variant<V>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        State::new(self).root().tuple_variant(len, visitor)
    }

    #[inline]
    fn struct_variant<V>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        State::new(self).root().struct_variant(fields, visitor)
    }
}

/// How many elements a visitor read out of a sequence with more in it.
struct ExpectedSequence(usize);

impl Expected for ExpectedSequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            1 => write!(f, "sequence of 1 element"),
            len => write!(f, "sequence of {len} elements"),
        }
    }
}

/// How many entries a visitor read out of a mapping with more in it.
struct ExpectedMapping(usize);

impl Expected for ExpectedMapping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            1 => write!(f, "map containing 1 entry"),
            len => write!(f, "map containing {len} entries"),
        }
    }
}

struct MappingIter<'de, 's> {
    node: Node<'de, 's>,
    iter: mapping::Iter<'de>,
    value: Option<Value<'de>>,
    /// How many entries have had both their key and value read.
    read: usize,
}

impl<'de, 's> MappingIter<'de, 's> {
    #[inline]
    fn new(node: Node<'de, 's>, iter: mapping::Iter<'de>) -> Self {
        Self {
            node,
            iter,
            value: None,
            read: 0,
        }
    }
}

impl<'de> MapAccess<'de> for MappingIter<'de, '_> {
    type Error = Error;

    #[inline]
    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: de::DeserializeSeed<'de>,
    {
        let Some((key, value)) = self.iter.next() else {
            return Ok(None);
        };

        self.value = Some(value);
        let key = KeyDeserializer::new(self.node.key(key, value)?);
        Ok(Some(seed.deserialize(key)?))
    }

    #[inline]
    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let Some(value) = self.value.take() else {
            return Err(Error::custom("missing value"));
        };

        self.read = self.read.saturating_add(1);
        seed.deserialize(self.node.child(value)?)
    }
}

struct SequenceIter<'de, 's> {
    node: Node<'de, 's>,
    iter: sequence::Iter<'de>,
}

impl<'de, 's> SequenceIter<'de, 's> {
    #[inline]
    fn new(node: Node<'de, 's>, iter: sequence::Iter<'de>) -> Self {
        Self { node, iter }
    }
}

impl<'de> SeqAccess<'de> for SequenceIter<'de, '_> {
    type Error = Error;

    #[inline]
    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        let Some(value) = self.iter.next() else {
            return Ok(None);
        };

        Ok(Some(seed.deserialize(self.node.child(value)?)?))
    }
}
