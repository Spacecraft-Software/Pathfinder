//! Values that can be processed by jaq.
//!
//! To process your own value type with jaq,
//! you need to implement the [`ValT`] trait.

use crate::box_iter::BoxIter;
use crate::path::Opt;
use core::fmt::Display;
use core::ops::{Add, Div, Mul, Neg, Rem, Sub};

// Makes `f64::from_str` accessible as intra-doc link.
#[cfg(doc)]
use core::str::FromStr;

/// Pathfinder: the first [`Prefix::CAP`] bytes of a text, never splitting a
/// character, for [`ValT::jq_quoted`]; a write past them fails, so that the
/// writer stops.
#[derive(Default)]
struct Prefix {
    text: alloc::string::String,
    /// Whether the text went on past what is kept.
    cut: bool,
}

impl Prefix {
    /// jq shows 14 bytes whole, and the first 11 of a longer text.
    const CAP: usize = 15;
}

impl core::fmt::Write for Prefix {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = Self::CAP - self.text.len();
        if s.len() <= room {
            self.text.push_str(s);
            return Ok(());
        }
        let end = (0..=room).rev().find(|&i| s.is_char_boundary(i));
        self.text.push_str(&s[..end.unwrap_or(0)]);
        self.cut = true;
        Err(core::fmt::Error)
    }
}

/// Value or eRror.
pub type ValR<T, V = T> = Result<T, crate::Error<V>>;
/// Stream of values and eRrors.
pub type ValRs<'a, T, V = T> = BoxIter<'a, ValR<T, V>>;
/// Value or eXception.
///
/// Use [`unwrap_valr`] to convert to [`ValR`].
pub type ValX<'a, T, V = T> = Result<T, crate::Exn<'a, V>>;
/// Stream of values and eXceptions.
pub type ValXs<'a, T, V = T> = BoxIter<'a, ValX<'a, T, V>>;

/// Convert a value exception [`ValX`] into a value result [`ValR`].
///
/// This should always succeed when called on results of a main filter.
/// For any other filter, this may not succeed, i.e. panic.
///
/// If you are writing a native filter, e.g. `f(f1; ...; fn)`,
/// do not use this function on outputs of `fi`!
///
/// This function will exit the current process if
/// the value exception results from a call to the filter `halt`.
/// If the `std` feature is disabled, this function panics instead.
/// In a future jaq 3.0, this function should only be provided if
/// the `std` feature is enabled.
pub fn unwrap_valr<T, V>(v: ValX<T, V>) -> ValR<T, V> {
    #[cfg(feature = "std")]
    let exit = |exit_code| std::process::exit(exit_code);
    #[cfg(not(feature = "std"))]
    let exit = |exit_code| panic!("halt({})", exit_code);

    let halt = |e: crate::Exn<_>| exit(e.get_halt().ok().unwrap());
    v.map_err(|e| e.get_err().unwrap_or_else(halt))
}

/// Range of options, used for iteration operations.
pub type Range<V> = core::ops::Range<Option<V>>;

