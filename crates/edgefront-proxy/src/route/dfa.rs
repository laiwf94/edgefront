//! A small, precompiled DFA for the regexes routes usually carry, run on
//! ASCII values.
//!
//! The regex crate keeps, for every compiled pattern, its program, a pool
//! of per-thread caches and a lazily built DFA. Each of those is its own
//! allocation, so a route lookup that reaches a regex nobody used lately
//! waits on a few dozen cache misses before it reads the first byte of the
//! path (docs/benchmarks/routing.md). [`AsciiDfa`] is the same question
//! answered from one allocation of a few hundred bytes: the literal text
//! every match starts with, a 128-entry byte class map and a transition
//! table of one byte per entry.
//!
//! It covers a subset of the syntax, enough for path and header patterns:
//! literals, `.`, bracket classes with ranges and negation, `\d \w \s` and
//! their negations, escaped punctuation, groups, `(?:...)`, alternation,
//! the repetitions `* + ? {n} {n,} {n,m}` (lazy or not, which cannot
//! change a whole-value match), `^` as the pattern's first character and
//! `$` as its last. Anything else (other flags, assertions, Unicode
//! classes, non-ASCII literals, nested or set-operation classes) is left
//! to the regex crate, as is a pattern whose DFA would need more than
//! [`MAX_STATES`] states.
//!
//! On an ASCII value the subset means the same in Unicode mode as in ASCII
//! mode: `.` is any byte but `\n`, `\d` is `[0-9]`, `\w` is
//! `[0-9A-Za-z_]`, `\s` is `[\t\n\x0B\x0C\r ]`, and case folding (with
//! `ignore_case`) pairs ASCII letters only, since the characters Unicode
//! adds to `k` and `s` are not ASCII. A value with a byte over 0x7F is
//! always matched by the regex crate instead; the caller checks that.

/// Most DFA states, the dead state included: ids fit in a byte, and so
/// does the first accepting id when no state accepts.
pub const MAX_STATES: usize = 255;

/// Most NFA states while compiling; a pattern needing more is left to
/// the regex crate.
const MAX_NFA_STATES: usize = 4096;

/// The largest repetition count the parser accepts.
const MAX_REPEAT: u32 = 1000;

/// A set of ASCII bytes, bit `b` for byte `b`.
type Set = u128;

const ALL: Set = u128::MAX;

fn byte(b: u8) -> Set {
    1 << b
}

fn range(lo: u8, hi: u8) -> Set {
    (lo..=hi).fold(0, |s, b| s | byte(b))
}

fn digit() -> Set {
    range(b'0', b'9')
}

fn word() -> Set {
    digit() | range(b'a', b'z') | range(b'A', b'Z') | byte(b'_')
}

fn space() -> Set {
    range(b'\t', b'\r') | byte(b' ')
}

/// Adds the other case of every ASCII letter in `s`.
fn fold(s: Set) -> Set {
    let lower = range(b'a', b'z');
    let upper = range(b'A', b'Z');
    s | ((s & lower) >> 32) | ((s & upper) << 32)
}

#[derive(Debug, Clone)]
enum Node {
    /// Matches the empty string.
    Empty,
    Set(Set),
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}

impl Node {
    fn min_len(&self) -> u64 {
        match self {
            Node::Empty => 0,
            Node::Set(_) => 1,
            Node::Concat(v) => v.iter().fold(0, |n, x| n.saturating_add(x.min_len())),
            Node::Alt(v) => v.iter().map(Node::min_len).min().unwrap_or(0),
            Node::Repeat { node, min, .. } => node.min_len().saturating_mul(u64::from(*min)),
        }
    }

    /// `None` when unbounded, or too long to count.
    fn max_len(&self) -> Option<u64> {
        match self {
            Node::Empty => Some(0),
            Node::Set(_) => Some(1),
            Node::Concat(v) => v
                .iter()
                .try_fold(0u64, |n, x| x.max_len().and_then(|l| n.checked_add(l))),
            Node::Alt(v) => v
                .iter()
                .map(Node::max_len)
                .try_fold(0, |m, l| l.map(|l| m.max(l))),
            Node::Repeat { node, max, .. } => match (node.max_len(), max) {
                (Some(0), _) => Some(0),
                (Some(l), Some(max)) => l.checked_mul(u64::from(*max)),
                _ => None,
            },
        }
    }

