//! Stage-dispatched program parser for textual function declarations.
//!
//! This module parses a sequence of `stage` and `specialize` declarations into
//! a [`Program`](kirin_ir::Program). A `stage @A mod @name { ... }`
//! declaration places a module in stage `A`; its members are parsed and
//! emitted in pass 1 with the stage's dialect, and the module is created only
//! once the whole parse has succeeded. Each declaration starts with a symbolic
//! stage (for example `@A`), and the concrete dialect parser is chosen at
//! runtime by dispatching on that stage's actual `StageInfo<L>` variant.
//!
//! ## Implementation idea
//!
//! Parsing is intentionally split into **two passes**:
//!
//! 1. **Pass 1 (headers + indexing)**
//!    - parse one declaration at a time using `dispatch_stage_mut`;
//!    - materialize/validate `stage` declarations immediately;
//!    - collect `(stage, function) -> staged_function` mappings;
//!    - record offsets of `specialize` declarations for pass 2.
//!
//! 2. **Pass 2 (specialization definitions)**
//!    - re-parse only the previously recorded `specialize` declarations;
//!    - resolve the target staged function from the pass-1 lookup;
//!    - emit specialization definitions into the resolved stage dialect.
//!
//! This separation guarantees that specialization emission sees a complete
//! staged-function header set, which keeps behavior deterministic even when
//! declarations are interleaved across stages.
//!
//! ## Why stage dispatch is central
//!
//! A program can contain different dialects per stage (for example stage `A`
//! with `FunctionDefinition`, stage `B` with `LowerDefinition`). The parser does not guess
//! which dialect to use from text alone. Instead it:
//!
//! - resolves/creates the stage symbol first (`@A`, `@B`, ...);
//! - uses generic stage dispatch to select the matching `L`;
//! - runs `parse_one_declaration::<L>` and emit logic under that `L`.
//!
//! If a stage exists but its dialect is not in `S::Languages`, dispatch returns
//! a dialect-miss error.
//!
//! ## Illustrative examples
//!
//! Same-stage header + definition:
//!
//! ```text
//! stage @A fn @foo(()) -> ();
//! specialize @A fn @foo(()) -> () cfg { ^0() {} }
//! ```
//!
//! - Pass 1 creates/finds function `@foo` and staged function `(A, foo)`.
//! - Pass 2 emits the specialize body into stage `A`.
//!
//! Mixed-stage dialect dispatch:
//!
//! ```text
//! stage @A fn @foo(()) -> ();
//! specialize @A fn @foo(()) -> () cfg { ^0() {} }
//! stage @B fn @bar(i32) -> i32;
//! specialize @B fn @bar(i32) -> i32 cfg { ^0() {} }
//! ```
//!
//! - declarations for `@A` are parsed with stage `A`'s dialect;
//! - declarations for `@B` are parsed with stage `B`'s dialect.
//!
//! Missing header before specialize:
//!
//! ```text
//! specialize @A fn @missing(()) -> () cfg { ^0() {} }
//! ```
//!
//! - pass 2 cannot find `(A, missing)` in the staged lookup;
//! - returns `MissingStageDeclaration`.
//!
//! ## Data flow summary
//!
//! - `staged_lookup`: stable key map for staged-function resolution across passes.
//! - `function_lookup`: name-to-function cache to avoid repeated arena scans.
//! - `pending_specializations`: source offsets to re-dispatch specialize bodies.
//! - `ParseState`: deduplicated set of touched abstract functions returned to caller.
//!
use std::collections::HashSet;

use rustc_hash::FxHashMap;

use chumsky::span::SimpleSpan;
use kirin_ir::{
    CompileStage, Dialect, Function, GetInfo, GlobalSymbol, Id, Program, Signature, StageInfo,
    StageMeta, StageStatus, StagedFunction, Statement,
};
use kirin_lexer::Token;
use strsim::levenshtein;

use crate::{EmitContext, HasParser, ParseEmit, PendingModule};

use super::dispatch::ParseDispatch;
use super::error::{DiagnosticError, FunctionParseError, FunctionParseErrorKind};
use super::syntax::{Declaration, Header, RichError, parse_one_declaration, tokenize};
use crate::ast::SymbolName;

/// Parse function text into a program using stage-driven dialect dispatch.
///
/// Inside a module, `specialize fn @f(...) ...` registers the emitted member
/// as the definition.
pub trait ParseProgramText {
    fn parse(&mut self, src: &str) -> Result<Vec<Function>, FunctionParseError>;
}

// ---------------------------------------------------------------------------
// Internal types used by both the program impl and the concrete helpers.
// Made pub(crate) so the dispatch module and derive-generated code can see them.
// ---------------------------------------------------------------------------

