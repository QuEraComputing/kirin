use std::fmt;

use kirin_ir::{FinalizeError, Statement};

/// Why a pattern was rejected as a rewrite rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleError {
    /// The rule's name, or `None` if the statement was not a pattern.
    pub rule: Option<String>,
    pub kind: RuleErrorKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleErrorKind {
    /// The pattern stage failed to finalize.
    Finalize(FinalizeError),
    /// The statement is not a `wildcard.pattern`.
    NotAPattern(Statement),
    /// The pattern body does not end in a `wildcard.rewrite`.
    MissingRewrite,
    /// The rewrite's root is not a statement of the pattern body.
    RootNotInBody,
    /// The root is not a statement of the matched language.
    RootNotInLanguage,
    /// A matched statement owns blocks, CFGs, graphs, or successors, which
    /// the matcher does not compare yet.
    MatchedStatementWithBodies { position: usize },
    /// A statement of the language in the pattern body is not the root or
    /// one of its producers, so nothing would match it.
    NotRootProducer { position: usize },
    /// An operand of a matched statement is neither a hole, a rest nor the
    /// result of a matched statement.
    UnsupportedOperand { position: usize },
    /// A matched statement has two `wildcard.rest`s in one operand list,
    /// which leaves open which values each stands for.
    TwoRestsInList { position: usize },
    /// A pattern-body statement that cannot appear there.
    UnexpectedStatement { position: usize },
    /// A `constraint` tests a value no `native_call` computed.
    ConstraintWithoutNativeCall { position: usize },
    /// A `replace` redirects a value that is not a result of a matched
    /// statement.
    ReplaceNotMatched { position: usize },
    /// The `erase` at this position of the rewrite body does not name a
    /// matched statement.
    EraseNotMatched { position: usize },
    /// The statement built at this position of the rewrite body, or one in
    /// its blocks, owns CFGs, graphs, or successors, which the driver cannot
    /// build yet. Blocks it can.
    BuiltStatementWithBodies { position: usize },
    /// The statement built at this position of the rewrite body is a
    /// terminator. The driver inserts it before the root or into the root's
    /// graph, and neither can hold a terminator.
    BuiltTerminator { position: usize },
    /// An operand of the statement built at this position of the rewrite
    /// body, or of one in its blocks, is neither a hole a matched statement
    /// reads, a result of a matched statement, a result of an earlier
    /// statement of the rewrite body or of an enclosing block, nor an
    /// argument of an enclosing block. A hole no matched statement reads is
    /// never bound.
    UnboundOperand { position: usize },
    /// A block of the statement built at this position of the rewrite body
    /// holds a wildcard statement, such as a hole, an action or a walk
    /// terminator. A built block holds only statements of the language.
    WildcardInBlock { position: usize },
    /// A block of the statement built at this position of the rewrite body
    /// does not end in a terminator.
    BlockWithoutTerminator { position: usize },
    /// A block of the statement built at this position of the rewrite body
    /// has a terminator before its last statement.
    TerminatorInBlock { position: usize },
    /// A rewrite-body statement that cannot appear there.
    UnexpectedAction { position: usize },
    /// A `native_call` in the pattern body named this has no check function
    /// attached.
    UnknownCheck(String),
    /// A `native_call` in the rewrite body named this has no action function
    /// attached.
    UnknownAction(String),
    /// A `native_call` in the pattern body named this has two check
    /// functions attached, e.g. by two `check_at`s for its statement.
    TwoChecks(String),
    /// A `native_call` in the rewrite body named this has two action
    /// functions attached.
    TwoActions(String),
    /// The rewrite body ends in a terminator that is not a walk result.
    UnexpectedTerminator,
    /// A native rule was added with declared root kinds, but the list is
    /// empty. A rule tried at every statement is added without kinds.
    NoRootKinds,
    /// The rewrite body's `walk_result` reads a value no `native_call` of
    /// the rewrite body computed.
    WalkResultWithoutNativeCall,
}