    fn sets(&self, out: &mut Vec<Set>) {
        match self {
            Node::Empty => {}
            Node::Set(s) => out.push(*s),
            Node::Concat(v) | Node::Alt(v) => v.iter().for_each(|n| n.sets(out)),
            Node::Repeat { node, .. } => node.sets(out),
        }
    }
}

/// Parses the supported subset; `None` for anything outside it.
struct Parser<'a> {
    p: &'a [u8],
    at: usize,
    ignore_case: bool,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.p.get(self.at).copied()
    }

    fn peek2(&self) -> Option<u8> {
        self.p.get(self.at + 1).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn literal(&self, c: u8) -> Set {
        if self.ignore_case {
            fold(byte(c))
        } else {
            byte(c)
        }
    }

    fn alt(&mut self, depth: u32) -> Option<Node> {
        if depth > 64 {
            return None;
        }
        let mut branches = vec![self.concat(depth)?];
        while self.eat(b'|') {
            branches.push(self.concat(depth)?);
        }
        Some(if branches.len() == 1 {
            branches.pop().expect("one branch")
        } else {
            Node::Alt(branches)
        })
    }

    fn concat(&mut self, depth: u32) -> Option<Node> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == b'|' || c == b')' {
                break;
            }
            let atom = self.atom(depth)?;
            items.push(self.repeats(atom)?);
        }
        Some(match items.len() {
            0 => Node::Empty,
            1 => items.pop().expect("one item"),
            _ => Node::Concat(items),
        })
    }

    fn atom(&mut self, depth: u32) -> Option<Node> {
        let start = self.at;
        let c = self.bump()?;
        Some(match c {
            b'(' => {
                if self.eat(b'?') && !self.eat(b':') {
                    // Flags, names and look-around are left to the regex crate.
                    return None;
                }
                let inner = self.alt(depth + 1)?;
                if !self.eat(b')') {
                    return None;
                }
                inner
            }
            b'[' => Node::Set(self.class()?),
            b'.' => Node::Set(ALL & !byte(b'\n')),
            // Only where they are no-ops: the pattern is matched whole.
            b'^' if start == 0 && !self.quantifier_next() => Node::Empty,
            b'$' if self.at == self.p.len() => Node::Empty,
            b'\\' => match self.bump()? {
                b'd' => Node::Set(digit()),
                b'D' => Node::Set(!digit()),
                b'w' => Node::Set(word()),
                b'W' => Node::Set(!word()),
                b's' => Node::Set(space()),
                b'S' => Node::Set(!space()),
                e if escapable(e) => Node::Set(self.literal(e)),
                _ => return None,
            },
            b'^' | b'$' | b'*' | b'+' | b'?' | b'{' | b'}' | b']' | b')' => return None,
            c if c.is_ascii() => Node::Set(self.literal(c)),
            _ => return None,
        })
    }

    fn quantifier_next(&self) -> bool {
        matches!(self.peek(), Some(b'*' | b'+' | b'?' | b'{'))
    }

    /// At most one quantifier (with an optional lazy `?`) after an atom.
    fn repeats(&mut self, atom: Node) -> Option<Node> {
        let (min, max) = match self.peek() {
            Some(b'*') => (0, None),
            Some(b'+') => (1, None),
            Some(b'?') => (0, Some(1)),
            Some(b'{') => {
                self.at += 1;
                let min = self.number()?;
                let max = if self.eat(b',') {
                    if self.peek() == Some(b'}') {
                        None
                    } else {
                        Some(self.number()?)
                    }
                } else {
                    Some(min)
                };
                if self.peek() != Some(b'}') || max.is_some_and(|m| m < min) {
                    return None;
                }
                (min, max)
            }
            _ => return Some(atom),
        };
        self.at += 1;
        self.eat(b'?');
        if self.quantifier_next() {
            return None;
        }
        Some(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits = std::str::from_utf8(&self.p[start..self.at]).ok()?;
        digits.parse().ok().filter(|&n| n <= MAX_REPEAT)
    }

    /// A bracket class, after its `[`.
    fn class(&mut self) -> Option<Set> {
        let negated = self.eat(b'^');
        if self.peek() == Some(b']') {
            return None;
        }
        let mut set: Set = 0;
        let mut first = true;
        loop {
            let c = self.bump()?;
            match c {
                b']' => break,
                b'[' => return None,
                b'&' | b'~' if self.peek() == Some(c) => return None,
                b'-' if self.peek() == Some(b'-') => return None,
                b'-' if first || self.peek() == Some(b']') => set |= byte(b'-'),
                b'-' => return None,
                b'\\' => {
                    let e = self.bump()?;
                    let item = match e {
                        b'd' => digit(),
                        b'D' => !digit(),
                        b'w' => word(),
                        b'W' => !word(),
                        b's' => space(),
                        b'S' => !space(),
                        e if escapable(e) => {
                            set |= self.maybe_range(e)?;
                            first = false;
                            continue;
                        }
                        _ => return None,
                    };
                    if self.peek() == Some(b'-') && self.peek2() != Some(b']') {
                        return None;
                    }
                    set |= item;
                }
                c if c.is_ascii() => set |= self.maybe_range(c)?,
                _ => return None,
            }
            first = false;
        }
        if self.ignore_case {
            set = fold(set);
        }
        Some(if negated { !set } else { set })
    }

    /// `lo` alone, or the range `lo-hi` when a `-` and an end follow.
    fn maybe_range(&mut self, lo: u8) -> Option<Set> {
        if self.peek() != Some(b'-') || self.peek2() == Some(b']') {
            return Some(byte(lo));
        }
        self.at += 1;
        let hi = match self.bump()? {
            b'\\' => self.bump().filter(|&e| escapable(e))?,
            b'[' | b']' | b'-' => return None,
            c if c.is_ascii() => c,
            _ => return None,
        };
        (lo <= hi).then(|| range(lo, hi))
    }
}

