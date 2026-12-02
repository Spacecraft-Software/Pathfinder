//! Integer / decimal numbers.
use super::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::cast::ToPrimitive;

/// Integer / decimal number.
///
/// The speciality of this type is that numbers are distinguished into
/// integers and 64-bit floating-point numbers.
/// This allows using integers to index arrays,
/// while using floating-point numbers to do general math.
///
/// Operations on numbers follow a few principles:
/// * The sum, difference, product, and remainder of two integers is integer.
/// * Any other operation between two numbers yields a float.
#[derive(Clone, Debug)]
pub enum Num {
    /// Machine-size integer
    Int(isize),
    /// Arbitrarily large integer
    BigInt(Rc<BigInt>),
    /// Floating-point number
    Float(f64),
    /// Decimal number
    Dec(Rc<String>),
}

impl Num {
    /// Create a big integer.
    pub fn big_int(i: BigInt) -> Self {
        Self::BigInt(i.into())
    }

    pub(crate) fn from_str(s: &str) -> Self {
        Self::from_str_radix(s, 10).unwrap_or_else(|| Self::Dec(Rc::new(s.to_string())))
    }

    /// Convert from an integral type to a machine-sized or big integer.
    pub fn from_integral<T: Copy + TryInto<isize> + Into<BigInt>>(x: T) -> Self {
        x.try_into()
            .map_or_else(|_| Num::big_int(x.into()), Num::Int)
    }

    /// Try to parse an integer from a string with given radix.
    pub fn from_str_radix(i: &str, radix: u32) -> Option<Self> {
        let int = || isize::from_str_radix(i, radix).ok().map(Num::Int);
        let big = || bigint_from_str_radix(i, radix).map(Self::big_int);
        int().or_else(big)
    }

    /// Try to parse a decimal string to a [`Self::Float`], else return NaN.
    pub fn from_dec_str(n: &str) -> Self {
        // TODO: changed to NaN!
        n.parse().map_or(Self::Float(f64::NAN), Self::Float)
    }

    pub(crate) fn is_int(&self) -> bool {
        matches!(self, Self::Int(_) | Self::BigInt(_))
    }

    /// If the value is a machine-sized integer, return it, else fail.
    pub fn as_isize(&self) -> Option<isize> {
        match self {
            Self::Int(i) => Some(*i),
            Self::BigInt(i) => i.to_isize(),
            // Pathfinder: `0 * -1` is -0 (patch 0003); jq takes it as 0.
            Self::Float(f) if *f == 0.0 => Some(0),
            _ => None,
        }
    }

    /// Pathfinder: an array index as jq 1.8.1 takes it: a fractional one
    /// truncated (C's cast); NaN, infinite or too large is no index (jq
    /// answers `null`).
    pub(crate) fn as_jq_index(&self) -> Option<PosUsize> {
        match self {
            Self::Float(_) | Self::Dec(_) => {
                let t = self.as_f64().trunc();
                (t.is_finite() && t.abs() < usize::MAX as f64)
                    .then(|| PosUsize(t >= 0.0, t.abs() as usize))
            }
            _ => self.as_pos_usize(),
        }
    }

    /// Pathfinder: a slice bound as jq 1.8.1 takes it: rounded outwards
    /// after a negative bound is counted from the end, so a start rounds
    /// down and an end up. `None` is no bound (NaN), as an open one.
    pub(crate) fn as_jq_bound(&self, end: bool) -> Option<PosUsize> {
        let f = &match self {
            Self::Float(_) | Self::Dec(_) => self.as_f64(),
            _ => return self.as_pos_usize(),
        };
        if f.is_nan() {
            return None;
        }
        let sat = |v: f64| {
            if v >= usize::MAX as f64 {
                usize::MAX
            } else {
                v as usize
            }
        };
        Some(if *f >= 0.0 {
            PosUsize(true, sat(if end { f.ceil() } else { f.floor() }))
        } else {
            let m = -f;
            PosUsize(false, sat(if end { m.floor() } else { m.ceil() }))
        })
    }

