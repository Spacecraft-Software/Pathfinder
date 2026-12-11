def empty: {}[] as $x | .;

def error:                _error_empty  as $x | .    ;
def error(msgs):  (msgs | _error_empty) as $x | .    ;

# Booleans
def true:  0 == 0;
def false: 0 != 0;
def not: if . then false else true end;
def select(f): if f then . else empty end;

# Conversion
def tostring: "\(.)";

# Generators
# Pathfinder: jq's `range/3` is a definition, binding its first argument
# outermost; natives bind their last outermost, as jq's C builtins.
def range($from; $upto; $by): _range($from; $upto; $by);
# jq's `range/2` is its `RANGE` opcode, which takes only numbers; `range/3`
# is a definition and takes anything. A number is above `true`, below "".
# `RANGE` stops at `$from >= $upto` in C, never true of a NaN `$upto`, so
# that counts as infinity (`infinite` is not defined yet here).
def range($from; $upto):
  if $from > true and $from < "" and $upto > true and $upto < ""
  then _range($from; if $upto != $upto then 1e308 * 10 else $upto end; 1)
  else error("Range bounds must be numeric") end;
def range(to): range(0; to);
def repeat(f): def rec: f, rec; rec;
def recurse(f): def rec: ., (f | rec); rec;
def recurse: recurse(.[]?);
def recurse(f; cond): recurse(f | select(cond));
def while(cond; update): def rec: if cond then ., (update | rec) else empty end; rec;
def until(cond; update): def rec: if cond then . else update | rec end; rec;

# Paths
def paths:    skip(1; path      (..));
# Pathfinder: jq 1.8.1's is `path(..|select(p))|select(length > 0)`, so `p`
# runs on the input itself too, and its error there is raised (T-095).
def paths(p): _path_value(..) | if .[1] | p then .[0] | if . == [] then empty else . end else empty end;
# Pathfinder: jq's message for a path that is no array.
def getpath($path): if $path < [] or $path >= {} then error("Path must be specified as an array") else reduce $path[] as $p (.; .[$p]) end;
def setpath($path; $x): getpath($path) = $x;
def delpaths($paths): reduce $paths[] as $path (.; getpath($path) |= empty);

# Updates
def map(f): [.[] | f];
def map_values(f): .[] |= f;
# Pathfinder: jq 1.8.1's `walk`, bottom up; `.. |= f` updates top down.
# An object is at least `{}`, an array at least `[]` and below `{}`.
def walk(f): def w: if . < [] then . elif . < {} then map(w) else map_values(w) end | f; w;
def del(f): f |= empty;

# Arrays
def first:  .[ 0];
def last:   .[-1];
def nth(n): .[ n];
def join($s): .[] |= tostring | .[:-1][] += $s | reduce .[] as $x (""; . + $x);
# Pathfinder: `combinations` is jq 1.8.1's, in `pathfinder-json` (it needs `length`).

def nth(n; g): first(skip(n; g));

# Objects <-> Arrays
def   to_entries: [_key_values[] as [$key, $value] | { $key, $value }];
def from_entries: reduce (.[] | { (.key): .value }) as $x ({}; . + $x);
def with_entries(f): to_entries | map(f) | from_entries;

# Predicates
def isempty(g): first((g | false), true);
def all(g; cond): isempty(g | cond and empty);
def any(g; cond): isempty(g | cond  or empty) | not;
def all(cond): all(.[]; cond);
def any(cond): any(.[]; cond);
def all: all(.[]; .);
def any: any(.[]; .);