/// Characters that stand for themselves when escaped: ASCII punctuation
/// but `<` and `>`, which are word-boundary assertions.
fn escapable(c: u8) -> bool {
    c.is_ascii_punctuation() && c != b'<' && c != b'>'
}

#[derive(Debug, Clone)]
enum NState {
    Set(Set, usize),
    Eps(Vec<usize>),
    Match,
}

/// A Thompson NFA, compiled backwards from the match state.
struct Nfa {
    states: Vec<NState>,
}

impl Nfa {
    fn push(&mut self, s: NState) -> Option<usize> {
        if self.states.len() >= MAX_NFA_STATES {
            return None;
        }
        self.states.push(s);
        Some(self.states.len() - 1)
    }

    /// The start of `node`, which continues to `next`.
    fn compile(&mut self, node: &Node, next: usize) -> Option<usize> {
        match node {
            Node::Empty => Some(next),
            Node::Set(s) => self.push(NState::Set(*s, next)),
            Node::Concat(v) => v.iter().rev().try_fold(next, |n, x| self.compile(x, n)),
            Node::Alt(v) => {
                let starts = v
                    .iter()
                    .map(|x| self.compile(x, next))
                    .collect::<Option<Vec<_>>>()?;
                self.push(NState::Eps(starts))
            }
            Node::Repeat { node, min, max } => {
                let mut cur = match max {
                    None => {
                        let lp = self.push(NState::Eps(Vec::new()))?;
                        let body = self.compile(node, lp)?;
                        self.states[lp] = NState::Eps(vec![body, next]);
                        lp
                    }
                    Some(max) => {
                        let mut cur = next;
                        for _ in *min..*max {
                            let body = self.compile(node, cur)?;
                            cur = self.push(NState::Eps(vec![body, next]))?;
                        }
                        cur
                    }
                };
                for _ in 0..*min {
                    cur = self.compile(node, cur)?;
                }
                Some(cur)
            }
        }
    }