    pub(crate) fn as_pos_usize(&self) -> Option<PosUsize> {
        match self {
            Self::Int(i) => Some(PosUsize(*i >= 0, i.unsigned_abs())),
            Self::BigInt(i) => i
                .magnitude()
                .to_usize()
                .map(|u| PosUsize(i.sign() != Sign::Minus, u)),
            // Pathfinder: -0 indexes as 0, as in jq.
            Self::Float(f) if *f == 0.0 => Some(PosUsize(true, 0)),
            _ => None,
        }
    }

    /// If the value is or can be converted to float, return it, else fail.
    pub(crate) fn as_f64(&self) -> f64 {
        match self {
            Self::Int(n) => *n as f64,
            Self::BigInt(n) => n.to_f64().unwrap(),
            Self::Float(n) => *n,
            Self::Dec(n) => n.parse().unwrap(),
        }
    }

    pub(crate) fn length(&self) -> Self {
        match self {
            Self::Int(i) => Self::Int(i.abs()),
            Self::BigInt(i) => match i.sign() {
                Sign::Plus | Sign::NoSign => Self::BigInt(i.clone()),
                Sign::Minus => Self::BigInt(BigInt::from(i.magnitude().clone()).into()),
            },
            // Pathfinder: jq's `length` of a number is `jv_number_abs`,
            // which keeps a literal (`-1.10 | length` is `1.10`, M23).
            Self::Dec(n) => Self::Dec(
                n.strip_prefix('-')
                    .map_or_else(|| n.clone(), |p| Rc::new(p.into())),
            ),
            Self::Float(f) => Self::Float(f.abs()),
        }
    }
}

#[derive(Copy, Clone)]
pub(crate) struct PosUsize(pub(crate) bool, pub(crate) usize);

impl PosUsize {
    pub fn wrap(&self, len: usize) -> Option<usize> {
        self.0.then_some(self.1).or_else(|| len.checked_sub(self.1))
    }
}

#[test]
fn wrap_test() {
    let len = 4;
    let pos = |i| PosUsize(true, i);
    let neg = |i| PosUsize(false, i);
    assert_eq!(pos(0).wrap(len), Some(0));
    assert_eq!(pos(8).wrap(len), Some(8));
    assert_eq!(neg(1).wrap(len), Some(3));
    assert_eq!(neg(4).wrap(len), Some(0));
    assert_eq!(neg(8).wrap(len), None);
}

/// Pathfinder: the largest integer every double represents exactly. jq does
/// all arithmetic in doubles; within this bound an integer result is the same
/// either way, beyond it jq's rounding is reproduced by computing in `f64`.
const EXACT: isize = 1 << 53;

/// An integer operation as jq computes it: exact while the operands and the
/// result stay within [`EXACT`], in doubles otherwise.
fn int_as_jq(r: Option<isize>, x: isize, y: isize, op: fn(f64, f64) -> f64) -> Num {
    match r {
        Some(r) if x.abs() <= EXACT && y.abs() <= EXACT && r.abs() <= EXACT => Num::Int(r),
        _ => Num::Float(op(x as f64, y as f64)),
    }
}

fn int_or_big<const N: usize>(
    i: Option<isize>,
    x: [isize; N],
    f: fn([BigInt; N]) -> BigInt,
) -> Num {
    i.map_or_else(|| Num::big_int(f(x.map(BigInt::from))), Num::Int)
}

// Do not use `BigInt::parse_bytes`, because it accepts arbitrary underscores between digits.
// https://github.com/rust-num/num-bigint/issues/340
fn bigint_from_str_radix(s: &str, radix: u32) -> Option<BigInt> {
    use num_bigint::Sign::{Minus, Plus};
    let f = |c, sign| s.strip_prefix(c).map(|s| (sign, s));
    let (sign, num) = f('-', Minus).or_else(|| f('+', Plus)).unwrap_or((Plus, s));
    biguint_from_str_radix(num, radix).map(|bu| BigInt::from_biguint(sign, bu))
}