/// Composite key for staged-function lookup: `(stage, function)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StagedKey {
    /// The compile stage this function belongs to.
    pub stage: CompileStage,
    /// The abstract function handle.
    pub function: Function,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeclKeyword {
    Stage,
    Specialize,
}

#[derive(Debug, Clone)]
struct DeclarationHead<'src> {
    keyword: DeclKeyword,
    stage: SymbolName<'src>,
    function: SymbolName<'src>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FirstPassOutcome {
    pub(super) keyword: DeclKeyword,
    pub(super) next_index: usize,
}

/// Result of a first-pass dispatch for a single declaration.
///
/// Returned by [`first_pass_concrete`] and consumed by the program parsing loop.
#[derive(Clone, Copy, Debug)]
pub struct FirstPassDispatchResult {
    pub(super) outcome: FirstPassOutcome,
    pub(super) link: Option<(Function, StagedFunction)>,
}

/// Shared mutable state threaded through both parse passes.
///
/// This type is opaque to external callers; it is only constructed inside the
/// program parsing loop and passed through context structs.
pub struct ParseState {
    touched_functions: Vec<Function>,
    touched_function_set: HashSet<Function>,
}

impl ParseState {
    fn new() -> Self {
        Self {
            touched_functions: Vec::new(),
            touched_function_set: HashSet::new(),
        }
    }

    /// Record a function as touched during parsing.
    pub fn record(&mut self, function: Function) {
        if self.touched_function_set.insert(function) {
            self.touched_functions.push(function);
        }
    }
}

// ---------------------------------------------------------------------------
// Context types for concrete dispatch helpers
// ---------------------------------------------------------------------------

/// Bundled state for first-pass dispatch. Created by the program impl and
/// passed to [`ParseDispatch::dispatch_first_pass`] or [`first_pass_concrete`].
pub struct FirstPassCtx<'t> {
    pub tokens: &'t [(Token<'t>, SimpleSpan)],
    pub start_index: usize,
    pub function: Option<Function>,
    pub function_symbol: Option<GlobalSymbol>,
    pub staged_lookup: &'t mut FxHashMap<StagedKey, StagedFunction>,
    pub state: &'t mut ParseState,
}

struct PendingSpecialization<'src> {
    start_index: usize,
    stage_id: CompileStage,
    stage: SymbolName<'src>,
    function: SymbolName<'src>,
    // An already emitted module member.
    member: Option<Statement>,
}

/// Bundled state for second-pass dispatch. Created by the program impl and
/// passed to [`ParseDispatch::dispatch_second_pass`] or [`second_pass_concrete`].
pub struct SecondPassCtx<'t> {
    member: Option<Statement>,
    pub tokens: &'t [(Token<'t>, SimpleSpan)],
    pub start_index: usize,
    pub src: &'t str,
    pub function_lookup: &'t mut FxHashMap<String, Function>,
    pub staged_lookup: &'t mut FxHashMap<StagedKey, StagedFunction>,
    pub state: &'t mut ParseState,
    /// The function's GlobalSymbol (for auto-creating staged functions).
    pub function_symbol: GlobalSymbol,
    /// The function name (from parse_declaration_head, always available).
    pub function_name: &'t str,
    /// Link info for the program to connect function ↔ staged function.
    /// Set after second-pass registration.
    pub link: Option<(Function, StagedFunction)>,
}

// ---------------------------------------------------------------------------
// Concrete (monomorphic) helpers — called by ParseDispatch impls
// ---------------------------------------------------------------------------

/// First-pass concrete helper for a single dialect `L`.
///
/// The lifetime `'t` is the lifetime of the token slice, NOT an HRTB — this is
/// called with a concrete lifetime from within the program `parse` method.
pub fn first_pass_concrete<'t, L>(
    stage: &mut StageInfo<L>,
    stage_id: CompileStage,
    ctx: &mut FirstPassCtx<'t>,
) -> Result<FirstPassDispatchResult, FunctionParseError>
where
    L: Dialect + HasParser<'t>,
    L::Type: HasParser<'t, Output = L::Type>,
{
    let (declaration, consumed_span) = parse_one_declaration::<L>(&ctx.tokens[ctx.start_index..])
        .map_err(parse_error_from_chumsky)?;
    let next_index = advance_to_next_declaration(ctx.tokens, ctx.start_index, consumed_span);

    match declaration {
        Declaration::Stage(header) => {
            let function = ctx
                .function
                .expect("stage declaration should have a resolved function");
            let function_symbol = ctx
                .function_symbol
                .expect("stage declaration should have a function symbol");
            let staged_function = apply_stage_declaration::<L>(
                stage,
                stage_id,
                function,
                function_symbol,
                &header,
                ctx.staged_lookup,
                ctx.state,
            )?;
            Ok(FirstPassDispatchResult {
                outcome: FirstPassOutcome {
                    keyword: DeclKeyword::Stage,
                    next_index,
                },
                link: staged_function.map(|staged| (function, staged)),
            })
        }
        Declaration::Specialize { .. } => Ok(FirstPassDispatchResult {
            outcome: FirstPassOutcome {
                keyword: DeclKeyword::Specialize,
                next_index,
            },
            link: None,
        }),
    }
}