impl RuleError {
    pub(crate) fn new(rule: &str, kind: RuleErrorKind) -> Self {
        Self {
            rule: Some(rule.to_string()),
            kind,
        }
    }
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(rule) = &self.rule {
            write!(f, "rule `{rule}`: ")?;
        }
        match &self.kind {
            RuleErrorKind::Finalize(error) => {
                write!(f, "the pattern stage did not finalize: {error:?}")
            }
            RuleErrorKind::NotAPattern(stmt) => write!(f, "{stmt:?} is not a `wildcard.pattern`"),
            RuleErrorKind::MissingRewrite => {
                write!(f, "the pattern body does not end in a `rewrite`")
            }
            RuleErrorKind::RootNotInBody => {
                write!(f, "the root is not a statement of the pattern body")
            }
            RuleErrorKind::RootNotInLanguage => {
                write!(f, "the root is not a statement of the matched language")
            }
            RuleErrorKind::MatchedStatementWithBodies { position } => write!(
                f,
                "the matched statement at position {position} owns bodies or successors, which cannot be matched yet"
            ),
            RuleErrorKind::NotRootProducer { position } => write!(
                f,
                "the statement at position {position} is neither the root nor one of its producers"
            ),
            RuleErrorKind::UnsupportedOperand { position } => write!(
                f,
                "an operand of the statement at position {position} is neither a hole, a rest nor a matched result"
            ),
            RuleErrorKind::TwoRestsInList { position } => write!(
                f,
                "an operand list of the statement at position {position} has two rests"
            ),
            RuleErrorKind::UnexpectedStatement { position } => {
                write!(
                    f,
                    "the statement at position {position} cannot appear in a pattern body"
                )
            }
            RuleErrorKind::ConstraintWithoutNativeCall { position } => write!(
                f,
                "the constraint at position {position} does not test a `native_call` result"
            ),
            RuleErrorKind::ReplaceNotMatched { position } => write!(
                f,
                "the replace at position {position} of the rewrite body redirects a value the match does not define"
            ),
            RuleErrorKind::EraseNotMatched { position } => write!(
                f,
                "the `erase` at position {position} of the rewrite body does not name a matched statement"
            ),
            RuleErrorKind::BuiltStatementWithBodies { position } => write!(
                f,
                "the statement built at position {position} of the rewrite body, or one in its blocks, owns CFGs, graphs or successors, which cannot be built yet"
            ),
            RuleErrorKind::BuiltTerminator { position } => write!(
                f,
                "the statement built at position {position} of the rewrite body is a terminator, which the driver cannot insert"
            ),
            RuleErrorKind::UnboundOperand { position } => write!(
                f,
                "an operand of the statement built at position {position} of the rewrite body, or of one in its blocks, is not bound by the match, an earlier statement or an enclosing block"
            ),
            RuleErrorKind::WildcardInBlock { position } => write!(
                f,
                "a block of the statement built at position {position} of the rewrite body holds a wildcard statement"
            ),
            RuleErrorKind::NoRootKinds => write!(
                f,
                "the native rule declares no root kinds; add it without kinds to try it at every statement"
            ),
            RuleErrorKind::BlockWithoutTerminator { position } => write!(
                f,
                "a block of the statement built at position {position} of the rewrite body does not end in a terminator"
            ),
            RuleErrorKind::TerminatorInBlock { position } => write!(
                f,
                "a block of the statement built at position {position} of the rewrite body has a terminator before its end"
            ),
            RuleErrorKind::UnexpectedAction { position } => write!(
                f,
                "the statement at position {position} of the rewrite body cannot appear there"
            ),
            RuleErrorKind::UnknownCheck(name) => {
                write!(f, "a call of `{name}` has no check function attached")
            }
            RuleErrorKind::UnknownAction(name) => {
                write!(f, "a call of `{name}` has no action function attached")
            }
            RuleErrorKind::TwoChecks(name) => {
                write!(f, "a call of `{name}` has two check functions attached")
            }
            RuleErrorKind::TwoActions(name) => {
                write!(f, "a call of `{name}` has two action functions attached")
            }
            RuleErrorKind::UnexpectedTerminator => write!(
                f,
                "the rewrite body ends in a terminator that is not `advance`, `skip`, `interrupt` or `walk_result`"
            ),
            RuleErrorKind::WalkResultWithoutNativeCall => write!(
                f,
                "the `walk_result` does not read a value a `native_call` of the rewrite body computed"
            ),
        }
    }
}

impl std::error::Error for RuleError {}