fn biguint_from_str_radix(s: &str, radix: u32) -> Option<BigUint> {
    assert!((2..=36).contains(&radix));
    if s.is_empty() {
        return None;
    }

    // normalize all characters to plain digit values
    let digits = s.bytes().map(|b| {
        Some(match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'z' => b - b'a' + 10,
            b'A'..=b'Z' => b - b'A' + 10,
            _ => return None,
        })
        .filter(|d| *d < radix as u8)
    });
    BigUint::from_radix_be(&digits.collect::<Option<Vec<_>>>()?, radix)
}

impl core::ops::Add for Num {
    type Output = Num;
    fn add(self, rhs: Self) -> Self::Output {
        use Num::*;
        match (self, rhs) {
            (Int(x), Int(y)) => int_as_jq(x.checked_add(y), x, y, |x, y| x + y),
            (Int(i), BigInt(b)) | (BigInt(b), Int(i)) => Float(b.to_f64().unwrap() + i as f64),
            (Int(i), Float(f)) | (Float(f), Int(i)) => Float(f + i as f64),
            (BigInt(x), BigInt(y)) => Float(x.to_f64().unwrap() + y.to_f64().unwrap()),
            (BigInt(i), Float(f)) | (Float(f), BigInt(i)) => Float(f + i.to_f64().unwrap()),
            (Float(x), Float(y)) => Float(x + y),
            (Dec(n), r) => Self::from_dec_str(&n) + r,
            (l, Dec(n)) => l + Self::from_dec_str(&n),
        }
    }
}

impl core::ops::Sub for Num {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        use Num::*;
        match (self, rhs) {
            (Int(x), Int(y)) => int_as_jq(x.checked_sub(y), x, y, |x, y| x - y),
            (Int(i), BigInt(b)) => Float(i as f64 - b.to_f64().unwrap()),
            (BigInt(b), Int(i)) => Float(b.to_f64().unwrap() - i as f64),
            (BigInt(x), BigInt(y)) => Float(x.to_f64().unwrap() - y.to_f64().unwrap()),
            (Float(f), Int(i)) => Float(f - i as f64),
            (Int(i), Float(f)) => Float(i as f64 - f),
            (Float(f), BigInt(i)) => Float(f - i.to_f64().unwrap()),
            (BigInt(i), Float(f)) => Float(i.to_f64().unwrap() - f),
            (Float(x), Float(y)) => Float(x - y),
            (Dec(n), r) => Self::from_dec_str(&n) - r,
            (l, Dec(n)) => l - Self::from_dec_str(&n),
        }
    }
}

impl core::ops::Mul for Num {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        use Num::*;
        match (self, rhs) {
            // A zero product with one negative factor is -0 in doubles.
            (Int(x), Int(y)) if (x == 0 || y == 0) && (x < 0) != (y < 0) => Float(-0.0),
            (Int(x), Int(y)) => int_as_jq(x.checked_mul(y), x, y, |x, y| x * y),

            (Int(i), BigInt(b)) | (BigInt(b), Int(i)) => Float(b.to_f64().unwrap() * i as f64),
            (BigInt(x), BigInt(y)) => Float(x.to_f64().unwrap() * y.to_f64().unwrap()),
            (BigInt(i), Float(f)) | (Float(f), BigInt(i)) => Float(f * i.to_f64().unwrap()),
            (Float(f), Int(i)) | (Int(i), Float(f)) => Float(f * i as f64),
            (Float(x), Float(y)) => Float(x * y),
            (Dec(n), r) => Self::from_dec_str(&n) * r,
            (l, Dec(n)) => l * Self::from_dec_str(&n),
        }
    }
}