/// Second-pass concrete helper for a single dialect `L`.
///
/// Called with a concrete lifetime from within the program `parse` method.
pub fn second_pass_concrete<'t, L>(
    stage: &mut StageInfo<L>,
    stage_id: CompileStage,
    ctx: &mut SecondPassCtx<'t>,
) -> Result<usize, FunctionParseError>
where
    L: Dialect + ParseEmit<L> + HasParser<'t> + kirin_ir::HasSignature<L>,
    L::Type: HasParser<'t, Output = L::Type>,
{
    if let Some(member) = ctx.member {
        let span = ctx.tokens[ctx.start_index].1;
        ctx.link = Some(register_specialization(stage, stage_id, ctx, member, span)?);
        return Ok(ctx.start_index + 1);
    }

    let (declaration, consumed_span) = parse_one_declaration::<L>(&ctx.tokens[ctx.start_index..])
        .map_err(parse_error_from_chumsky)?;
    let next_index = advance_to_next_declaration(ctx.tokens, ctx.start_index, consumed_span);

    let Declaration::Specialize {
        stage: _stage_sym,
        definition_span,
        span,
    } = declaration
    else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(consumed_span),
            "expected specialize declaration",
        ));
    };

    let definition_text = &ctx.src[definition_span.start..definition_span.end];

    let definition = emit_inline_definition(stage, definition_text, span)?;
    ctx.link = Some(register_specialization(
        stage, stage_id, ctx, definition, span,
    )?);
    Ok(next_index)
}

// ---------------------------------------------------------------------------
// Program impl using ParseDispatch
// ---------------------------------------------------------------------------

