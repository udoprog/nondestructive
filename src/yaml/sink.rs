use core::convert::Infallible;
use core::fmt;

use alloc::vec::Vec;

use std::io;

use bstr::BStr;

/// Something the bytes of a document are written to.
pub(crate) trait Sink {
    type Error;

    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}

impl<S> Sink for &mut S
where
    S: ?Sized + Sink,
{
    type Error = S::Error;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        (**self).write(bytes)
    }
}

impl Sink for Vec<u8> {
    type Error = Infallible;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

pub(crate) struct IoSink<O>(pub(crate) O);

impl<O> Sink for IoSink<O>
where
    O: io::Write,
{
    type Error = io::Error;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.write_all(bytes)
    }
}

/// Writes text, replacing invalid UTF-8 with `U+FFFD`.
pub(crate) struct FmtSink<'a, 'b>(pub(crate) &'a mut fmt::Formatter<'b>);

impl Sink for FmtSink<'_, '_> {
    type Error = fmt::Error;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        write!(self.0, "{}", BStr::new(bytes))
    }
}