impl core::ops::Div for Num {
    type Output = Self;
    fn div(self, rhs: Self) -> Self::Output {
        use Num::{BigInt, Dec, Float, Int};
        match (self, rhs) {
            (Int(l), r) => Float(l as f64) / r,
            (l, Int(r)) => l / Float(r as f64),
            (BigInt(l), r) => Float(l.to_f64().unwrap()) / r,
            (l, BigInt(r)) => l / Float(r.to_f64().unwrap()),
            (Float(x), Float(y)) => Float(x / y),
            (Dec(n), r) => Self::from_dec_str(&n) / r,
            (l, Dec(n)) => l / Self::from_dec_str(&n),
        }
    }
}

/// Pathfinder: jq's `dtoi`, which clamps a double to `intmax_t` before `%`.
///
/// Exactly 2^63 escapes both clamps and is converted by C's `(intmax_t)`,
/// which is undefined; x86-64's `cvttsd2si` (jq 1.8.1 as measured) yields
/// `i64::MIN` there, where Rust's `as` would saturate to `i64::MAX`.
fn dtoi(n: f64) -> i64 {
    const MIN: f64 = i64::MIN as f64;
    if n < MIN {
        i64::MIN
    } else if -n < MIN {
        i64::MAX
    } else if n >= -MIN {
        i64::MIN
    } else {
        n as i64
    }
}

impl Num {
    /// Pathfinder: the remainder as jq 1.8.1's `binop_mod` computes it: NaN
    /// if either side is NaN, else both sides are truncated to integers by
    /// [`dtoi`] (so `infinite % 1` is `0`, not NaN) and the remainder takes
    /// the dividend's sign. `None` when the truncated divisor is zero, which
    /// jq reports as an error.
    pub fn rem_jq(&self, rhs: &Self) -> Option<Self> {
        use Num::*;
        let (x, y) = match (self, rhs) {
            // Exact in doubles, so jq's conversion changes nothing.
            (Int(x), Int(y)) if x.abs() <= EXACT && y.abs() <= EXACT => {
                return x.checked_rem(*y).map(Int);
            }
            (x, y) => (x.as_f64(), y.as_f64()),
        };
        if x.is_nan() || y.is_nan() {
            return Some(Float(f64::NAN));
        }
        let (x, y) = (dtoi(x), dtoi(y));
        match y {
            0 => None,
            // `i64::MIN % -1` overflows; jq answers 0.
            -1 => Some(Int(0)),
            y => {
                let r = x % y;
                // jq's result is a double: beyond 2^53 it is rounded.
                Some(match isize::try_from(r) {
                    Ok(r) if r.abs() <= EXACT => Int(r),
                    _ => Float(r as f64),
                })
            }
        }
    }
}

impl core::ops::Rem for Num {
    type Output = Self;
    /// Pathfinder: [`Num::rem_jq`]; a zero divisor (guarded by `Val`) is NaN.
    fn rem(self, rhs: Self) -> Self::Output {
        self.rem_jq(&rhs).unwrap_or(Num::Float(f64::NAN))
    }
}

impl core::ops::Neg for Num {
    type Output = Self;
    fn neg(self) -> Self::Output {
        match self {
            // jq negates a literal exactly, so negation stays exact here.
            Self::Int(x) => int_or_big(x.checked_neg(), [x], |[x]| -x),
            Self::BigInt(x) => Self::big_int(-&*x),
            Self::Float(x) => Self::Float(-x),
            Self::Dec(n) => match n.strip_prefix('-') {
                Some(pos) => Self::Dec(pos.to_string().into()),
                // Pathfinder: decNumber's minus of a zero is a positive
                // zero (`-0.0` is `0.0`, M23).
                None if dec_is_zero(&n) => Self::Dec(n),
                None => Self::Dec(alloc::format!("-{n}").into()),
            },
        }
    }
}