impl<S> ParseProgramText for Program<S>
where
    S: StageMeta + ParseDispatch,
{
    fn parse(&mut self, src: &str) -> Result<Vec<Function>, FunctionParseError> {
        let tokens = tokenize(src);
        if tokens.is_empty() {
            return Err(FunctionParseError::new(
                FunctionParseErrorKind::InvalidHeader,
                None,
                "expected at least one declaration",
            ));
        }

        let mut staged_lookup = collect_staged_lookup(self);
        let mut function_lookup = collect_function_lookup(self);
        let mut state = ParseState::new();
        // We intentionally defer specialize bodies to pass 2 so forward
        // references like `specialize @A fn @foo ...` before `stage @A fn @foo`
        // are validated against the full header set.
        let mut pending_specializations = Vec::new();
        // Created only after pass 2, so a failed parse leaves no module behind.
        let mut pending_modules: Vec<(CompileStage, PendingModule)> = Vec::new();
        let mut pending_module_names = HashSet::new();

        let mut index = 0;
        while index < tokens.len() {
            if let Some(next) = parse_module_declaration(
                self,
                &tokens,
                src,
                index,
                &mut pending_modules,
                &mut pending_module_names,
                &mut pending_specializations,
            )? {
                index = next;
                continue;
            }
            let head = parse_declaration_head(&tokens, index)?;
            let stage_id = resolve_or_create_stage_symbol(self, &head.stage)?;
            let (function, function_symbol) = if matches!(head.keyword, DeclKeyword::Stage) {
                let function =
                    get_or_create_function_by_name(self, &mut function_lookup, head.function.name);
                (Some(function), Some(fn_symbol(self, function)?))
            } else {
                (None, None)
            };

            let mut ctx = FirstPassCtx {
                tokens: &tokens,
                start_index: index,
                function,
                function_symbol,
                staged_lookup: &mut staged_lookup,
                state: &mut state,
            };

            let status = self.stage_status(stage_id);
            let stage = self.stage_mut(stage_id).ok_or_else(|| {
                stage_missing_error(head.stage.name, status, Some(head.stage.span))
            })?;
            let dispatch = stage
                .dispatch_first_pass(stage_id, &mut ctx)
                .and_then(|opt| {
                    opt.ok_or_else(|| {
                        stage_dialect_mismatch_error(head.stage.name, Some(head.stage.span))
                    })
                })?;

            let outcome = dispatch.outcome;
            if let Some((function, staged_function)) = dispatch.link {
                self.link(function, stage_id, staged_function)
                    .map_err(|e| {
                        FunctionParseError::new(
                            FunctionParseErrorKind::EmitFailed,
                            Some(head.stage.span),
                            format!("link failed: {e}"),
                        )
                    })?;
            }

            if outcome.keyword != head.keyword {
                return Err(FunctionParseError::new(
                    FunctionParseErrorKind::InvalidHeader,
                    Some(head.stage.span),
                    "declaration keyword mismatch while parsing",
                ));
            }
            ensure_forward_progress(
                outcome.next_index,
                index,
                head.stage.span,
                "failed to advance while parsing declaration",
            )?;

            if matches!(outcome.keyword, DeclKeyword::Specialize) {
                pending_specializations.push(PendingSpecialization {
                    start_index: index,
                    stage_id,
                    stage: head.stage,
                    function: head.function,
                    member: None,
                });
            }

            index = outcome.next_index;
        }

        for pending in pending_specializations {
            let stage_id = pending.stage_id;
            let stage_symbol = pending.stage;
            // Pre-create the abstract function (needed for auto-create staged fn path)
            let function =
                get_or_create_function_by_name(self, &mut function_lookup, pending.function.name);
            let function_symbol = fn_symbol(self, function)?;

            let mut ctx = SecondPassCtx {
                tokens: &tokens,
                start_index: pending.start_index,
                src,
                function_lookup: &mut function_lookup,
                staged_lookup: &mut staged_lookup,
                state: &mut state,
                function_symbol,
                function_name: pending.function.name,
                member: pending.member,
                link: None,
            };
            let status = self.stage_status(stage_id);
            let stage = self.stage_mut(stage_id).ok_or_else(|| {
                stage_missing_error(stage_symbol.name, status, Some(stage_symbol.span))
            })?;
            let next_index = stage
                .dispatch_second_pass(stage_id, &mut ctx)
                .and_then(|opt| {
                    opt.ok_or_else(|| {
                        stage_dialect_mismatch_error(stage_symbol.name, Some(stage_symbol.span))
                    })
                })?;
            // Link the function ↔ staged function if created in this pass
            if let Some((function, staged_function)) = ctx.link {
                self.link(function, stage_id, staged_function)
                    .map_err(|e| {
                        FunctionParseError::new(
                            FunctionParseErrorKind::EmitFailed,
                            Some(stage_symbol.span),
                            format!("link failed: {e}"),
                        )
                    })?;
            }

            ensure_forward_progress(
                next_index,
                pending.start_index,
                stage_symbol.span,
                "failed to advance while parsing specialize declaration",
            )?;
        }

        for (stage_id, pending) in pending_modules {
            self.stage_mut(stage_id)
                .expect("a module's stage stays available during parsing")
                .dispatch_attach_module(pending)?;
        }

        Ok(state.touched_functions)
    }
}

// ---------------------------------------------------------------------------
// Internal helpers (unchanged from original)
// ---------------------------------------------------------------------------

