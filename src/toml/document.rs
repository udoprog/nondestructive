use core::fmt;

use alloc::boxed::Box;
use alloc::vec::Vec;

use std::io;

use crate::toml::data::{Data, Id};
use crate::toml::Value;

/// A top-level line of a document, with the whitespace and comments before
/// it.
#[derive(Debug, Clone)]
pub(crate) enum Item {
    Table {
        prefix: Box<str>,
        header: Box<str>,
    },
    KeyValue {
        prefix: Box<str>,
        key: Box<str>,
        eq: Box<str>,
        value: Id,
    },
}

/// A whitespace and comment preserving TOML document.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let input = r##"
/// ## The owner.
/// [owner]
/// name = "Tom" # Inline comment.
/// ports = [ 8000, 8001 ]
/// "##;
///
/// let doc = toml::from_slice(input)?;
///
/// let root = doc.as_ref().as_table().context("missing root")?;
/// let owner = root.get("owner").and_then(|v| v.as_table()).context("missing owner")?;
/// assert_eq!(owner.get("name").and_then(|v| v.as_str()), Some("Tom"));
/// assert_eq!(doc.to_string(), input);
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone)]
pub struct Document {
    data: Data,
    root: Id,
    items: Vec<Item>,
    suffix: Box<str>,
}

impl Document {
    pub(crate) fn from_parsed(data: Data, root: Id, items: Vec<Item>, suffix: Box<str>) -> Self {
        Self {
            data,
            root,
            items,
            suffix,
        }
    }

    /// Get the root table of the document as a [`Value`].
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = 32")?;
    /// let root = doc.as_ref().as_table();
    /// assert_eq!(root.and_then(|t| t.get("a")?.as_i64()), Some(32));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Value<'_> {
        Value::new(&self.data, self.root)
    }

    /// Get the value with the given [`Id`].
    ///
    /// An identifier from another document gives an unspecified value, which
    /// might be absent so that every accessor returns `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("a = [1, 2]")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let id = root.get("a").context("missing a")?.id();
    /// assert_eq!(doc.value(id).as_array().map(|a| a.len()), Some(2));
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn value(&self, id: Id) -> Value<'_> {
        Value::new(&self.data, id)
    }

    /// Write the document to the given [`io::Write`], reproducing parsed
    /// input byte for byte.
    ///
    /// # Errors
    ///
    /// Errors if the output fails to be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml;
    ///
    /// let input = "a = 1 # one\n\n[b]\nc = 'x'\n";
    /// let doc = toml::from_slice(input)?;
    ///
    /// let mut out = Vec::new();
    /// doc.write_to(&mut out)?;
    /// assert_eq!(out, input.as_bytes());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn write_to<O>(&self, output: O) -> io::Result<()>
    where
        O: io::Write,
    {
        let mut adapter = IoAdapter {
            output,
            error: None,
        };

        if self.write(&mut adapter).is_err() {
            return Err(adapter
                .error
                .unwrap_or_else(|| io::Error::other("formatting failed")));
        }

        Ok(())
    }

    fn write(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        for item in &self.items {
            match item {
                Item::Table { prefix, header } => {
                    out.write_str(prefix)?;
                    out.write_str(header)?;
                }
                Item::KeyValue {
                    prefix,
                    key,
                    eq,
                    value,
                } => {
                    out.write_str(prefix)?;
                    out.write_str(key)?;
                    out.write_str(eq)?;
                    self.data.write(*value, out)?;
                }
            }
        }

        out.write_str(&self.suffix)
    }
}

struct IoAdapter<O> {
    output: O,
    error: Option<io::Error>,
}

impl<O> fmt::Write for IoAdapter<O>
where
    O: io::Write,
{
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if let Err(error) = self.output.write_all(s.as_bytes()) {
            self.error = Some(error);
            return Err(fmt::Error);
        }

        Ok(())
    }
}

impl fmt::Display for Document {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(f)
    }
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}