impl Hash for Num {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            // hash machine-sized integers like floating-point numbers,
            // because they are also compared for equality that way
            Self::Int(i) => Self::Float(*i as f64).hash(state),
            // hash all non-finite floats, like NaN and infinity, to the same
            // note that `Val::hash` assumes that `Num::hash` always starts
            // with `state.write_u8(n)`, where `n < 2`
            Self::Float(f) => {
                state.write_u8(0);
                if f.is_finite() {
                    f.to_ne_bytes().hash(state);
                }
            }
            Self::Dec(d) => Self::from_dec_str(d).hash(state),
            Self::BigInt(i) => {
                let f = i.to_f64().unwrap();
                if f.is_finite() {
                    Self::Float(f).hash(state)
                } else {
                    state.write_u8(1);
                    i.hash(state)
                }
            }
        }
    }
}

#[test]
fn hash_nums() {
    use core::f64::consts::PI;
    use core::hash::BuildHasher;
    let h = |n| foldhash::fast::FixedState::with_seed(42).hash_one(n);

    assert_eq!(h(Num::Int(4096)), h(Num::big_int(4096.into())));
    assert_eq!(h(Num::Float(0.0)), h(Num::Int(0)));
    assert_eq!(h(Num::Float(3.0)), h(Num::big_int(3.into())));

    assert_ne!(h(Num::Float(0.2)), h(Num::Float(0.4)));
    assert_ne!(h(Num::Float(PI)), h(Num::big_int(3.into())));
    assert_ne!(h(Num::Float(0.2)), h(Num::Int(1)));
    assert_ne!(h(Num::Int(1)), h(Num::Int(2)));
}

impl PartialEq for Num {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Int(x), Self::Int(y)) => x == y,
            (Self::Int(i), Self::Float(f)) | (Self::Float(f), Self::Int(i)) => {
                f.is_finite() && float_eq(*i as f64, *f)
            }
            (Self::BigInt(x), Self::BigInt(y)) => x == y,
            (Self::Int(i), Self::BigInt(b)) | (Self::BigInt(b), Self::Int(i)) => {
                **b == BigInt::from(*i)
            }
            (Self::BigInt(i), Self::Float(f)) | (Self::Float(f), Self::BigInt(i)) => {
                f.is_finite() && float_eq(i.to_f64().unwrap(), *f)
            }
            (Self::Float(x), Self::Float(y)) => float_eq(*x, *y),
            (Self::Dec(x), Self::Dec(y)) if Rc::ptr_eq(x, y) => true,
            (Self::Dec(n), y) => &Self::from_dec_str(n) == y,
            (x, Self::Dec(n)) => x == &Self::from_dec_str(n),
        }
    }
}

impl Eq for Num {}

impl PartialOrd for Num {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Num {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Int(x), Self::Int(y)) => x.cmp(y),
            (Self::Int(x), Self::BigInt(y)) => BigInt::from(*x).cmp(y),
            (Self::Int(i), Self::Float(f)) => float_cmp(*i as f64, *f),
            (Self::BigInt(x), Self::Int(y)) => (**x).cmp(&BigInt::from(*y)),
            (Self::BigInt(x), Self::BigInt(y)) => x.cmp(y),
            // BigInt::to_f64 always yields Some, large values become f64::INFINITY
            (Self::BigInt(x), Self::Float(y)) => float_cmp(x.to_f64().unwrap(), *y),
            (Self::Float(f), Self::Int(i)) => float_cmp(*f, *i as f64),
            (Self::Float(x), Self::BigInt(y)) => float_cmp(*x, y.to_f64().unwrap()),
            (Self::Float(x), Self::Float(y)) => float_cmp(*x, *y),
            (Self::Dec(x), Self::Dec(y)) if Rc::ptr_eq(x, y) => Ordering::Equal,
            (Self::Dec(n), y) => Self::from_dec_str(n).cmp(y),
            (x, Self::Dec(n)) => x.cmp(&Self::from_dec_str(n)),
        }
    }
}

fn float_eq(left: f64, right: f64) -> bool {
    float_cmp(left, right) == Ordering::Equal
}