/// Values that can be processed by jaq.
///
/// Implement this trait if you want jaq to process your own type of values.
pub trait ValT:
    Clone
    + Display
    + From<bool>
    + From<isize>
    + From<alloc::string::String>
    + From<Range<Self>>
    + FromIterator<Self>
    + PartialEq
    + PartialOrd
    + Add<Output = ValR<Self>>
    + Sub<Output = ValR<Self>>
    + Mul<Output = ValR<Self>>
    + Div<Output = ValR<Self>>
    + Rem<Output = ValR<Self>>
    + Neg<Output = ValR<Self>>
{
    /// Create a number from a string.
    ///
    /// The number should adhere to the format accepted by [`f64::from_str`].
    fn from_num(n: &str) -> ValR<Self>;

    /// Pathfinder: the value's type as jq names it (`"number"`, `"object"`),
    /// for jq's error messages.
    fn jq_type(&self) -> &'static str;

    /// Pathfinder: whether `.[index]` names nothing in the value: a key the
    /// object lacks, an index past either end of the array, anything of
    /// `null`. jq deletes a path through such a child without creating it.
    fn jq_absent(&self, _index: &Self) -> bool {
        false
    }

    /// Pathfinder: where jq's `jv_dels` deletes `self` from `container`,
    /// when that differs from `self`: a negative index into an array, as an
    /// index from its start (`len` when it falls before it, deleting
    /// nothing). jq resolves every index of a deletion before removing any.
    fn jq_del_index(&self, _container: &Self) -> Option<Self> {
        None
    }

    /// Pathfinder: a string's text, unescaped, for jq's error messages,
    /// when it is shorter than `max` bytes; `None` for a longer string or
    /// another value.
    ///
    /// A longer string is never copied: the whole of a 2 GB key, copied to
    /// learn its length, doubled what indexing with it took (T-091).
    fn jq_string(&self, max: usize) -> Option<alloc::string::String>;

    /// Pathfinder: the value as jq's error messages show it, its type and
    /// its JSON text cut short: `array ([1,2,3,4,5,...)` (jq's
    /// `jv_dump_string_trunc` into 15 bytes).
    ///
    /// Only the first 15 bytes of the text are written: the whole of a
    /// 1 GB string, written to be cut, took 2 GB (M24 fuzzing).
    fn jq_quoted(&self) -> alloc::string::String {
        use core::fmt::Write as _;
        let mut prefix = Prefix::default();
        // The error is `Prefix` stopping the value's text once it is full.
        let _ = write!(prefix, "{self}");
        let s = prefix.text;
        if !prefix.cut && s.len() <= 14 {
            return alloc::format!("{} ({s})", self.jq_type());
        }
        // jq keeps the first 11 bytes, never splitting a character.
        let end = s
            .char_indices()
            .map(|(i, c)| i + c.len_utf8())
            .take_while(|&end| end <= 11)
            .last()
            .unwrap_or(0);
        alloc::format!("{} ({}...)", self.jq_type(), &s[..end])
    }

    /// Create an associative map (or object) from a sequence of key-value pairs.
    ///
    /// This is used when creating values with the syntax `{k: v}`.
    fn from_map<I: IntoIterator<Item = (Self, Self)>>(iter: I) -> ValR<Self>;

    /// Yield the key-value pairs of a value.
    ///
    /// This is used to collect the paths of `.[]`.
    /// It should yield any `key` for which `value | .[key]` is defined,
    /// as well as its output.
    fn key_values(self) -> BoxIter<'static, ValR<(Self, Self), Self>>;

    /// Yield the children of a value.
    ///
    /// This is used by `.[]`.
    fn values(self) -> alloc::boxed::Box<dyn Iterator<Item = ValR<Self>>>;

    /// Yield the child of a value at the given index.
    ///
    /// This is used by `.[k]`.
    ///
    /// If `v.index(k)` is `Ok(_)`, then it is contained in `v.values()`.
    fn index(self, index: &Self) -> ValR<Self>;

    /// Yield a slice of the value with the given range.
    ///
    /// This is used by `.[s:e]`, `.[s:]`, and `.[:e]`.
    fn range(self, range: Range<&Self>) -> ValR<Self>;

    /// Map a function over the children of the value.
    ///
    /// This is used by
    /// - `.[]  |= f` (`opt` = [`Opt::Essential`]) and
    /// - `.[]? |= f` (`opt` = [`Opt::Optional`]).
    ///
    /// If the children of the value are undefined, then:
    ///
    /// - If `opt` is [`Opt::Essential`], return an error.
    /// - If `opt` is [`Opt::Optional`] , return the input value.
    fn map_values<'a, I: Iterator<Item = ValX<'a, Self>>>(
        self,
        opt: Opt,
        f: impl Fn(Self) -> I,
    ) -> ValX<'a, Self>;

    /// Map a function over the child of the value at the given index.
    ///
    /// This is used by `.[k] |= f`.
    ///
    /// See [`Self::map_values`] for the behaviour of `opt`.
    fn map_index<'a, I: Iterator<Item = ValX<'a, Self>>>(
        self,
        index: &Self,
        opt: Opt,
        f: impl Fn(Self) -> I,
    ) -> ValX<'a, Self>;

    /// Map a function over the slice of the value with the given range.
    ///
    /// This is used by `.[s:e] |= f`, `.[s:] |= f`, and `.[:e] |= f`.
    ///
    /// See [`Self::map_values`] for the behaviour of `opt`.
    fn map_range<'a, I: Iterator<Item = ValX<'a, Self>>>(
        self,
        range: Range<&Self>,
        opt: Opt,
        f: impl Fn(Self) -> I,
    ) -> ValX<'a, Self>;

    /// Return a boolean representation of the value.
    ///
    /// This is used by `if v then ...`.
    fn as_bool(&self) -> bool;

    /// Convert value into a string value.
    ///
    /// This is used by `"\(v)"`.
    fn into_string(self) -> Self;
}
