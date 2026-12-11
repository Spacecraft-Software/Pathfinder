//! Paths and their parts.

use crate::box_iter::{box_once, flat_map_with, map_with, then, BoxIter};
use crate::val::{ValRs, ValT, ValX, ValXs};
use crate::RcList;
use alloc::{boxed::Box, vec::Vec};

/// Path such as `.[].a?[1:]`.
#[derive(Clone, Debug)]
pub struct Path<F>(pub Vec<(Part<F>, Opt)>);

/// Part of a path, such as `[]`, `a`, and `[1:]` in `.[].a?[1:]`.
#[derive(Clone, Debug)]
pub enum Part<I> {
    /// Access arrays with integer and objects with string indices
    Index(I),
    /// Iterate over arrays with optional range bounds and over objects without bounds
    /// If both are `None`, return iterator over whole array/object
    Range(Option<I>, Option<I>),
}

/// Optionality of a path part, i.e. whether `?` is present.
///
/// For example, `[] | .a` fails with an error, while `[] | .a?` returns nothing.
/// By default, path parts are *essential*, meaning that they fail.
/// Annotating them with `?` makes them *optional*.
#[derive(Copy, Clone, Debug)]
pub enum Opt {
    /// Return nothing if the input cannot be accessed with the path
    Optional,
    /// Fail if the input cannot be accessed with the path
    Essential,
}

impl<I> Default for Part<I> {
    fn default() -> Self {
        Self::Range(None, None)
    }
}

impl Opt {
    /// If `self` is optional, return `x`, else fail with `f(x)`.
    pub fn fail<T, E>(self, x: T, f: impl FnOnce(T) -> E) -> Result<T, E> {
        match self {
            Self::Optional => Ok(x),
            Self::Essential => Err(f(x)),
        }
    }
}

impl<'a, U: Clone + 'a, E: Clone + 'a, T: Clone + IntoIterator<Item = Result<U, E>> + 'a> Path<T> {
    /// Every combination of the parts' indices.
    ///
    /// Pathfinder: jq evaluates a chain's subscripts (`gen_subexp`) outside
    /// the chain, the last one outermost, so `.[0,1][0,1]` takes the paths
    /// `[0,0]`, `[1,0]`, `[0,1]`, `[1,1]`, in that order.
    pub(crate) fn explode(self) -> impl Iterator<Item = Result<Path<U>, E>> + 'a {
        Path(Vec::new())
            .combinations(self.0.into_iter().rev())
            .map(|path| {
                path.map(|mut path| {
                    path.0.reverse();
                    path
                })
            })
    }
}

impl<'a, U: Clone + 'a> Path<U> {
    /// The paths that extend `self` by one index of each part, in loop
    /// order (the outermost part first).
    ///
    /// Pathfinder: an error a subscript yields is raised at once, before
    /// the subscripts inside it run, as jq's loop raises it: so
    /// `.[empty][.b]` on an array fails at `.b` (T-094), where taking only
    /// the full combinations found none and dropped the error.
    fn combinations<I, F, E>(self, mut iter: I) -> BoxIter<'a, Result<Self, E>>
    where
        I: Iterator<Item = (Part<F>, Opt)> + Clone + 'a,
        F: IntoIterator<Item = Result<U, E>> + Clone + 'a,
        E: 'a,
    {
        if let Some((part, opt)) = iter.next() {
            let parts = part.into_iter();
            flat_map_with(
                parts,
                (self, iter),
                move |part, (mut prev, iter)| match part {
                    Ok(part) => {
                        prev.0.push((part, opt));
                        prev.combinations(iter)
                    }
                    Err(e) => box_once(Err(e)),
                },
            )
        } else {
            box_once(Ok(self))
        }
    }
}

impl<'a, V: ValT + 'a> Path<V> {
    pub(crate) fn run(self, v: V) -> ValRs<'a, V> {
        run(self.0.into_iter(), v, |part, v| part.run(v))
    }

    pub(crate) fn paths(self, vp: (V, RcList<V>)) -> ValRs<'a, (V, RcList<V>), V> {
        // Pathfinder: on a value whose path is lost, the first part fails,
        // `?` or not, as jq 1.8.1's INDEX_OPT and EACH_OPT do.
        if let (Some(_), Some((part, _))) = (vp.1.lost(), self.0.first()) {
            return box_once(Err(part.lost(&vp.0)));
        }
        run(self.0.into_iter(), vp, |part, vp| part.paths(vp))
    }

    pub(crate) fn update<F>(mut self, v: V, f: F) -> ValX<'a, V>
    where
        F: Fn(V) -> ValXs<'a, V>,
    {
        if let Some(last) = self.0.pop() {
            update(self.0.into_iter(), last, v, &f)
        } else {
            // should be unreachable
            Ok(v)
        }
    }
}

fn run<'a, V: 'a, T: 'a>(
    mut iter: impl Iterator<Item = (Part<V>, Opt)> + Clone + 'a,
    val: T,
    f: fn(Part<V>, T) -> ValRs<'a, T, V>,
) -> ValRs<'a, T, V> {
    if let Some((part, opt)) = iter.next() {
        let essential = matches!(opt, Opt::Essential);
        let ys = f(part, val).filter(move |v| essential || v.is_ok());
        flat_map_with(ys, iter, move |v, iter| then(v, |v| run(iter, v, f)))
    } else {
        box_once(Ok(val))
    }
}