fn float_cmp(left: f64, right: f64) -> Ordering {
    if left == 0. && right == 0. {
        // consider negative and positive 0 as equal
        Ordering::Equal
    } else if left.is_nan() {
        // there are more than 50 shades of NaN, and which of these
        // you strike when you perform a calculation is not deterministic (!),
        // therefore `total_cmp` may yield different results for the same calculation
        // so we bite the bullet and handle this like in jq
        Ordering::Less
    } else if right.is_nan() {
        Ordering::Greater
    } else {
        f64::total_cmp(&left, &right)
    }
}

// Pathfinder: numbers are printed as jq 1.8.1 prints them. A float goes
// through jq's `jvp_dtoa_fmt` layout (shortest round-trip digits; `1e+17`,
// `1e-05`, no `.0` on an integral value); NaN is `null` and an infinity is
// the largest finite double, which keeps the output JSON. A decimal literal
// keeps its digits but is spelled the way jq's decNumber spells it (`1E+3`
// for `1e3`, `1.000` stays `1.000`).
impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Int(i) => write!(f, "{i}"),
            Self::BigInt(i) => write!(f, "{i}"),
            Self::Float(x) if x.is_nan() => write!(f, "null"),
            Self::Float(x) => f.write_str(&jq_float(x.clamp(f64::MIN, f64::MAX))),
            // Most literals are already canonical: no exponent, and no
            // leading zero to fold. Those are written through unchanged.
            Self::Dec(n) if dec_is_canonical(n) => f.write_str(n),
            Self::Dec(n) => f.write_str(&jq_dec(n).unwrap_or_else(|| n.to_string())),
        }
    }
}

/// jq's `jvp_dtoa_fmt`: David Gay's `g_fmt` over the shortest digits.
fn jq_float(x: f64) -> String {
    // `{:e}` is the shortest round-trip representation, like `dtoa` mode 0.
    let sci = alloc::format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(m) => ("-", m),
        None => ("", mantissa),
    };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let decpt = exp.parse::<i32>().unwrap_or(0) + 1;
    let (digits, decpt) = shortest_even(x, digits, decpt);
    let n = digits.len() as i32;
    let mut out = String::from(sign);
    if decpt <= -4 || decpt > n + 15 {
        out.push_str(&digits[..1]);
        if n > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = decpt - 1;
        out.push_str(&alloc::format!(
            "e{}{:02}",
            if e < 0 { '-' } else { '+' },
            e.abs()
        ));
    } else if decpt <= 0 {
        out.push_str("0.");
        out.extend(core::iter::repeat_n('0', (-decpt) as usize));
        out.push_str(&digits);
    } else if decpt >= n {
        out.push_str(&digits);
        out.extend(core::iter::repeat_n('0', (decpt - n) as usize));
    } else {
        out.push_str(&digits[..decpt as usize]);
        out.push('.');
        out.push_str(&digits[decpt as usize..]);
    }
    out
}

