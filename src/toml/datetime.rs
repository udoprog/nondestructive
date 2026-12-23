use core::fmt;

/// A date, like `1979-05-27`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// The year, from 0 to 9999.
    pub year: u16,
    /// The month, from 1 to 12.
    pub month: u8,
    /// The day of the month, starting at 1.
    pub day: u8,
}

/// A time of day, like `07:32:00.999`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    /// The hour, from 0 to 23.
    pub hour: u8,
    /// The minute, from 0 to 59.
    pub minute: u8,
    /// The second, from 0 to 60 to allow for leap seconds.
    pub second: u8,
    /// Fractions of a second in nanoseconds, from 0 to 999999999. Digits
    /// beyond nanoseconds are truncated.
    pub nanosecond: u32,
}

/// The offset of a date-time from UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Offset {
    /// UTC, written as `Z`.
    Z,
    /// An offset in minutes, like `-07:00`.
    Minutes(i16),
}

/// A date, time or both, with an optional offset.
///
/// TOML has four kinds: an offset date-time has all three parts, a local
/// date-time has no [`Offset`], and a local date or a local time has only
/// its [`Date`] or [`Time`].
///
/// Its [`Display`][fmt::Display] is the normalized RFC 3339 form, with `T`
/// and `Z` in upper case. The text as written is the [`Value`]'s
/// [`Display`][fmt::Display].
///
/// [`Value`]: crate::toml::Value
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let doc = toml::from_slice("a = 1979-05-27 07:32:00z")?;
/// let root = doc.as_ref().as_table().context("missing root")?;
/// let a = root.get("a").context("missing a")?;
/// let dt = a.as_datetime().context("not a datetime")?;
///
/// assert_eq!(dt.date.map(|d| d.year), Some(1979));
/// assert_eq!(dt.offset, Some(toml::Offset::Z));
/// assert_eq!(dt.to_string(), "1979-05-27T07:32:00Z");
/// assert_eq!(a.to_string(), "1979-05-27 07:32:00z");
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Datetime {
    /// The date, absent for a local time.
    pub date: Option<Date>,
    /// The time, absent for a local date.
    pub time: Option<Time>,
    /// The offset, present only for an offset date-time.
    pub offset: Option<Offset>,
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)?;

        if self.nanosecond != 0 {
            let mut n = self.nanosecond;
            let mut width = 9usize;

            while n % 10 == 0 && width > 3 {
                n /= 10;
                width = width.saturating_sub(1);
            }

            write!(f, ".{n:0width$}")?;
        }

        Ok(())
    }
}

impl fmt::Display for Offset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Offset::Z => f.write_str("Z"),
            Offset::Minutes(m) => {
                let sign = if m < 0 { '-' } else { '+' };
                let m = m.unsigned_abs();
                write!(f, "{sign}{:02}:{:02}", m / 60, m % 60)
            }
        }
    }
}

impl fmt::Display for Datetime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(date) = &self.date {
            date.fmt(f)?;

            if self.time.is_some() {
                f.write_str("T")?;
            }
        }

        if let Some(time) = &self.time {
            time.fmt(f)?;
        }

        if let Some(offset) = &self.offset {
            offset.fmt(f)?;
        }

        Ok(())
    }
}

/// Parse a date-time, as found in a bare value with any space separating
/// date and time already included.
pub(crate) fn parse(raw: &str) -> Option<Datetime> {
    let mut s = Cursor {
        b: raw.as_bytes(),
        pos: 0,
    };

    let mut out = Datetime {
        date: None,
        time: None,
        offset: None,
    };

    if s.at(4) == Some(b'-') {
        out.date = Some(s.date()?);

        match s.peek() {
            None => return Some(out),
            Some(b'T' | b't' | b' ') => s.pos = s.pos.checked_add(1)?,
            Some(_) => return None,
        }
    }

    out.time = Some(s.time()?);

    if out.date.is_some() {
        out.offset = match s.peek() {
            Some(b'Z' | b'z') => {
                s.pos = s.pos.checked_add(1)?;
                Some(Offset::Z)
            }
            Some(sign @ (b'+' | b'-')) => {
                s.pos = s.pos.checked_add(1)?;
                let hour = s.digits(2)?;
                s.expect(b':')?;
                let minute = s.digits(2)?;

                if hour > 23 || minute > 59 {
                    return None;
                }

                let m = i16::try_from(hour.checked_mul(60)?.checked_add(minute)?).ok()?;
                Some(Offset::Minutes(if sign == b'-' {
                    m.checked_neg()?
                } else {
                    m
                }))
            }
            _ => None,
        };
    }

    if s.peek().is_some() {
        return None;
    }

    Some(out)
}

struct Cursor<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    fn at(&self, n: usize) -> Option<u8> {
        self.b.get(self.pos.checked_add(n)?).copied()
    }

    fn expect(&mut self, b: u8) -> Option<()> {
        if self.peek() != Some(b) {
            return None;
        }

        self.pos = self.pos.checked_add(1)?;
        Some(())
    }

    /// Read exactly `n` decimal digits.
    fn digits(&mut self, n: usize) -> Option<u32> {
        let mut value = 0u32;

        for _ in 0..n {
            let d = self.peek().filter(u8::is_ascii_digit)?;
            value = value
                .checked_mul(10)?
                .checked_add(u32::from(d.wrapping_sub(b'0')))?;
            self.pos = self.pos.checked_add(1)?;
        }

        Some(value)
    }

    fn date(&mut self) -> Option<Date> {
        let year = self.digits(4)?;
        self.expect(b'-')?;
        let month = self.digits(2)?;
        self.expect(b'-')?;
        let day = self.digits(2)?;

        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);

        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };

        if day == 0 || day > days {
            return None;
        }

        Some(Date {
            year: u16::try_from(year).ok()?,
            month: u8::try_from(month).ok()?,
            day: u8::try_from(day).ok()?,
        })
    }

    fn time(&mut self) -> Option<Time> {
        let hour = self.digits(2)?;
        self.expect(b':')?;
        let minute = self.digits(2)?;
        self.expect(b':')?;
        let second = self.digits(2)?;

        if hour > 23 || minute > 59 || second > 60 {
            return None;
        }

        let mut nanosecond = 0u32;

        if self.peek() == Some(b'.') {
            self.pos = self.pos.checked_add(1)?;
            let mut n = 0usize;
            let mut scale = 100_000_000u32;

            while let Some(d) = self.peek().filter(u8::is_ascii_digit) {
                nanosecond =
                    nanosecond.checked_add(u32::from(d.wrapping_sub(b'0')).checked_mul(scale)?)?;
                scale /= 10;
                n = n.saturating_add(1);
                self.pos = self.pos.checked_add(1)?;
            }

            if n == 0 {
                return None;
            }
        }

        Some(Time {
            hour: u8::try_from(hour).ok()?,
            minute: u8::try_from(minute).ok()?,
            second: u8::try_from(second).ok()?,
            nanosecond,
        })
    }
}