/// Parse `stage @A mod [@name] { ... }` at `start_index` into stage `A`
/// and return the token index after the closing brace, or `None` if the
/// tokens there start some other declaration.
fn parse_module_declaration<'src, S>(
    program: &mut Program<S>,
    tokens: &[(Token<'src>, SimpleSpan)],
    src: &'src str,
    start_index: usize,
    pending_modules: &mut Vec<(CompileStage, PendingModule)>,
    pending_module_names: &mut HashSet<(CompileStage, &'src str)>,
    pending_specializations: &mut Vec<PendingSpecialization<'src>>,
) -> Result<Option<usize>, FunctionParseError>
where
    S: StageMeta + ParseDispatch,
{
    let [
        (Token::Identifier("stage"), _),
        (Token::Symbol(stage_name), stage_span),
        (Token::Identifier("mod"), mod_span),
        rest @ ..,
    ] = &tokens[start_index..]
    else {
        return Ok(None);
    };
    // Only the extent is found here; the module parser checks the body.
    // `mod [@name]` must be followed directly by `{`, so a malformed header
    // is reported here rather than at a later declaration.
    let (name, body) = match rest {
        [(Token::Symbol(name), span), body @ ..] => (Some((*name, *span)), body),
        _ => (None, rest),
    };
    let header_end = name.map_or(mod_span.end, |(_, span)| span.end);
    let header = SimpleSpan::from(mod_span.start..header_end);
    let header_text = &src[header.start..header.end];
    let Some((Token::LBrace, open_span)) = body.first() else {
        let found = body
            .first()
            .map_or("end of input".to_string(), |(token, _)| {
                format!("`{token}`")
            });
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidModule,
            Some(header),
            format!("expected '{{' after `{header_text}`, found {found}"),
        ));
    };
    // Walk only through the `}` that closes the module's `{`.
    let mut depth = 0usize;
    let close = body
        .iter()
        .position(|(token, _)| {
            match token {
                Token::LBrace => depth += 1,
                Token::RBrace => depth -= 1,
                _ => {}
            }
            depth == 0
        })
        .ok_or_else(|| {
            FunctionParseError::new(
                FunctionParseErrorKind::InvalidModule,
                Some(*open_span),
                format!("unclosed '{{' in `{header_text}`"),
            )
        })?;
    let close_index = start_index + 3 + usize::from(name.is_some()) + close;
    let span = SimpleSpan::from(mod_span.start..tokens[close_index].1.end);

    let stage_symbol = SymbolName {
        name: stage_name,
        span: *stage_span,
    };
    let stage_id = resolve_or_create_stage_symbol(program, &stage_symbol)?;
    if let Some((name, span)) = name
        && !pending_module_names.insert((stage_id, name))
    {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidModule,
            Some(span),
            format!("duplicate module @{name}"),
        ));
    }
    let status = program.stage_status(stage_id);
    let stage = program
        .stage_mut(stage_id)
        .ok_or_else(|| stage_missing_error(stage_name, status, Some(*stage_span)))?;
    let shift =
        |inner: SimpleSpan| SimpleSpan::from(inner.start + span.start..inner.end + span.start);
    let pending = stage
        .dispatch_module(&src[span.start..span.end])
        .map_err(|error| match error {
            crate::ChumskyError::Parse(errors) => FunctionParseError::new(
                FunctionParseErrorKind::InvalidModule,
                errors.first().map(|error| shift(error.span)),
                errors
                    .iter()
                    .map(|error| error.message.clone())
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            crate::ChumskyError::Emit(error) => FunctionParseError::new(
                FunctionParseErrorKind::EmitFailed,
                Some(span),
                error.to_string(),
            ),
        })?
        .ok_or_else(|| stage_dialect_mismatch_error(stage_name, Some(*stage_span)))?;
    for &(statement, name) in &pending.bindings {
        let name = shift(name);
        let token_index = tokens.partition_point(|(_, token)| token.start < name.start);
        // The lexer removes the @ and any quotes, just as for a free declaration.
        let Some((Token::Symbol(function_name), _)) = tokens.get(token_index) else {
            return Err(FunctionParseError::new(
                FunctionParseErrorKind::InvalidModule,
                Some(name),
                "expected a function symbol in module specialization",
            ));
        };
        pending_specializations.push(PendingSpecialization {
            start_index: token_index,
            stage_id,
            stage: stage_symbol.clone(),
            function: SymbolName {
                name: function_name,
                span: name,
            },
            member: Some(statement),
        });
    }
    pending_modules.push((stage_id, pending));
    Ok(Some(close_index + 1))
}

fn parse_declaration_head<'src>(
    tokens: &[(Token<'src>, SimpleSpan)],
    start_index: usize,
) -> Result<DeclarationHead<'src>, FunctionParseError> {
    let Some((keyword, keyword_span)) = tokens.get(start_index) else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            None,
            "expected declaration",
        ));
    };

    let keyword = match keyword {
        Token::Identifier("stage") => DeclKeyword::Stage,
        Token::Identifier("specialize") => DeclKeyword::Specialize,
        _ => {
            return Err(FunctionParseError::new(
                FunctionParseErrorKind::InvalidHeader,
                Some(*keyword_span),
                "expected declaration starting with 'stage' or 'specialize'",
            ));
        }
    };

    let Some((stage_symbol, stage_span)) = tokens.get(start_index + 1) else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(*keyword_span),
            "expected stage symbol after declaration keyword",
        ));
    };

    let Token::Symbol(stage_name) = stage_symbol else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(*stage_span),
            "stage names must use global-symbol syntax (e.g., @A)",
        ));
    };

    let Some((fn_keyword, fn_span)) = tokens.get(start_index + 2) else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(*stage_span),
            "expected 'fn' after stage symbol",
        ));
    };
    let Token::Identifier("fn") = fn_keyword else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(*fn_span),
            "expected 'fn' before function symbol",
        ));
    };

    let Some((function_symbol, function_span)) = tokens.get(start_index + 3) else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(*fn_span),
            "expected function symbol after 'fn'",
        ));
    };
    let Token::Symbol(function_name) = function_symbol else {
        return Err(FunctionParseError::new(
            FunctionParseErrorKind::InvalidHeader,
            Some(*function_span),
            "function names must use global-symbol syntax (e.g., @foo)",
        ));
    };

    Ok(DeclarationHead {
        keyword,
        stage: SymbolName {
            name: stage_name,
            span: *stage_span,
        },
        function: SymbolName {
            name: function_name,
            span: *function_span,
        },
    })
}