/// Pathfinder (T-079): of two shortest spellings equally near `x`, the
/// one `dtoa` gives, whose last digit is even. Rust's shortest digits take
/// the upper one (`776279296613980.25` is `…980.3`); jq's `…980.2`.
///
/// A tie is `x` exactly halfway between two `n`-digit decimals, so its
/// exact expansion has `n + 1` digits ending in 5. The check costs one
/// more formatting in the common case, and the exact expansion only when
/// that one ends in 5.
fn shortest_even(x: f64, digits: String, decpt: i32) -> (String, i32) {
    let n = digits.len();
    let last = digits.as_bytes()[n - 1];
    if last % 2 == 0 || !x.is_finite() {
        return (digits, decpt);
    }
    let digits_of = |s: String| -> String {
        let m = s.split_once('e').map_or(s.as_str(), |(m, _)| m);
        m.chars().filter(char::is_ascii_digit).collect()
    };
    // `n + 1` significant digits, rounded: a tie shows as a final 5.
    let near = digits_of(alloc::format!("{:.*e}", n, x.abs()));
    if near.len() != n + 1 || !near.ends_with('5') {
        return (digits, decpt);
    }
    // The exact expansion of a double has at most 767 significant digits.
    let exact = digits_of(alloc::format!("{:.800e}", x.abs()));
    if exact[n + 1..].bytes().any(|b| b != b'0') || exact[..=n] != near {
        return (digits, decpt);
    }
    // `x` is halfway: `digits` is one neighbour, the other is one unit in
    // the last place below (`near` starts with `digits` less one) or above.
    let lower = near[..n] != digits[..];
    let mut other: Vec<u8> = digits.clone().into_bytes();
    let mut i = n;
    if lower {
        // The last digit is odd, so there is no borrow.
        other[n - 1] -= 1;
    } else {
        loop {
            i -= 1;
            if other[i] == b'9' {
                other[i] = b'0';
                if i == 0 {
                    other.insert(0, b'1');
                    break;
                }
            } else {
                other[i] += 1;
                break;
            }
        }
    }
    let carried = other.len() > n;
    let decpt2 = if carried { decpt + 1 } else { decpt };
    while other.len() > 1 && other.last() == Some(&b'0') {
        other.pop();
    }
    let other = String::from_utf8(other).unwrap_or_default();
    // Only a spelling that reads back as `x` is a candidate.
    let back = alloc::format!("{}e{}", other, decpt2 - other.len() as i32);
    if back.parse::<f64>().ok() == Some(x.abs()) {
        (other, decpt2)
    } else {
        (digits, decpt)
    }
}

/// Whether the literal `n` is a zero (`0.0`, `0E+10`).
fn dec_is_zero(n: &str) -> bool {
    let zero = |n: &str| {
        let mantissa = n.split(['e', 'E']).next().unwrap_or(n);
        mantissa
            .bytes()
            .all(|b| matches!(b, b'0' | b'.' | b'+' | b'-'))
    };
    // A literal below Etiny is a zero once decNumber has rounded it.
    zero(n) || n.contains(['e', 'E']) && jq_dec(n).is_some_and(|d| zero(&d))
}

/// Whether decNumber would print the literal `n` exactly as written: plain
/// notation (no exponent) whose integer part is non-zero and has no leading
/// zero, or `0.` followed by fewer than six zeros before the first digit.
fn dec_is_canonical(n: &str) -> bool {
    let n = n.strip_prefix('-').unwrap_or(n);
    let b = n.as_bytes();
    // Pathfinder: a trailing `.` is dropped (`1.` is `1`, M23).
    if b.iter().any(|c| matches!(c, b'e' | b'E' | b'+')) || b.is_empty() || b.last() == Some(&b'.')
    {
        return false;
    }
    match b {
        [b'0', b'.', frac @ ..] => {
            let zeros = frac.iter().take_while(|c| **c == b'0').count();
            zeros < 6 && zeros < frac.len()
        }
        [b'1'..=b'9', ..] => true,
        _ => false,
    }
}

// Pathfinder: jq's decNumber context (`DEC_INIT_BASE`, `traps = 0`, its
// `digits` lowered so exponent arithmetic cannot overflow `int32`).
/// The context's largest adjusted exponent.
const DEC_EMAX: i64 = 999_999_999;
/// The context's smallest normal adjusted exponent.
const DEC_EMIN: i64 = -999_999_999;
/// The context's precision: `INT32_MAX - (DECDPUN - 1) - (emax - emin - 1)`.
const DEC_DIGITS: i64 = 147_483_648;
/// The smallest exponent a subnormal keeps (decNumber's Etiny).
const DEC_ETINY: i64 = DEC_EMIN - (DEC_DIGITS - 1);