fn update<'a, V: ValT + 'a, P, F>(mut iter: P, last: (Part<V>, Opt), v: V, f: &F) -> ValX<'a, V>
where
    P: Iterator<Item = (Part<V>, Opt)> + Clone,
    F: Fn(V) -> ValXs<'a, V>,
{
    if let Some((part, opt)) = iter.next() {
        // Pathfinder: jq updates a path to nothing by deleting it, which
        // leaves an absent child absent (`{} | .a[0] |= empty` is `{}`). A
        // child that was absent and still has nothing set in it (`null`)
        // yields nothing, so the parent creates no key and pads no array.
        let absent = matches!(&part, Part::Index(idx) if v.jq_absent(idx));
        part.update(v, opt, |v| {
            let r = update(iter.clone(), last.clone(), v, f);
            let untouched = absent && matches!(&r, Ok(y) if y.jq_type() == "null");
            (!untouched).then_some(r).into_iter()
        })
    } else {
        last.0.update(v, last.1, f)
    }
}

impl<'a, V: ValT + 'a> Part<V> {
    fn run(&self, v: V) -> ValRs<'a, V> {
        match self {
            Self::Index(idx) => box_once(v.index(idx)),
            Self::Range(None, None) => Box::new(v.values()),
            Self::Range(from, upto) => box_once(v.range(from.as_ref()..upto.as_ref())),
        }
    }

    fn paths(&self, (v, p): (V, RcList<V>)) -> ValRs<'a, (V, RcList<V>), V> {
        match self {
            Self::Index(idx) => box_once(v.index(idx).map(|v| (v, p.cons(idx.clone())))),
            Self::Range(None, None) => Box::new(
                v.key_values()
                    .map(move |kv| kv.map(|(k, v)| (v, p.clone().cons(k)))),
            ),
            Self::Range(from, upto) => box_once(
                v.range(from.as_ref()..upto.as_ref())
                    .map(|v| (v, p.cons(V::from(from.clone()..upto.clone())))),
            ),
        }
    }

    /// Pathfinder: jq 1.8.1's error for this part applied to `v`, a value
    /// whose path is lost. jq writes a slice key with both bounds.
    fn lost(&self, v: &V) -> crate::Error<V> {
        use alloc::string::ToString;
        let bound = |b: &Option<V>| b.as_ref().map_or("null".into(), ToString::to_string);
        match self {
            Self::Index(idx) => crate::Error::path_index(v, idx.to_string()),
            Self::Range(None, None) => crate::Error::path_iter(v),
            Self::Range(from, upto) => {
                let k = alloc::format!("{{\"start\":{},\"end\":{}}}", bound(from), bound(upto));
                crate::Error::path_index(v, k)
            }
        }
    }

    fn update<F, I>(&self, v: V, opt: Opt, f: F) -> ValX<'a, V>
    where
        F: Fn(V) -> I,
        I: Iterator<Item = ValX<'a, V>>,
    {
        match self {
            Self::Index(idx) => v.map_index(idx, opt, f),
            Self::Range(None, None) => v.map_values(opt, f),
            Self::Range(from, upto) => v.map_range(from.as_ref()..upto.as_ref(), opt, f),
        }
    }
}

impl<'a, U: Clone + 'a, E: 'a, F: IntoIterator<Item = Result<U, E>> + Clone + 'a> Part<F> {
    /// Every combination of the part's indices, the first bound outermost.
    ///
    /// Pathfinder: an error in the first bound is raised before the second
    /// runs (`.[error("a"):empty]` fails), as in `Path::combinations`.
    fn into_iter(self) -> BoxIter<'a, Result<Part<U>, E>> {
        use Part::{Index, Range};
        match self {
            Index(i) => Box::new(i.into_iter().map(|i| i.map(Index))),
            Range(None, None) => box_once(Ok(Range(None, None))),
            Range(Some(from), None) => Box::new(
                from.into_iter()
                    .map(|from| from.map(|from| Range(Some(from), None))),
            ),
            Range(None, Some(upto)) => Box::new(
                upto.into_iter()
                    .map(|upto| upto.map(|upto| Range(None, Some(upto)))),
            ),
            Range(Some(from), Some(upto)) => {
                flat_map_with(from.into_iter(), upto, move |from, upto| match from {
                    Ok(from) => map_with(upto.into_iter(), from, move |upto, from| {
                        upto.map(|upto| Range(Some(from), Some(upto)))
                    }),
                    Err(e) => box_once(Err(e)),
                })
            }
        }
    }
}

impl<T> Path<T> {
    /// Apply `f` to the indices, the last part's first.
    ///
    /// Pathfinder: `f` may run a subscript at once (`collect_if_once`), and
    /// jq runs the last one outermost, so first: `.[input][input]` reads the
    /// last subscript's input before the first's.
    pub(crate) fn map_ref<'a, U>(&'a self, mut f: impl FnMut(&'a T) -> U) -> Path<U> {
        let path = self.0.iter().rev();
        let path = path.map(move |(part, opt)| (part.as_ref().map(&mut f), *opt));
        let mut path: Vec<_> = path.collect();
        path.reverse();
        Path(path)
    }
}

impl<T> Part<T> {
    /// Apply a function to the contained indices.
    pub(crate) fn map<U, F: FnMut(T) -> U>(self, mut f: F) -> Part<U> {
        use Part::{Index, Range};
        match self {
            Index(i) => Index(f(i)),
            Range(from, upto) => Range(from.map(&mut f), upto.map(&mut f)),
        }
    }
}

impl<F> Part<F> {
    fn as_ref(&self) -> Part<&F> {
        match self {
            Self::Index(i) => Part::Index(i),
            Self::Range(from, upto) => Part::Range(from.as_ref(), upto.as_ref()),
        }
    }
}

impl<F> From<Part<F>> for Path<F> {
    fn from(p: Part<F>) -> Self {
        Self(Vec::from([(p, Opt::Essential)]))
    }
}