fn advance_to_next_declaration<'src>(
    tokens: &[(Token<'src>, SimpleSpan)],
    start_index: usize,
    consumed_span: SimpleSpan,
) -> usize {
    let mut index = start_index;
    while index < tokens.len() && tokens[index].1.start < consumed_span.end {
        index += 1;
    }
    if index == start_index {
        return start_index.saturating_add(1);
    }
    index
}

fn apply_stage_declaration<'src, L>(
    stage: &mut StageInfo<L>,
    stage_id: CompileStage,
    function: Function,
    function_symbol: GlobalSymbol,
    header: &Header<'src, L::Type>,
    staged_lookup: &mut FxHashMap<StagedKey, StagedFunction>,
    state: &mut ParseState,
) -> Result<Option<StagedFunction>, FunctionParseError>
where
    L: Dialect,
{
    state.record(function);

    let key = StagedKey {
        stage: stage_id,
        function,
    };
    if let Some(existing) = staged_lookup.get(&key).copied() {
        ensure_staged_signature_matches::<L>(stage, existing, header)?;
        return Ok(None);
    }

    let staged_function = stage
        .try_with_builder(|builder| {
            builder
                .staged_function()
                .name(function_symbol)
                .signature(header.signature.clone())
                .new()
                .map_err(|err| {
                    FunctionParseError::new(
                        FunctionParseErrorKind::EmitFailed,
                        Some(header.span),
                        err.to_string(),
                    )
                })
        })
        .map_err(|err| FunctionParseError {
            span: err.span.or(Some(header.span)),
            ..err
        })?;
    staged_lookup.insert(key, staged_function);

    Ok(Some(staged_function))
}

fn emit_inline_definition<L: Dialect + ParseEmit<L>>(
    stage: &mut StageInfo<L>,
    definition_text: &str,
    span: SimpleSpan,
) -> Result<Statement, FunctionParseError> {
    stage
        .try_with_builder(|builder| {
            let mut emit_ctx = EmitContext::new(builder);
            emit_ctx.parse_and_emit(definition_text).map_err(|err| {
                let (kind, message) = match &err {
                    crate::ChumskyError::Parse(errs) => (
                        FunctionParseErrorKind::DefinitionParseFailed,
                        errs.iter()
                            .map(|e| e.to_string())
                            .collect::<Vec<_>>()
                            .join("; "),
                    ),
                    crate::ChumskyError::Emit(e) => {
                        (FunctionParseErrorKind::EmitFailed, e.to_string())
                    }
                };
                FunctionParseError::new(kind, Some(span), message)
            })
        })
        // A finalization failure arrives without a span; keep its kind and
        // source.
        .map_err(|err| FunctionParseError {
            span: err.span.or(Some(span)),
            ..err
        })
}

fn register_specialization<L: Dialect + kirin_ir::HasSignature<L>>(
    stage: &mut StageInfo<L>,
    stage_id: CompileStage,
    ctx: &mut SecondPassCtx<'_>,
    definition: Statement,
    span: SimpleSpan,
) -> Result<(Function, StagedFunction), FunctionParseError> {
    let signature = definition
        .definition(stage)
        .signature()
        .cloned()
        .ok_or_else(|| {
            FunctionParseError::new(
                FunctionParseErrorKind::MissingSignature,
                Some(span),
                format!(
                    "definition of function '@{}' declares no signature: its statement type needs a `Signature` field in its format",
                    ctx.function_name
                ),
            )
        })?;
    let function_name = SymbolName {
        name: ctx.function_name,
        span,
    };
    // Resolve or auto-create the staged function
    let (function, staged_function) = resolve_or_create_specialize_target::<L>(
        stage,
        stage_id,
        &function_name,
        ctx.function_symbol,
        &signature,
        span,
        ctx.function_lookup,
        ctx.staged_lookup,
    )?;

    // Construct the specialization
    stage
        .try_with_builder(|builder| {
            builder
                .specialize()
                .staged_func(staged_function)
                .definition(definition)
                .new()
                .map_err(|err| {
                    FunctionParseError::new(
                        FunctionParseErrorKind::EmitFailed,
                        Some(span),
                        err.to_string(),
                    )
                })
        })
        .map_err(|err| FunctionParseError {
            span: err.span.or(Some(span)),
            ..err
        })?;

    ctx.state.record(function);
    Ok((function, staged_function))
}