/// decNumber's reading of an exponent's digits (`decNumberFromString`):
/// past nine significant digits it may have wrapped, so ten digits above
/// `1999999999`, or more than ten, are taken as twice `DECNUMMAXE`.
fn dec_exponent(e: &str) -> Option<i64> {
    let (neg, digits) = match e.as_bytes().first() {
        Some(b'-') => (true, &e[1..]),
        Some(b'+') => (false, &e[1..]),
        _ => (false, e),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits = match digits.trim_start_matches('0') {
        "" => "0",
        d => d,
    };
    let value = if digits.len() > 10 || digits.len() == 10 && digits.as_bytes()[0] > b'1' {
        2 * DEC_EMAX
    } else {
        digits.parse::<i64>().ok()?
    };
    Some(if neg { -value } else { value })
}

/// Rounds the decimal digits `coeff` half-up after dropping its last `drop`
/// digits, as decNumber's `decSetCoeff` and `decApplyRound` do.
fn dec_round_half_up(coeff: &str, drop: usize) -> String {
    let len = coeff.len();
    let (kept, guard) = match drop.cmp(&len) {
        // Everything and a zero guard digit go: the sticky rest cannot reach a half.
        Ordering::Greater => return String::from("0"),
        Ordering::Equal => ("", coeff.as_bytes()[0]),
        Ordering::Less => (&coeff[..len - drop], coeff.as_bytes()[len - drop]),
    };
    let mut out: Vec<u8> = if kept.is_empty() {
        alloc::vec![b'0']
    } else {
        kept.into()
    };
    if guard >= b'5' {
        let mut i = out.len();
        loop {
            if i == 0 {
                out.insert(0, b'1');
                break;
            }
            i -= 1;
            if out[i] == b'9' {
                out[i] = b'0';
            } else {
                out[i] += 1;
                break;
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// decNumber's to-scientific-string for a decimal literal, or `None` if the
/// text is not one. The literal is first finalized as `decNumberFromString`
/// finalizes it in jq's context: an overflow is an infinity, which jq prints
/// as the largest double; a zero's exponent is clamped to `emax` or Etiny;
/// a subnormal below Etiny is rounded half-up to it.
fn jq_dec(n: &str) -> Option<String> {
    let (sign, n) = match n.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", n.strip_prefix('+').unwrap_or(n)),
    };
    let (mantissa, exp) = match n.find(['e', 'E']) {
        Some(i) => (&n[..i], dec_exponent(&n[i + 1..])?),
        None => (n, 0),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if int.is_empty() && frac.is_empty()
        || !(int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let all: String = alloc::format!("{int}{frac}");
    let mut coeff = match all.trim_start_matches('0') {
        "" => String::from("0"),
        c => String::from(c),
    };
    let mut e = exp.checked_sub(i64::try_from(frac.len()).ok()?)?;
    if coeff == "0" {
        e = e.clamp(DEC_ETINY, DEC_EMAX);
    } else {
        let len = i64::try_from(coeff.len()).ok()?;
        if e.checked_add(len - 1)? > DEC_EMAX {
            let max = if sign.is_empty() { f64::MAX } else { f64::MIN };
            return Some(jq_float(max));
        }
        if e < DEC_ETINY {
            let drop = usize::try_from(DEC_ETINY - e).ok()?;
            coeff = dec_round_half_up(&coeff, drop);
            e = DEC_ETINY;
        }
    }
    let coeff = coeff.as_str();
    let len = coeff.len() as i64;
    let adjusted = e + len - 1;
    let mut out = String::from(sign);
    if e <= 0 && adjusted >= -6 {
        if e == 0 {
            out.push_str(coeff);
        } else if len > -e {
            let point = (len + e) as usize;
            out.push_str(&coeff[..point]);
            out.push('.');
            out.push_str(&coeff[point..]);
        } else {
            out.push_str("0.");
            out.extend(core::iter::repeat_n('0', (-e - len) as usize));
            out.push_str(coeff);
        }
    } else {
        out.push_str(&coeff[..1]);
        if len > 1 {
            out.push('.');
            out.push_str(&coeff[1..]);
        }
        out.push_str(&alloc::format!(
            "E{}{}",
            if adjusted < 0 { '-' } else { '+' },
            adjusted.abs()
        ));
    }
    Some(out)
}