    /// The `Set` and `Match` states reachable from `from` without reading.
    fn closure(&self, from: impl IntoIterator<Item = usize>) -> Vec<usize> {
        let mut seen = vec![false; self.states.len()];
        let mut stack: Vec<usize> = from.into_iter().collect();
        let mut out = Vec::new();
        while let Some(s) = stack.pop() {
            if std::mem::replace(&mut seen[s], true) {
                continue;
            }
            match &self.states[s] {
                NState::Eps(next) => stack.extend(next.iter().copied()),
                NState::Set(..) | NState::Match => out.push(s),
            }
        }
        out.sort_unstable();
        out
    }
}

/// A whole-value matcher for ASCII values, built from a regex in the
/// subset the module docs describe.
#[derive(Clone, PartialEq, Eq)]
pub struct AsciiDfa {
    /// The shortest and longest value that can match.
    min_len: u32,
    max_len: u32,
    /// Bytes every match starts with, at the front of `data`.
    prefix_len: u32,
    /// The state after `prefix`.
    start: u8,
    /// States at or above this one accept.
    first_accept: u8,
    classes: u8,
    /// `prefix`, then the class of each byte below 0x80, then for each
    /// state one row of `classes` next states. State 0 is dead.
    data: Box<[u8]>,
}

impl std::fmt::Debug for AsciiDfa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsciiDfa")
            .field("states", &self.states())
            .field("classes", &self.classes)
            .field("prefix_len", &self.prefix_len)
            .field("bytes", &self.data.len())
            .finish()
    }
}

impl AsciiDfa {
    /// Compiles `pattern`, matched against the whole value, or `None` if
    /// it is outside the subset or needs more than [`MAX_STATES`] states.
    /// Call it only for a pattern the regex crate accepted.
    pub fn new(pattern: &str, ignore_case: bool) -> Option<Self> {
        let mut parser = Parser {
            p: pattern.as_bytes(),
            at: 0,
            ignore_case,
        };
        let ast = parser.alt(0)?;
        if parser.at != pattern.len() {
            return None;
        }
        let min_len = u32::try_from(ast.min_len()).ok()?;
        let max_len = ast.max_len().map_or(Some(u32::MAX), |m| {
            u32::try_from(m).ok().filter(|&m| m < u32::MAX)
        })?;

        // Byte classes: bytes in the same class are in exactly the same
        // sets, so the DFA cannot tell them apart.
        let mut sets = Vec::new();
        ast.sets(&mut sets);
        sets.sort_unstable();
        sets.dedup();
        let mut class_of = [0u8; 128];
        let mut reps: Vec<u8> = Vec::new();
        let mut signatures: Vec<Vec<bool>> = Vec::new();
        for b in 0..128u8 {
            let sig: Vec<bool> = sets.iter().map(|s| s & byte(b) != 0).collect();
            let class = match signatures.iter().position(|x| *x == sig) {
                Some(c) => c,
                None => {
                    signatures.push(sig);
                    reps.push(b);
                    signatures.len() - 1
                }
            };
            class_of[usize::from(b)] = u8::try_from(class).expect("at most 128 classes");
        }
        let classes = reps.len();

        let mut nfa = Nfa {
            states: vec![NState::Match],
        };
        let start = nfa.compile(&ast, 0)?;

        // Subset construction. DFA state 0 is the dead (empty) set.
        let mut ids: std::collections::HashMap<Vec<usize>, usize> =
            std::collections::HashMap::from([(Vec::new(), 0)]);
        let mut subsets: Vec<Vec<usize>> = vec![Vec::new()];
        let mut table: Vec<usize> = vec![0; classes];
        let first = nfa.closure([start]);
        ids.insert(first.clone(), 1);
        subsets.push(first);
        let mut todo = 1;
        while todo < subsets.len() {
            let subset = subsets[todo].clone();
            for &rep in &reps {
                let next = nfa.closure(subset.iter().filter_map(|&s| match nfa.states[s] {
                    NState::Set(set, n) if set & byte(rep) != 0 => Some(n),
                    _ => None,
                }));
                let id = match ids.get(&next) {
                    Some(&id) => id,
                    None => {
                        if subsets.len() == MAX_STATES {
                            return None;
                        }
                        ids.insert(next.clone(), subsets.len());
                        subsets.push(next);
                        subsets.len() - 1
                    }
                };
                table.push(id);
            }
            todo += 1;
        }

        // Renumber so the accepting states come last.
        let accepts = |s: &Vec<usize>| s.contains(&0);
        let mut order: Vec<usize> = (0..subsets.len()).collect();
        order.sort_by_key(|&s| (accepts(&subsets[s]), s));
        let mut new_id = vec![0u8; subsets.len()];
        for (new, &old) in order.iter().enumerate() {
            new_id[old] = u8::try_from(new).expect("at most MAX_STATES states");
        }
        let first_accept = order
            .iter()
            .position(|&s| accepts(&subsets[s]))
            .unwrap_or(order.len());
        let mut rows = Vec::with_capacity(table.len());
        for &old in &order {
            rows.extend(
                table[old * classes..(old + 1) * classes]
                    .iter()
                    .map(|&n| new_id[n]),
            );
        }

        // The literal prefix: from the start, while one byte alone leads
        // anywhere but the dead state and the state does not accept.
        let mut state = new_id[1];
        let mut prefix = Vec::new();
        let first_accept = u8::try_from(first_accept).expect("at most MAX_STATES states");
        // A cycle of forced bytes that never accepts would go on forever.
        while state < first_accept && prefix.len() < subsets.len() {
            let row = &rows[usize::from(state) * classes..][..classes];
            let mut live = row.iter().enumerate().filter(|&(_, &n)| n != 0);
            let (Some((class, &next)), None) = (live.next(), live.next()) else {
                break;
            };
            let mut members =
                (0..128u8).filter(|&b| usize::from(class_of[usize::from(b)]) == class);
            let (Some(b), None) = (members.next(), members.next()) else {
                break;
            };
            prefix.push(b);
            state = next;
        }

        let mut data = prefix;
        let prefix_len = u32::try_from(data.len()).ok()?;
        data.extend_from_slice(&class_of);
        data.extend_from_slice(&rows);
        Some(Self {
            min_len,
            max_len,
            prefix_len,
            start: state,
            first_accept,
            classes: u8::try_from(classes).ok()?,
            data: data.into(),
        })
    }

