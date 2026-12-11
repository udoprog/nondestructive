use core::fmt;
use core::ops::Range;

use std::io;

use crate::toml::data::{Data, Id};
use crate::toml::{Format, Pretty, Value, ValueMut};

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
}

impl Document {
    pub(crate) fn from_parsed(data: Data, root: Id) -> Self {
        Self { data, root }
    }

    pub(crate) fn into_data(self) -> Data {
        self.data
    }

    pub(crate) fn data(&self) -> &Data {
        &self.data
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

    /// Get the root table of the document as a [`ValueMut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 32 # answer\n")?;
    /// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
    /// root.insert_i64("a", 42);
    /// root.insert_bool("b", true);
    /// assert_eq!(doc.to_string(), "a = 42 # answer\nb = true\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_mut(&mut self) -> ValueMut<'_> {
        ValueMut::new(&mut self.data, self.root)
    }

    /// Get the value with the given [`Id`] mutably.
    ///
    /// An identifier from another document gives an unspecified value, which
    /// might be absent so that every edit does nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let mut doc = toml::from_slice("a = 1\nb = 2\n")?;
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let id = root.get("b").context("missing b")?.id();
    /// doc.value_mut(id).set_i64(3);
    /// assert_eq!(doc.to_string(), "a = 1\nb = 3\n");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn value_mut(&mut self, id: Id) -> ValueMut<'_> {
        ValueMut::new(&mut self.data, id)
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

    /// Get the byte range of the value with the given [`Id`] in the text of
    /// the document as it is currently written, which for an unmodified
    /// document is the text it was parsed from.
    ///
    /// * A value written as text, such as a string, an array or an inline
    ///   table, spans its text. This includes values nested inside of arrays
    ///   and inline tables.
    /// * A `[header]` table, or a table in an array of tables, spans from its
    ///   header to the end of the last key-value pair written after it,
    ///   excluding sub-tables with headers of their own and trailing
    ///   comments.
    /// * An array of tables spans from the header of its first table to the
    ///   end of its last.
    /// * A table defined by dotted keys spans from the first to the end of
    ///   the last of them, and a table only defined through the headers of
    ///   its sub-tables, like `a` in `[a.b]`, spans those sub-tables.
    /// * The root table spans the whole document.
    ///
    /// Returns `None` for an identifier which is not in the document, or a
    /// table with nothing written for it.
    ///
    /// Spans are computed from the current text, so they follow edits. Each
    /// call walks the document.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::toml;
    ///
    /// let doc = toml::from_slice("[[refs]]\nurls = ['a', \"b\"] # c\n")?;
    /// let text = doc.to_string();
    ///
    /// let root = doc.as_ref().as_table().context("missing root")?;
    /// let refs = root.get("refs").and_then(|v| v.as_array()).context("missing refs")?;
    /// let row = refs.get(0).context("missing row")?;
    /// let url = row.as_table().and_then(|t| t.get("urls")?.as_array()?.get(1)).context("missing url")?;
    ///
    /// let span = doc.span(url.id()).context("missing span")?;
    /// assert_eq!(&text[span], "\"b\"");
    ///
    /// let span = doc.span(row.id()).context("missing span")?;
    /// assert_eq!(&text[span], "[[refs]]\nurls = ['a', \"b\"]");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    pub fn span(&self, id: Id) -> Option<Range<usize>> {
        self.data.span(id)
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

    /// Pretty print the document with the given `format`.
    ///
    /// This writes the document with a new layout, while the document itself
    /// is left as it is. Values are kept, and so are comments, which stay on
    /// the lines of the values and tables they belong to. See [`Format`] for
    /// what is changed.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format};
    ///
    /// let doc = toml::from_slice("# Settings.\nname   =\"example\"\n[ deps ]\nserde={version='1.0',features=[\"derive\"]} # Serde.\n")?;
    ///
    /// let format = Format::new();
    ///
    /// assert_eq!(
    ///     doc.pretty(&format).to_string(),
    ///     "# Settings.\nname = \"example\"\n\n[deps]\nserde = { version = '1.0', features = [\"derive\"] } # Serde.\n"
    /// );
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn pretty<'a>(&'a self, format: &'a Format) -> Pretty<'a> {
        Pretty::new(self, format)
    }

    /// Write the document pretty printed to the given `output`, see
    /// [`Document::pretty`].
    ///
    /// # Errors
    ///
    /// Raises an I/O error if the underlying resource being written to raises
    /// it.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::toml::{self, Format, Layout};
    ///
    /// let doc = toml::from_slice("a = [1,2]\n")?;
    ///
    /// let mut out = Vec::new();
    /// doc.write_pretty_to(&mut out, &Format::new().indent(2).layout(Layout::Expanded))?;
    /// assert_eq!(out, b"a = [\n  1,\n  2,\n]\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    pub fn write_pretty_to<O>(&self, output: O, format: &Format) -> io::Result<()>
    where
        O: io::Write,
    {
        Pretty::new(self, format).write_to(output)
    }

    fn write(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        self.data.write_document(out)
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
