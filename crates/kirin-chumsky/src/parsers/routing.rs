//! What the head of a statement tells a choice about each alternative.
//!
//! A position counts the tokens of the head's dotted path: `1` is its first
//! identifier, and result names fail no later than there. Identifier `m`
//! sits at `2m + 1`, and the token after it at `2m + 2`.

/// The longest dotted path that routing reads. A statement with a longer
/// path tries its alternatives in declaration order.
pub(crate) const MAX_PATH: usize = 8;

/// The head of a statement: the number of result names and the dotted
/// identifiers that follow them, seen from inside the namespaces entered so
/// far.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct StatementHead<'a> {
    results: usize,
    path: &'a [&'a str],
    scope: Scope,
}

#[derive(Clone, Copy, Debug)]
enum Scope {
    /// The first `n` identifiers spelled the namespace.
    Inside(usize),
    /// The namespace is not there; a keyword fails at this position.
    Outside(usize),
}

/// What an alternative does with a statement head.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// It may parse the statement. If it fails, it fails at `fail` or later.
    Admits { fail: usize, erases: bool },
    /// It cannot parse the statement, and fails at `fail` or earlier.
    Rejects { fail: usize, erases: bool },
}

impl Admission {
    /// Whether a failure may drop the errors recorded before it, as a
    /// failing `try_map` does.
    pub fn erases(self) -> bool {
        match self {
            Self::Admits { erases, .. } | Self::Rejects { erases, .. } => erases,
        }
    }

    /// The admission of an ordered choice: unknown if any alternative is.
    pub fn choice<const N: usize>(alternatives: [Option<Self>; N]) -> Option<Self> {
        let mut erases = false;
        let mut admits: Option<usize> = None;
        let mut rejects = 0;
        for alternative in alternatives {
            let alternative = alternative?;
            erases |= alternative.erases();
            match alternative {
                Self::Admits { fail, .. } => admits = Some(admits.map_or(fail, |f| f.min(fail))),
                Self::Rejects { fail, .. } => rejects = rejects.max(fail),
            }
        }
        Some(match admits {
            Some(fail) => Self::Admits { fail, erases },
            None => Self::Rejects {
                fail: rejects,
                erases,
            },
        })
    }
}

impl<'a> StatementHead<'a> {
    pub(crate) fn new(results: usize, path: &'a [&'a str], namespace: &[&str]) -> Self {
        let head = Self {
            results,
            path,
            scope: Scope::Inside(0),
        };
        namespace.iter().fold(head, |head, part| head.enter(part))
    }

    /// The head as seen by a dialect wrapped under `namespace`.
    pub fn enter(&self, namespace: &str) -> Self {
        let scope = match self.scope {
            Scope::Inside(d) if self.path.get(d) != Some(&namespace) => Scope::Outside(2 * d + 1),
            // A namespace is followed by a dot.
            Scope::Inside(d) if d + 1 >= self.path.len() => Scope::Outside(2 * d + 2),
            Scope::Inside(d) => Scope::Inside(d + 1),
            outside => outside,
        };
        Self { scope, ..*self }
    }

    fn arity(&self, fixed: usize, variadic: bool) -> bool {
        if variadic {
            self.results >= fixed
        } else {
            self.results == fixed
        }
    }

    /// A statement that starts with `keyword` under the namespace, then
    /// optionally `.suffix`, after `fixed` (or, if `variadic`, at least
    /// `fixed`) result names.
    pub fn keyword(
        &self,
        keyword: &str,
        suffix: Option<&str>,
        fixed: usize,
        variadic: bool,
        erases: bool,
    ) -> Admission {
        let rejects = |fail| Admission::Rejects { fail, erases };
        if !self.arity(fixed, variadic) {
            return rejects(1);
        }
        let d = match self.scope {
            Scope::Outside(fail) => return rejects(fail),
            Scope::Inside(d) => d,
        };
        if self.path.get(d) != Some(&keyword) {
            return rejects(2 * d + 1);
        }
        match (suffix, self.path.get(d + 1)) {
            (None, _) => Admission::Admits {
                fail: 2 * d + 2,
                erases,
            },
            (Some(_), None) => rejects(2 * d + 2),
            (Some(suffix), Some(found)) if *found != suffix => rejects(2 * d + 3),
            (Some(_), Some(_)) => Admission::Admits {
                fail: 2 * d + 4,
                erases,
            },
        }
    }

    /// A statement that starts with the dotted identifiers `words`, which no
    /// namespace prefixes, after the given result names. Empty `words` start
    /// with some other token, which an identifier rules out.
    pub fn literal(&self, words: &[&str], fixed: usize, variadic: bool, erases: bool) -> Admission {
        let rejects = |fail| Admission::Rejects { fail, erases };
        if !self.arity(fixed, variadic) || words.is_empty() {
            return rejects(1);
        }
        for (m, word) in words.iter().enumerate() {
            match self.path.get(m) {
                None => return rejects(2 * m),
                Some(found) if found != word => return rejects(2 * m + 1),
                Some(_) => {}
            }
        }
        Admission::Admits {
            fail: 2 * words.len(),
            erases,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_positions_follow_the_namespace() {
        let path = ["arith", "add"];
        let head = StatementHead::new(1, &path, &[]);
        let inner = head.enter("arith");
        assert_eq!(
            inner.keyword("add", None, 1, false, false),
            Admission::Admits {
                fail: 4,
                erases: false
            }
        );
        assert_eq!(
            inner.keyword("sub", None, 1, false, false),
            Admission::Rejects {
                fail: 3,
                erases: false
            }
        );
        assert_eq!(
            head.enter("cf").keyword("add", None, 1, false, true),
            Admission::Rejects {
                fail: 1,
                erases: true
            }
        );
        assert_eq!(
            inner.keyword("add", None, 0, false, false),
            Admission::Rejects {
                fail: 1,
                erases: false
            }
        );
        // A literal ignores the namespace.
        assert!(matches!(
            inner.literal(&["arith"], 1, false, false),
            Admission::Admits { fail: 2, .. }
        ));
    }

    #[test]
    fn suffixes_and_choices() {
        let path = ["ret"];
        let head = StatementHead::new(0, &path, &[]);
        assert_eq!(
            head.keyword("ret", Some("void"), 0, false, false),
            Admission::Rejects {
                fail: 2,
                erases: false
            }
        );
        let choice = Admission::choice([
            Some(head.keyword("ret", None, 0, false, false)),
            Some(head.keyword("br", None, 0, false, true)),
        ]);
        assert_eq!(
            choice,
            Some(Admission::Admits {
                fail: 2,
                erases: true
            })
        );
        assert_eq!(Admission::choice([None, choice]), None);
    }
}