    /// The number of states, the dead state included.
    pub fn states(&self) -> usize {
        (self.data.len() - self.prefix_len as usize - 128) / usize::from(self.classes)
    }

    /// The bytes every match starts with.
    #[cfg(test)]
    pub fn prefix(&self) -> &[u8] {
        &self.data[..self.prefix_len as usize]
    }

    /// The bytes this DFA keeps, beside its fixed fields.
    #[cfg(test)]
    pub fn heap_bytes(&self) -> usize {
        self.data.len()
    }

    /// Whether the whole of `value` matches. `value` must be ASCII.
    #[inline]
    pub fn matches(&self, value: &[u8]) -> bool {
        debug_assert!(value.is_ascii());
        let len = value.len();
        if len < self.min_len as usize || len > self.max_len as usize {
            return false;
        }
        let (prefix, rest) = self.data.split_at(self.prefix_len as usize);
        let Some(tail) = value.strip_prefix(prefix) else {
            return false;
        };
        let (class_of, rows) = rest.split_at(128);
        let classes = usize::from(self.classes);
        let mut state = self.start;
        for &b in tail {
            let class = usize::from(class_of[usize::from(b & 0x7f)]);
            state = rows[usize::from(state) * classes + class];
            if state == 0 {
                return false;
            }
        }
        state >= self.first_accept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use regex::bytes::RegexBuilder;

    fn reference(pattern: &str, ignore_case: bool) -> regex::bytes::Regex {
        RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
            .case_insensitive(ignore_case)
            .build()
            .unwrap()
    }

    #[test]
    fn route_shapes_compile_small() {
        let cases = [
            (
                r"/r1/v[0-9]+/items/[0-9]+",
                "/r1/v",
                "/r1/v2/items/77",
                "/r1/v2/items/",
            ),
            (
                r"/r1/users/[a-z0-9-]{1,32}/orders",
                "/r1/users/",
                "/r1/users/user-12/orders",
                "/r1/users//orders",
            ),
            (
                r"/r1/assets/.+\.css",
                "/r1/assets/",
                "/r1/assets/a/b.css",
                "/r1/assets/.css",
            ),
            (r"^/api/(v1|v2)/x$", "/api/v", "/api/v2/x", "/api/v3/x"),
        ];
        for (pattern, prefix, yes, no) in cases {
            let dfa = AsciiDfa::new(pattern, false).unwrap_or_else(|| panic!("{pattern}"));
            assert_eq!(dfa.prefix(), prefix.as_bytes(), "{pattern}");
            assert!(dfa.matches(yes.as_bytes()), "{pattern} {yes}");
            assert!(!dfa.matches(no.as_bytes()), "{pattern} {no}");
            assert!(dfa.heap_bytes() < 2048, "{pattern}: {dfa:?}");
        }
    }

    #[test]
    fn lengths_and_prefix_reject_before_the_table() {
        let dfa = AsciiDfa::new("/a/[0-9]{2,4}", false).unwrap();
        assert_eq!((dfa.min_len, dfa.max_len), (5, 7));
        assert!(!dfa.matches(b"/a/1"));
        assert!(dfa.matches(b"/a/12"));
        assert!(dfa.matches(b"/a/1234"));
        assert!(!dfa.matches(b"/a/12345"));
        assert!(!dfa.matches(b"/b/12"));
        let star = AsciiDfa::new("x*", false).unwrap();
        assert_eq!((star.min_len, star.max_len), (0, u32::MAX));
        assert!(star.matches(b""));
        let empty = AsciiDfa::new("", false).unwrap();
        assert!(empty.matches(b""));
        assert!(!empty.matches(b"a"));
        let nothing = AsciiDfa::new("()*", false).unwrap();
        assert_eq!(nothing.max_len, 0);
    }

    #[test]
    fn ignore_case_folds_ascii_letters() {
        let dfa = AsciiDfa::new("/Static/[a-c]+", true).unwrap();
        assert_eq!(dfa.prefix(), b"/");
        assert!(dfa.matches(b"/sTATIC/AbC"));
        assert!(!dfa.matches(b"/static/d"));
        let neg = AsciiDfa::new("[^k]", true).unwrap();
        assert!(!neg.matches(b"K"));
        assert!(neg.matches(b"j"));
    }

    #[test]
    fn outside_the_subset_is_refused() {
        let refused = [
            "(?i)a",
            "a(?-u:.)",
            r"\bword",
            r"\Aa",
            r"a\z",
            r"\x41",
            r"\n",
            r"\p{L}",
            "é",
            "[é]",
            "[[:alpha:]]",
            "[a[b]]",
            "[a&&b]",
            "[a--b]",
            "[a~~b]",
            "[]a]",
            "[^]a]",
            "[a-]b]",
            r"[\d-z]",
            "[a-[]",
            "a^",
            "^*",
            "a$b",
            "a**",
            "a{,3}",
            "a{ 2}",
            "a{1001}",
            "{",
            "}",
            "]",
            "(a",
            "a)",
            r"\<x",
            r"x\>",
            "\\",
            "[ab",
            "[z-a]",
            "a{3,2}",
            // 256 states and more.
            "(a|b)*a(a|b)(a|b)(a|b)(a|b)(a|b)(a|b)(a|b)(a|b)",
        ];
        for pattern in refused {
            assert!(AsciiDfa::new(pattern, false).is_none(), "{pattern:?}");
        }
    }

    #[test]
    fn debug_shows_the_size() {
        let dfa = AsciiDfa::new("/a[0-9]", false).unwrap();
        let text = format!("{dfa:?}");
        assert!(text.contains("states: 5"), "{text}");
        // Dead, before `/`, before `a`, before the digit, and accepting.
        assert_eq!(dfa.states(), 5);
    }

    /// Pieces that cover every construct of the subset, plus a few the
    /// subset refuses, so random patterns land on both sides.
    const PIECES: &[&str] = &[
        "/", "a", "b", "A", "1", "-", ".", r"\.", r"\-", r"\/", "[ab]", "[^a]", "[a-c1]", "[-a]",
        "[a-]", r"[\d.]", r"[^\w]", r"\d", r"\D", r"\w", r"\W", r"\s", r"\S", "b?", "a*", "1+",
        "a{2}", "a{1,3}", "b{2,}", "a*?", "(a|b)", "(?:ab|)", "(a)+", "/a|/b", "^", "$", "(?i)a",
        r"\b", "é", " ", "\n", "[ \t]",
    ];

    /// Every pattern of one or two pieces, on every value of up to three
    /// bytes from a small alphabet: the DFA builds for most and agrees
    /// with the regex crate on all of them.
    #[test]
    fn agrees_on_every_pair_of_pieces() {
        let alphabet = b"/aA1-. \n_";
        let mut values: Vec<Vec<u8>> = vec![Vec::new()];
        for len in 1..=3 {
            let mut more = Vec::new();
            for v in values.iter().filter(|v| v.len() == len - 1) {
                for &b in alphabet {
                    let mut w = v.clone();
                    w.push(b);
                    more.push(w);
                }
            }
            values.extend(more);
        }
        let (mut built, mut valid) = (0, 0);
        for a in PIECES {
            for b in PIECES.iter().chain([&""]) {
                let pattern = format!("{a}{b}");
                for ignore_case in [false, true] {
                    let Ok(re) = RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
                        .case_insensitive(ignore_case)
                        .build()
                    else {
                        continue;
                    };
                    valid += 1;
                    let Some(dfa) = AsciiDfa::new(&pattern, ignore_case) else {
                        continue;
                    };
                    built += 1;
                    for v in &values {
                        assert_eq!(
                            dfa.matches(v),
                            re.is_match(v),
                            "{pattern:?} ic={ignore_case} on {v:?}"
                        );
                    }
                }
            }
        }
        assert!(built * 10 >= valid * 8, "{built} of {valid} built");
    }

    fn pattern() -> impl Strategy<Value = String> {
        proptest::collection::vec(0..PIECES.len(), 0..6)
            .prop_map(|parts| parts.iter().map(|&i| PIECES[i]).collect())
    }

    fn text() -> impl Strategy<Value = Vec<u8>> {
        proptest::collection::vec(prop::sample::select(b"/abAB1-. \n\t_xz".to_vec()), 0..8)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2048))]

        /// Wherever the DFA builds, it answers as the regex crate does on
        /// every ASCII value.
        #[test]
        fn agrees_with_the_regex_crate(
            pattern in pattern(),
            ignore_case in any::<bool>(),
            texts in proptest::collection::vec(text(), 1..16),
        ) {
            let Ok(re) = RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
                .case_insensitive(ignore_case)
                .build()
            else {
                return Ok(());
            };
            let Some(dfa) = AsciiDfa::new(&pattern, ignore_case) else {
                return Ok(());
            };
            for t in &texts {
                prop_assert_eq!(dfa.matches(t), re.is_match(t), "{:?} on {:?}", pattern, String::from_utf8_lossy(t));
            }
            // Every printable ASCII byte alone, and after the prefix.
            for b in 0..128u8 {
                let mut v = dfa.prefix().to_vec();
                v.push(b);
                prop_assert_eq!(dfa.matches(&v), re.is_match(&v), "{:?} on {:?}", pattern, v);
                prop_assert_eq!(dfa.matches(&[b]), re.is_match(&[b]), "{:?} on {}", pattern, b);
            }
        }

        /// Most patterns built only from supported pieces compile.
        #[test]
        fn supported_patterns_compile(parts in proptest::collection::vec(0..34usize, 0..5)) {
            let pattern: String = parts.iter().map(|&i| PIECES[i]).collect();
            reference(&pattern, false);
            prop_assert!(AsciiDfa::new(&pattern, false).is_some(), "{:?}", pattern);
        }
    }
}