fn resolve_or_create_specialize_target<L>(
    stage: &mut StageInfo<L>,
    stage_id: CompileStage,
    function_name: &SymbolName<'_>,
    function_symbol: GlobalSymbol,
    signature: &Signature<L::Type>,
    span: SimpleSpan,
    function_lookup: &mut FxHashMap<String, Function>,
    staged_lookup: &mut FxHashMap<StagedKey, StagedFunction>,
) -> Result<(Function, StagedFunction), FunctionParseError>
where
    L: Dialect,
{
    // Look up existing function
    let function = function_lookup
        .get(function_name.name)
        .copied()
        .ok_or_else(|| {
            FunctionParseError::new(
                FunctionParseErrorKind::MissingStageDeclaration,
                Some(span),
                format!(
                    "specialize declaration for function '@{}' has no matching function",
                    function_name.name
                ),
            )
        })?;

    let key = StagedKey {
        stage: stage_id,
        function,
    };

    // Return existing staged function if present
    if let Some(staged_function) = staged_lookup.get(&key).copied() {
        return Ok((function, staged_function));
    }

    // Auto-create staged function from extracted signature.
    // This supports `specialize` without a preceding `stage` declaration.
    let staged_function = stage
        .try_with_builder(|builder| {
            builder
                .staged_function()
                .name(function_symbol)
                .signature(signature.clone())
                .new()
                .map_err(|err| {
                    FunctionParseError::new(
                        FunctionParseErrorKind::EmitFailed,
                        Some(span),
                        format!("failed to auto-create staged function: {}", err),
                    )
                })
        })
        .map_err(|err| FunctionParseError {
            span: err.span.or(Some(span)),
            ..err
        })?;

    staged_lookup.insert(key, staged_function);
    Ok((function, staged_function))
}

fn ensure_forward_progress(
    next_index: usize,
    start_index: usize,
    span: SimpleSpan,
    message: &'static str,
) -> Result<(), FunctionParseError> {
    if next_index > start_index {
        return Ok(());
    }
    Err(FunctionParseError::new(
        FunctionParseErrorKind::InvalidHeader,
        Some(span),
        message,
    ))
}

fn parse_error_from_chumsky(errors: Vec<RichError<'_>>) -> FunctionParseError {
    let diagnostics: Vec<String> = errors.iter().map(ToString::to_string).collect();
    let span = errors.first().map(|error| *error.span());
    let message = diagnostics
        .first()
        .cloned()
        .unwrap_or_else(|| "failed to parse declarations".to_string());
    FunctionParseError::new(FunctionParseErrorKind::InvalidHeader, span, message)
        .with_source(DiagnosticError::new(diagnostics))
}

/// Build a `function-name -> function` lookup from existing program state.
fn collect_function_lookup<S>(program: &Program<S>) -> FxHashMap<String, Function> {
    let mut lookup = FxHashMap::default();
    for info in program.function_arena().iter() {
        let function = Function::from(info.clone().unwrap());
        let Some(symbol) = info.name() else {
            continue;
        };
        let Some(name) = program.resolve(symbol) else {
            continue;
        };
        lookup.insert(name.to_string(), function);
    }
    lookup
}

/// Resolve an abstract function by name, creating it if it does not exist.
fn get_or_create_function_by_name<S>(
    program: &mut Program<S>,
    function_lookup: &mut FxHashMap<String, Function>,
    name: &str,
) -> Function {
    if let Some(existing) = function_lookup.get(name).copied() {
        return existing;
    }
    let function = program
        .function()
        .name(name.to_string())
        .new()
        .expect("failed to create function in program");
    function_lookup.insert(name.to_string(), function);
    function
}

fn fn_symbol<S>(
    program: &Program<S>,
    function: Function,
) -> Result<GlobalSymbol, FunctionParseError> {
    program
        .function_info(function)
        .and_then(|info| info.name())
        .ok_or_else(|| {
            FunctionParseError::new(
                FunctionParseErrorKind::EmitFailed,
                None,
                "stage declarations should always use named functions",
            )
        })
}

/// Build a `(stage, function) -> staged function` lookup from existing program state.
fn collect_staged_lookup<S>(program: &Program<S>) -> FxHashMap<StagedKey, StagedFunction> {
    let mut lookup = FxHashMap::default();
    for info in program.function_arena().iter() {
        let function = Function::from(info.clone().unwrap());
        for (&stage, &staged_function) in info.staged_functions() {
            lookup.insert(StagedKey { stage, function }, staged_function);
        }
    }
    lookup
}

/// Resolve a stage symbol to a stage ID, creating a named stage when missing.
fn resolve_or_create_stage_symbol<'src, S>(
    program: &mut Program<S>,
    stage_symbol: &SymbolName<'src>,
) -> Result<CompileStage, FunctionParseError>
where
    S: StageMeta,
{
    if let Some(stage_id) = find_stage_symbol(program, stage_symbol.name) {
        return Ok(stage_id);
    }

    let stage = S::from_stage_name(stage_symbol.name).map_err(|message| {
        FunctionParseError::new(
            FunctionParseErrorKind::UnknownStage,
            Some(stage_symbol.span),
            stage_creation_error_message::<S>(program, stage_symbol.name, message),
        )
    })?;

    Ok(program
        .add_stage()
        .stage(stage)
        .name(stage_symbol.name.to_string())
        .new())
}

fn stage_creation_error_message<S>(
    program: &Program<S>,
    stage_symbol: &str,
    message: String,
) -> String
where
    S: StageMeta,
{
    let mut output = message;
    let mut candidates = stage_candidates(program);
    for name in S::declared_stage_names() {
        candidates.push((*name).to_string());
    }
    candidates.sort();
    candidates.dedup();

    if let Some(suggestion) = best_stage_suggestion(stage_symbol, &candidates)
        && !output.contains(&suggestion)
    {
        output.push_str(&format!(", did you mean '@{suggestion}'?"));
    }
    output
}

/// Lookup a stage by symbolic name (`@A`) or numeric symbol (`@1`).
fn find_stage_symbol<S>(program: &Program<S>, stage_symbol: &str) -> Option<CompileStage>
where
    S: StageMeta,
{
    if let Some(stage_id) = program.stage_by_name(stage_symbol) {
        return Some(stage_id);
    }

    let raw_id = stage_symbol.parse::<usize>().ok()?;
    program
        .stage_names()
        .map(|(stage_id, _)| stage_id)
        .find(|stage_id| Id::from(*stage_id).raw() == raw_id)
}

fn stage_candidates<S>(program: &Program<S>) -> Vec<String>
where
    S: StageMeta,
{
    let mut names = Vec::new();
    for (stage_id, name) in program.stage_names() {
        match name.and_then(|symbol| program.resolve(symbol).map(str::to_string)) {
            Some(name) => names.push(name),
            None => names.push(Id::from(stage_id).raw().to_string()),
        }
    }
    names.sort();
    names.dedup();
    names
}

fn best_stage_suggestion(stage_symbol: &str, candidates: &[String]) -> Option<String> {
    candidates
        .iter()
        .min_by_key(|c| levenshtein(stage_symbol, c))
        .filter(|c| levenshtein(stage_symbol, c) <= 3)
        .cloned()
}

/// Ensure a repeated `stage` declaration is consistent with existing staged signature.
fn ensure_staged_signature_matches<L>(
    stage: &StageInfo<L>,
    staged_function: StagedFunction,
    header: &Header<'_, L::Type>,
) -> Result<(), FunctionParseError>
where
    L: Dialect,
{
    let staged_info = staged_function.expect_info(stage);
    if staged_info.signature() == &header.signature {
        return Ok(());
    }
    Err(FunctionParseError::new(
        FunctionParseErrorKind::EmitFailed,
        Some(header.span),
        "stage declaration signature does not match existing staged function",
    ))
}

fn stage_dialect_mismatch_error(
    stage_symbol: &str,
    span: Option<SimpleSpan>,
) -> FunctionParseError {
    FunctionParseError::new(
        FunctionParseErrorKind::EmitFailed,
        span,
        format!(
            "stage '@{stage_symbol}' has no registered parser dialect in this compile-stage container"
        ),
    )
}

/// Report a stage lookup that found no usable stage.
fn stage_missing_error(
    stage_symbol: &str,
    status: Option<StageStatus>,
    span: Option<SimpleSpan>,
) -> FunctionParseError {
    let message = match status {
        None | Some(StageStatus::Present) => {
            format!("stage '@{stage_symbol}' does not exist in the program")
        }
        Some(StageStatus::Transferred) => {
            format!("stage '@{stage_symbol}' is on loan to a rewrite pass that never returned it")
        }
        Some(StageStatus::Poisoned) => format!(
            "stage '@{stage_symbol}' was poisoned by a failed rewrite pass and cannot be used"
        ),
    };
    FunctionParseError::new(FunctionParseErrorKind::EmitFailed, span, message)
}
