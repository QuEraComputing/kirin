use kirin_derive_toolkit::misc::to_snake_case;
use proc_macro2::Span;
use syn::{Stmt, Token, ext::IdentExt, punctuated::Punctuated, spanned::Spanned};

use super::{RuleParser, rule_parser::MISSING_REWRITE};
use crate::model::{Arg, Binding, ResultField, StmtId, StmtKind, Unpack, Use, WalkResult};

/// The macro naming a statement in a rule: `match_stmt![..]` matches one before
/// `rewrite!`, and `create![..]` builds one in the body of `rewrite!`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StmtMacro {
    Match,
    Create,
}

impl StmtMacro {
    /// Which statement macro a macro call is, `match_stmt![..]` or
    /// `create![..]`, or `None` for any other macro.
    fn of(call: &syn::Macro) -> Option<Self> {
        if call.path.is_ident("match_stmt") {
            Some(Self::Match)
        } else if call.path.is_ident("create") {
            Some(Self::Create)
        } else {
            None
        }
    }

    /// The macro's name, for error messages.
    fn name(self) -> &'static str {
        match self {
            Self::Match => "match_stmt",
            Self::Create => "create",
        }
    }
}

/// The macros naming a fixed walk result, the tail expression of a
/// `rewrite!` body.
const WALK_MACROS: [&str; 3] = ["advance", "skip", "interrupt"];

impl RuleParser {
    /// Parse a statement of the match: a `let` binding or a constraint call,
    /// returning the statements it adds in order. Rewrite actions are only
    /// allowed as the last statement of the function.
    pub(super) fn parse_statement(&mut self, stmt: &Stmt) -> syn::Result<Vec<StmtId>> {
        match stmt {
            Stmt::Local(local) => Ok(vec![self.parse_local(local, StmtMacro::Match)?]),
            // `syn` parses a macro call with a semicolon as `Stmt::Macro` and
            // one without as an expression.
            Stmt::Macro(syn::StmtMacro { mac, .. })
            | Stmt::Expr(syn::Expr::Macro(syn::ExprMacro { mac, .. }), _) => {
                Err(syn::Error::new_spanned(
                    mac,
                    "only `let` bindings and constraint calls can come before the rewrite in `#[rewrite_rule]` functions",
                ))
            }
            // A call whose result is not bound is a constraint.
            Stmt::Expr(syn::Expr::Call(call), Some(_)) => {
                Ok(self.parse_constraint(call, false, stmt.span())?.to_vec())
            }
            Stmt::Expr(syn::Expr::Try(try_expr), Some(_))
                if matches!(*try_expr.expr, syn::Expr::Call(_)) =>
            {
                let syn::Expr::Call(call) = &*try_expr.expr else {
                    unreachable!("the guard matched a call")
                };
                Ok(self.parse_constraint(call, true, stmt.span())?.to_vec())
            }
            Stmt::Expr(expr, _) => Err(syn::Error::new_spanned(
                expr,
                "only constraint function calls are allowed as expressions in `#[rewrite_rule]` functions",
            )),
            Stmt::Item(_) => Err(syn::Error::new_spanned(
                stmt,
                "items are not allowed in `#[rewrite_rule]` functions",
            )),
        }
    }

    /// Parse a constraint call `is_power_of_two(val);` into two statements.
    /// It becomes: a `NativeCompute` whose one anonymous result says whether
    /// the constraint holds and a `Constraint` which takes that result.
    /// Both, and the result, carry the call's `span`.
    ///
    /// `fallible` if the call ends in `?`, as `is_power_of_two(val)?;`: its
    /// function then returns an `Option<bool>` or a `Result<bool, _>`.
    pub(super) fn parse_constraint(
        &mut self,
        call: &syn::ExprCall,
        fallible: bool,
        span: Span,
    ) -> syn::Result<[StmtId; 2]> {
        let (func, args) = self.parse_native_call(call)?;
        let compute = self.add_statement(
            span,
            StmtKind::NativeCompute {
                func,
                args,
                fallible,
                unpack: Unpack::Whole,
            },
            vec![(None, span)],
        )?;
        let success = self.model().statement(compute).results[0];
        let constraint = self.add_statement(span, StmtKind::Constraint { success }, vec![])?;
        Ok([compute, constraint])
    }

    /// Parse `let pattern = init;`, where `init` is one of:
    /// - a native call, `let v = f(x);`, or with `?`, `let v = f(x)?;`;
    /// - a statement named with the `allowed` macro:
    ///   `let r = match_stmt![Arith::add(x, y)];` before `rewrite!`, or
    ///   `let s = create![Arith::add(x, y)];` in its body.
    pub(super) fn parse_local(
        &mut self,
        local: &syn::Local,
        allowed: StmtMacro,
    ) -> syn::Result<StmtId> {
        let Some(init) = &local.init else {
            return Err(syn::Error::new_spanned(
                &local.pat,
                "all local bindings in `#[rewrite_rule]` functions must have an initializer",
            ));
        };
        if init.diverge.is_some() {
            return Err(syn::Error::new_spanned(
                local,
                "diverging expressions are not allowed in `#[rewrite_rule]` functions",
            ));
        }

        // The initializer is resolved before the pattern binds its names, so
        // `let x = f(x)` uses `x` before binding it.
        let (kind, stmt_name, values) = match init.expr.as_ref() {
            syn::Expr::Call(_) | syn::Expr::Try(_) => {
                let kind = self.parse_native_compute(&init.expr, Self::unpack(&local.pat))?;
                let values = Self::parse_pat(&local.pat)?;
                (kind, None, values)
            }
            syn::Expr::Macro(syn::ExprMacro { mac, .. }) => {
                // Reading the pattern binds no names, so it can come first.
                let (stmt_name, values, result_fields) = Self::parse_statement_pat(&local.pat)?;
                let (path, args) = self.parse_statement_macro(mac, allowed)?;
                let kind = StmtKind::Dialect {
                    path,
                    args,
                    result_fields,
                };
                (kind, stmt_name, values)
            }
            expr => {
                return Err(syn::Error::new_spanned(
                    expr,
                    "only function and macro calls are allowed as initializers in `#[rewrite_rule]` functions",
                ));
            }
        };
        self.add_named_statement(local.span(), kind, stmt_name, values)
    }

    /// The `let` pattern of a `match_stmt![..]` or `create![..]`: `s @ (q, r)`
    /// names the statement `s` and binds its results with `(q, r)` (`s @ ()`
    /// for a statement without results); any other pattern only binds the
    /// results. Also returns how the results fill the statement's result fields
    /// (see [`Self::parse_statement_results`]).
    pub(super) fn parse_statement_pat(
        pat: &syn::Pat,
    ) -> syn::Result<(Option<syn::Ident>, Vec<Binding>, Vec<ResultField>)> {
        if let syn::Pat::Ident(ident) = pat
            && let Some((_, results)) = &ident.subpat
        {
            let name = Self::parse_ident(ident)?;
            let (values, fields) = Self::parse_statement_results(results)?;
            return Ok((Some(name), values, fields));
        }
        let (values, fields) = Self::parse_statement_results(pat)?;
        Ok((None, values, fields))
    }

    /// The results a statement's `let` pattern binds, and the result fields
    /// they fill, in order: `r` or `_` fills one field, `[a, b]` fills a list
    /// field with two values, and a tuple's elements fill fields one after
    /// the other, so `(q, [a, b])` fills a single field, then a list.
    fn parse_statement_results(pat: &syn::Pat) -> syn::Result<(Vec<Binding>, Vec<ResultField>)> {
        match pat {
            syn::Pat::Slice(list) => {
                let mut values = vec![];
                for elem in &list.elems {
                    if matches!(elem, syn::Pat::Slice(_) | syn::Pat::Tuple(_)) {
                        return Err(syn::Error::new_spanned(
                            elem,
                            "a list `[..]` of results holds only names and `_`",
                        ));
                    }
                    values.extend(Self::parse_pat(elem)?);
                }
                let fields = vec![ResultField::List {
                    len: values.len(),
                    span: list.span(),
                }];
                Ok((values, fields))
            }
            syn::Pat::Tuple(tuple) => {
                let mut values = vec![];
                let mut fields = vec![];
                for elem in &tuple.elems {
                    let (elem_values, elem_fields) = Self::parse_statement_results(elem)?;
                    values.extend(elem_values);
                    fields.extend(elem_fields);
                }
                Ok((values, fields))
            }
            _ => {
                let values = Self::parse_pat(pat)?;
                let fields = vec![ResultField::One; values.len()];
                Ok((values, fields))
            }
        }
    }

    /// The values a `let` pattern binds, as `(name, span)` in pattern order. Names are bound later, by [`Self::add_statement`].
    pub(super) fn parse_pat(pat: &syn::Pat) -> syn::Result<Vec<Binding>> {
        let mut values = vec![];
        match pat {
            syn::Pat::Ident(ident) => {
                if let Some((at, _)) = &ident.subpat {
                    return Err(syn::Error::new_spanned(
                        at,
                        "`@` can only name the statement of a `match_stmt![..]`, e.g. `let s @ (q, r) = match_stmt![..]`",
                    ));
                }
                let ident = Self::parse_ident(ident)?;
                let span = ident.span();
                values.push((Some(ident), span));
            }
            syn::Pat::Tuple(tuple) => {
                for elem in tuple.elems.iter() {
                    values.extend(Self::parse_pat(elem)?);
                }
            }
            // TODO: accept type annotations
            syn::Pat::Type(pat_type) => {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    "type annotations are not supported in `#[rewrite_rule]` functions",
                ));
            }
            syn::Pat::Wild(wild) => values.push((None, wild.underscore_token.span)),
            syn::Pat::Slice(list) => {
                return Err(syn::Error::new_spanned(
                    list,
                    "a list `[..]` only binds the results of a `match_stmt![..]` or `create![..]`; take a native function's values apart with a tuple",
                ));
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    pat,
                    "only identifier patterns are allowed in `#[rewrite_rule]` functions",
                ));
            }
        }
        Ok(values)
    }

    /// How the `let` pattern `pat` takes a native call's value apart, with
    /// a leaf for each value [`Self::parse_pat`] returns. Any other pattern
    /// is a leaf, which `parse_pat` rejects.
    pub(super) fn unpack(pat: &syn::Pat) -> Unpack {
        match pat {
            syn::Pat::Tuple(tuple) => Unpack::Tuple(tuple.elems.iter().map(Self::unpack).collect()),
            _ => Unpack::Whole,
        }
    }

    pub(super) fn parse_ident(ident: &syn::PatIdent) -> syn::Result<syn::Ident> {
        if ident.mutability.is_some() {
            return Err(syn::Error::new_spanned(
                ident,
                "mutable identifiers are not allowed in `#[rewrite_rule]` functions",
            ));
        }
        if ident.by_ref.is_some() {
            return Err(syn::Error::new_spanned(
                ident,
                "by-ref identifiers are not allowed in `#[rewrite_rule]` functions",
            ));
        }
        Ok(ident.ident.clone())
    }

    /// Parse a native call `name(args..)` or `name(args..)?` computing
    /// values, which its pattern takes apart as `unpack`.
    pub(super) fn parse_native_compute(
        &mut self,
        expr: &syn::Expr,
        unpack: Unpack,
    ) -> syn::Result<StmtKind> {
        let (call, fallible) = match expr {
            syn::Expr::Call(call) => (call, false),
            syn::Expr::Try(syn::ExprTry { expr, .. }) => match expr.as_ref() {
                syn::Expr::Call(call) => (call, true),
                expr => {
                    return Err(syn::Error::new_spanned(
                        expr,
                        "`?` can only follow a native function call in `#[rewrite_rule]` functions",
                    ));
                }
            },
            expr => {
                return Err(syn::Error::new_spanned(
                    expr,
                    "expected a native function call in `#[rewrite_rule]` functions",
                ));
            }
        };
        let (func, args) = self.parse_native_call(call)?;
        Ok(StmtKind::NativeCompute {
            func,
            args,
            fallible,
            unpack,
        })
    }

    /// Parse a native function call `name(args..)` into the function's path
    /// and its arguments, resolved with [`Self::parse_native_args`]. Any arguments
    /// whose names have not yet been used will generate a new hole.
    ///
    /// Returns the path corresponding the the function's name and a list of
    /// the arguments' uses.
    pub(super) fn parse_native_call(
        &mut self,
        call: &syn::ExprCall,
    ) -> syn::Result<(syn::Path, Vec<Use>)> {
        let syn::Expr::Path(func) = call.func.as_ref() else {
            return Err(syn::Error::new_spanned(
                &call.func,
                "function call must be a path",
            ));
        };
        if let Some(segment) = func.path.segments.iter().find(|s| !s.arguments.is_none()) {
            return Err(syn::Error::new_spanned(
                &segment.arguments,
                "native functions in `#[rewrite_rule]` functions cannot have generic arguments",
            ));
        }
        Ok((func.path.clone(), self.parse_native_args(&call.args)?))
    }

    /// Resolve a native call's arguments with [`Self::parse_use`], in order.
    pub(super) fn parse_native_args<'a>(
        &mut self,
        args: impl IntoIterator<Item = &'a syn::Expr>,
    ) -> syn::Result<Vec<Use>> {
        args.into_iter().map(|arg| self.parse_use(arg)).collect()
    }

    /// Resolve an argument, which must be a plain name, alongside its span
    /// so errors can point to the use. `_` is only allowed as an operand of
    /// `match_stmt![..]`, see [`Self::parse_operand`].
    pub(super) fn parse_use(&mut self, arg: &syn::Expr) -> syn::Result<Use> {
        if let syn::Expr::Infer(infer) = arg {
            return Err(syn::Error::new_spanned(
                infer,
                "`_` can only be an argument of `match_stmt![..]` in `#[rewrite_rule]` functions",
            ));
        }
        let syn::Expr::Path(path) = arg else {
            return Err(syn::Error::new_spanned(
                arg,
                "only identifiers are allowed as arguments in `#[rewrite_rule]` functions",
            ));
        };
        let Some(ident) = path.path.get_ident() else {
            return Err(syn::Error::new_spanned(
                path,
                "only single-segment paths are allowed as arguments in `#[rewrite_rule]` functions",
            ));
        };
        Ok(Use {
            value: self.resolve_value(ident)?,
            span: arg.span(),
        })
    }

    /// Resolve an operand of `match_stmt![..]` or `create![..]` like
    /// [`Self::parse_use`], except that `_` is a fresh anonymous hole.
    /// Matching binds a hole by reading the operand slot it sits in, so only
    /// `match_stmt![..]` gives `_` a value; in `create![..]`, verification
    /// rejects it.
    pub(super) fn parse_operand(&mut self, arg: &syn::Expr) -> syn::Result<Use> {
        if is_rest(arg) {
            return Err(syn::Error::new_spanned(
                arg,
                "`..` can only be an element of a list `[..]`",
            ));
        }
        let syn::Expr::Infer(infer) = arg else {
            return self.parse_use(arg);
        };
        let span = infer.underscore_token.span;
        Ok(Use {
            value: self.add_hole(None, span),
            span,
        })
    }

    /// Parse the initializer of a `let` binding a statement's results, named
    /// with the `allowed` macro: `match_stmt![Dialect::stmt(args..)]` matching
    /// it, or `create![Dialect::stmt(args..)]` building it. Returns the
    /// statement's path and its arguments, one per argument field.
    pub(super) fn parse_statement_macro(
        &mut self,
        mac: &syn::Macro,
        allowed: StmtMacro,
    ) -> syn::Result<(syn::Path, Vec<Arg>)> {
        if StmtMacro::of(mac) != Some(allowed) {
            let message = match allowed {
                StmtMacro::Match => {
                    "only `match_stmt!` macro invocations are allowed as initializers before `rewrite!`, e.g. `let r = match_stmt![Arith::add(x, y)];`"
                }
                StmtMacro::Create => {
                    "only `create!` macro invocations are allowed as initializers in the body of `rewrite!`, e.g. `let r = create![Arith::add(x, y)];`"
                }
            };
            return Err(syn::Error::new_spanned(mac, message));
        }
        let name = allowed.name();
        if !matches!(mac.delimiter, syn::MacroDelimiter::Bracket(_)) {
            return Err(syn::Error::new_spanned(
                mac,
                format!("expected square brackets in `{name}![..]`"),
            ));
        }

        let call: syn::ExprCall = mac.parse_body()?;

        let syn::Expr::Path(func) = call.func.as_ref() else {
            return Err(syn::Error::new_spanned(
                &call.func,
                "function call must be a path",
            ));
        };
        let path = Self::parse_statement_path(func, allowed)?;

        let mut args = vec![];
        for arg in &call.args {
            if let syn::Expr::Block(_) | syn::Expr::Closure(_) = arg {
                if allowed != StmtMacro::Create {
                    return Err(syn::Error::new_spanned(
                        arg,
                        "a block `{ .. }` can only be an argument of `create![..]`",
                    ));
                }
                args.push(Arg::Block(self.parse_block(arg)?));
                continue;
            }
            let syn::Expr::Array(list) = arg else {
                args.push(Arg::One(self.parse_operand(arg)?));
                continue;
            };
            let mut values = vec![];
            let mut has_rest = false;
            for elem in &list.elems {
                if let syn::Expr::Array(inner) = elem {
                    return Err(syn::Error::new_spanned(
                        inner,
                        "lists `[..]` of arguments cannot be nested",
                    ));
                }
                if !is_rest(elem) {
                    values.push(self.parse_operand(elem)?);
                    continue;
                }
                if allowed == StmtMacro::Create {
                    return Err(syn::Error::new_spanned(
                        elem,
                        "`..` can only be in a list of `match_stmt![..]`: `create![..]` builds every value",
                    ));
                }
                if has_rest {
                    return Err(syn::Error::new_spanned(
                        elem,
                        "a list `[..]` holds at most one `..`",
                    ));
                }
                has_rest = true;
                let span = elem.span();
                values.push(Use {
                    value: self.add_rest(span),
                    span,
                });
            }
            args.push(Arg::List(values, list.span()));
        }
        Ok((path, args))
    }

    /// Parse a block written in `create![..]`: `{ .. }` for a block without
    /// arguments, or `|i, acc| { .. }` for one whose arguments are `i` and
    /// `acc`. Its arguments take no types: like built results, they get the
    /// placeholder type. The block holds `let .. = create![..];` statements
    /// and ends with the `create![..]` of its terminator, without `let` or a
    /// semicolon.
    ///
    /// The names the block binds, its block arguments included, are visible
    /// only inside it, as in a Rust block. They cannot repeat a name visible
    /// where the block is written.
    pub(super) fn parse_block(&mut self, arg: &syn::Expr) -> syn::Result<StmtId> {
        let (params, body) = match arg {
            syn::Expr::Block(block) => (vec![], block),
            syn::Expr::Closure(closure) => {
                let modifier = closure
                    .lifetimes
                    .as_ref()
                    .map(|lifetimes| lifetimes.span())
                    .or(closure.constness.map(|token| token.span))
                    .or(closure.movability.map(|token| token.span))
                    .or(closure.asyncness.map(|token| token.span))
                    .or(closure.capture.map(|token| token.span));
                if let Some(span) = modifier {
                    return Err(syn::Error::new(
                        span,
                        "a block `|..| { .. }` takes no modifiers",
                    ));
                }
                if let syn::ReturnType::Type(arrow, ty) = &closure.output {
                    return Err(syn::Error::new_spanned(
                        quote::quote!(#arrow #ty),
                        "a block `|..| { .. }` has no return type",
                    ));
                }
                let syn::Expr::Block(body) = closure.body.as_ref() else {
                    return Err(syn::Error::new_spanned(
                        &closure.body,
                        "the statements of a block `|..| { .. }` must be in braces",
                    ));
                };
                let params = closure
                    .inputs
                    .iter()
                    .map(Self::parse_block_param)
                    .collect::<syn::Result<Vec<_>>>()?;
                (params, body)
            }
            _ => unreachable!("`parse_statement_macro` only passes blocks and closures"),
        };
        if let Some(attr) = body.attrs.first() {
            return Err(syn::Error::new_spanned(
                attr,
                "attributes are not allowed on a block in `create![..]`",
            ));
        }
        if let Some(label) = &body.label {
            return Err(syn::Error::new_spanned(
                label,
                "a block in `create![..]` cannot have a label",
            ));
        }

        let outer = self.names.clone();
        let result = self.parse_block_contents(arg.span(), params, &body.block);
        self.leave_scope(outer);
        result
    }

    /// A block argument of a block `|..| { .. }`: a name or `_`.
    fn parse_block_param(pat: &syn::Pat) -> syn::Result<Binding> {
        match pat {
            syn::Pat::Ident(ident) if ident.subpat.is_none() => {
                let ident = Self::parse_ident(ident)?;
                let span = ident.span();
                Ok((Some(ident), span))
            }
            syn::Pat::Wild(wild) => Ok((None, wild.underscore_token.span)),
            syn::Pat::Type(pat_type) => Err(syn::Error::new_spanned(
                &pat_type.ty,
                "block arguments take no types: like built results, they get the placeholder type",
            )),
            _ => Err(syn::Error::new_spanned(
                pat,
                "block arguments are names or `_`",
            )),
        }
    }

    /// The block statement for a block in `create![..]` spanning `span`,
    /// binding `params`, then the statements of `block`.
    fn parse_block_contents(
        &mut self,
        span: Span,
        params: Vec<Binding>,
        block: &syn::Block,
    ) -> syn::Result<StmtId> {
        const MISSING_TERMINATOR: &str = "a block must end with the `create![..]` of its terminator, without `let` or a semicolon, e.g. `{ create![Dialect::r#yield([x])] }`";

        let id = self.add_statement(span, StmtKind::Block { stmts: vec![] }, params)?;
        let Some((tail, init)) = block.stmts.split_last() else {
            return Err(syn::Error::new_spanned(block, MISSING_TERMINATOR));
        };
        let mut stmts = init
            .iter()
            .map(|stmt| self.parse_block_statement(stmt))
            .collect::<syn::Result<Vec<_>>>()?;

        let syn::Stmt::Expr(syn::Expr::Macro(syn::ExprMacro { mac, .. }), None) = tail else {
            return Err(syn::Error::new_spanned(tail, MISSING_TERMINATOR));
        };
        if StmtMacro::of(mac) != Some(StmtMacro::Create) {
            return Err(syn::Error::new_spanned(mac, MISSING_TERMINATOR));
        }
        let (path, args) = self.parse_statement_macro(mac, StmtMacro::Create)?;
        let kind = StmtKind::Dialect {
            path,
            args,
            result_fields: vec![],
        };
        let terminator = self.add_statement(mac.span(), kind, vec![])?;
        self.check_built_args(terminator, mac)?;
        stmts.push(terminator);

        self.model.set_block_statements(id, stmts);
        Ok(id)
    }

    /// Parse a statement of a block before its terminator: only
    /// `let .. = create![..];`.
    fn parse_block_statement(&mut self, stmt: &Stmt) -> syn::Result<StmtId> {
        const ONLY_CREATE: &str = "a block holds only `let .. = create![..];` statements before the `create![..]` of its terminator";
        let syn::Stmt::Local(local) = stmt else {
            return Err(syn::Error::new_spanned(stmt, ONLY_CREATE));
        };
        let Some(syn::LocalInit { expr, .. }) = &local.init else {
            return Err(syn::Error::new_spanned(local, ONLY_CREATE));
        };
        if !matches!(expr.as_ref(), syn::Expr::Macro(_)) {
            return Err(syn::Error::new_spanned(expr, ONLY_CREATE));
        }
        Self::reject_built_name(&local.pat)?;
        let id = self.parse_local(local, StmtMacro::Create)?;
        self.check_built_args(id, local)?;
        Ok(id)
    }

    /// Reject `let s @ (..) = create![..]`: a built statement is never the
    /// root, replaced, or erased, so a name for it could never be used.
    fn reject_built_name(pat: &syn::Pat) -> syn::Result<()> {
        if let syn::Pat::Ident(syn::PatIdent {
            subpat: Some((at, _)),
            ..
        }) = pat
        {
            return Err(syn::Error::new_spanned(
                at,
                "`@` cannot name a statement built in the body of `rewrite!`",
            ));
        }
        Ok(())
    }

    /// Reject a built statement `stmt`, written as `tokens`, reading the
    /// result of a native function called in the match.
    fn check_built_args(&self, stmt: StmtId, tokens: impl quote::ToTokens) -> syn::Result<()> {
        if let StmtKind::Dialect { args, .. } = &self.model().statement(stmt).kind
            && args
                .iter()
                .flat_map(Arg::uses)
                .any(|arg| self.model().is_matched_native_result(arg.value))
        {
            return Err(syn::Error::new_spanned(
                tokens,
                "a `create![..]` cannot take the result of a native function called before `rewrite!`: call it in the `rewrite!` body",
            ));
        }
        Ok(())
    }

    /// Check that `path` names a statement as `Dialect::stmt`, with `stmt` the
    /// snake-case name of the dialect's variant or struct: the code generated
    /// for the rule calls the dialect's `new_stmt` constructor.
    fn parse_statement_path(path: &syn::ExprPath, named_with: StmtMacro) -> syn::Result<syn::Path> {
        let macro_name = named_with.name();
        let must_name_dialect = || {
            let message = match named_with {
                StmtMacro::Match => {
                    "statements in `match_stmt![..]` must name their dialect, e.g. `match_stmt![Arith::add(x, y)]`"
                }
                StmtMacro::Create => {
                    "statements in `create![..]` must name their dialect, e.g. `create![Arith::add(x, y)]`"
                }
            };
            syn::Error::new_spanned(path, message)
        };
        let segments = &path.path.segments;
        let (Some(segment), None) = (segments.last(), &path.qself) else {
            return Err(must_name_dialect());
        };
        if segments.len() < 2 {
            return Err(must_name_dialect());
        }
        if !segment.arguments.is_none() {
            return Err(syn::Error::new_spanned(
                &segment.arguments,
                format!("the statement in `{macro_name}![..]` cannot have generic arguments"),
            ));
        }
        let name = segment.ident.unraw().to_string();
        let snake = to_snake_case(&name);
        if name != snake {
            return Err(syn::Error::new_spanned(
                &segment.ident,
                format!(
                    "statements in `{macro_name}![..]` are written in snake case: use `{snake}` instead of `{name}`",
                ),
            ));
        }
        Ok(path.path.clone())
    }

    /// Parse the function's last statement: `rewrite!(root, { .. })`, or a
    /// lone `replace!` or `erase!`, without a semicolon.
    pub(super) fn parse_rewrite_statement(&mut self, stmt: &Stmt) -> syn::Result<StmtId> {
        // `syn` parses a final macro call without a semicolon as an
        // expression statement.
        let Stmt::Expr(syn::Expr::Macro(syn::ExprMacro { mac, .. }), None) = stmt else {
            return Err(syn::Error::new_spanned(stmt, MISSING_REWRITE));
        };

        if mac.path.is_ident("rewrite") {
            self.parse_rewrite(mac)
        } else if mac.path.is_ident("replace") || mac.path.is_ident("erase") {
            // A lone action is shorthand for `rewrite!(matched, { action; })`.
            let (action, root) = self.parse_rewrite_action(mac)?;
            self.add_statement(
                mac.span(),
                StmtKind::Rewrite {
                    root,
                    body: vec![action],
                    walk_result: None,
                },
                vec![],
            )
        } else {
            Err(syn::Error::new_spanned(stmt, MISSING_REWRITE))
        }
    }

    /// Parse `rewrite!(root, { .. })`. The body's statements are added before
    /// the `rewrite!` itself.
    pub(super) fn parse_rewrite(&mut self, mac: &syn::Macro) -> syn::Result<StmtId> {
        let args = Self::macro_args(mac)?;
        let [root_expr, body] = args.as_slice() else {
            return Err(syn::Error::new_spanned(
                mac,
                "expected `rewrite!(root, { .. })`",
            ));
        };
        // The root is parsed before the body, so it cannot name a statement the
        // body builds.
        let root = self.resolve_statement(
            root_expr,
            "the root of the rewrite must be a `match_stmt![..]` matched before it, or one of its results",
        )?;

        let syn::Expr::Block(body) = body else {
            return Err(syn::Error::new_spanned(
                body,
                "the body of `rewrite!` must be a block",
            ));
        };
        // A tail expression is the walk result; everything before it, or the
        // whole body if it has none, are the actions.
        let (tail, actions) = match body.block.stmts.split_last() {
            Some((last, init)) if Self::is_walk_result_tail(last) => (Some(last), init),
            _ => (None, body.block.stmts.as_slice()),
        };
        let mut stmts: Vec<StmtId> = actions
            .iter()
            .map(|stmt| self.parse_replacement(stmt))
            .collect::<syn::Result<_>>()?;

        // A body that only builds statements creates values that are never
        // used, and one that only has a walk result leaves the IR unchanged.
        let acts = stmts.iter().any(|&stmt| {
            matches!(
                self.model().statement(stmt).kind,
                StmtKind::Erase { .. } | StmtKind::Replace { .. } | StmtKind::NativeCompute { .. }
            )
        });
        if !acts {
            return Err(syn::Error::new_spanned(
                body,
                "the body of `rewrite!` must contain an `erase!`, a `replace!` or a native call",
            ));
        }

        let walk_result = match tail {
            Some(tail) => {
                let (compute, walk_result) = self.parse_walk_result(tail)?;
                stmts.extend(compute);
                Some(walk_result)
            }
            None => None,
        };
        self.add_statement(
            mac.span(),
            StmtKind::Rewrite {
                root,
                body: stmts,
                walk_result,
            },
            vec![],
        )
    }

    /// Whether `stmt`, the last statement of a `rewrite!` body, is its walk
    /// result: an expression without a semicolon. `erase!` and `replace!`
    /// are not walk results: they must end in a semicolon, even when last.
    fn is_walk_result_tail(stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Macro(syn::StmtMacro {
                mac,
                semi_token: None,
                ..
            })
            | Stmt::Expr(syn::Expr::Macro(syn::ExprMacro { mac, .. }), None) => {
                WALK_MACROS.iter().any(|name| mac.path.is_ident(name))
            }
            Stmt::Expr(_, None) => true,
            _ => false,
        }
    }

    /// Parse the walk result `tail`: `advance!()`, `skip!()`, `interrupt!()`,
    /// a native call, or the name of a value a native function in the
    /// `rewrite!` body computed. Returns the native call's statement, if it
    /// is one, and the [`StmtKind::WalkResult`].
    fn parse_walk_result(&mut self, tail: &Stmt) -> syn::Result<(Option<StmtId>, StmtId)> {
        let span = tail.span();
        let (compute, walk_result) = match tail {
            Stmt::Macro(syn::StmtMacro { mac, .. })
            | Stmt::Expr(syn::Expr::Macro(syn::ExprMacro { mac, .. }), _) => {
                let name = mac.path.get_ident().map(ToString::to_string);
                if !mac.tokens.is_empty() {
                    return Err(syn::Error::new_spanned(
                        &mac.tokens,
                        format!("`{}!` takes no arguments", name.unwrap_or_default()),
                    ));
                }
                let walk_result = match name.as_deref() {
                    Some("advance") => WalkResult::Advance,
                    Some("skip") => WalkResult::Skip,
                    Some("interrupt") => WalkResult::Interrupt,
                    _ => unreachable!("`is_walk_result_tail` only accepts the walk macros"),
                };
                (None, walk_result)
            }
            Stmt::Expr(syn::Expr::Call(call), None) => {
                let (func, args) = self.parse_native_call(call)?;
                let compute = self.add_statement(
                    span,
                    StmtKind::NativeCompute {
                        func,
                        args,
                        fallible: false,
                        unpack: Unpack::Whole,
                    },
                    vec![(None, span)],
                )?;
                let value = self.model().statement(compute).results[0];
                (Some(compute), WalkResult::Value(Use { value, span }))
            }
            Stmt::Expr(expr @ syn::Expr::Path(_), None) => {
                let value = self.parse_use(expr)?;
                if !self.model().is_rewrite_native_result(value.value) {
                    return Err(syn::Error::new_spanned(
                        expr,
                        "the walk result must be computed by a native function in the `rewrite!` body",
                    ));
                }
                (None, WalkResult::Value(value))
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    tail,
                    "the last expression of the body of `rewrite!` must be `advance!()`, `skip!()`, `interrupt!()`, a native call or the name of a native call's result",
                ));
            }
        };
        let walk_result = self.add_statement(span, StmtKind::WalkResult(walk_result), vec![])?;
        Ok((compute, walk_result))
    }

    /// Parse a statement of a `rewrite!` body: a `let` binding a native call
    /// or a `create![..]`, a native call on its own, `erase!(..);` or
    /// `replace!(..);`.
    pub(super) fn parse_replacement(&mut self, stmt: &Stmt) -> syn::Result<StmtId> {
        match stmt {
            Stmt::Local(local) => {
                Self::reject_built_name(&local.pat)?;
                let stmt = self.parse_local(local, StmtMacro::Create)?;
                self.check_built_args(stmt, local)?;
                Ok(stmt)
            }
            Stmt::Macro(syn::StmtMacro {
                mac,
                semi_token: Some(_),
                ..
            }) => self.parse_rewrite_action(mac).map(|(action, _)| action),
            // A native call whose result is not bound only acts on the IR.
            Stmt::Expr(expr @ (syn::Expr::Call(_) | syn::Expr::Try(_)), Some(_)) => {
                let kind = self.parse_native_compute(expr, Unpack::Tuple(vec![]))?;
                self.add_statement(stmt.span(), kind, vec![])
            }
            _ => Err(syn::Error::new_spanned(
                stmt,
                "only `let` bindings, native calls, `erase!(..);` and `replace!(..);` are allowed in the body of `rewrite!`",
            )),
        }
    }

    /// Parse `erase!(matched)` or `replace!(matched, replacement)`, returning
    /// the action's statement and the matched statement it acts on.
    pub(super) fn parse_rewrite_action(
        &mut self,
        mac: &syn::Macro,
    ) -> syn::Result<(StmtId, StmtId)> {
        let (kind, target) = if mac.path.is_ident("erase") {
            let args = Self::macro_args(mac)?;
            let [matched_expr] = args.as_slice() else {
                return Err(syn::Error::new_spanned(mac, "expected `erase!(matched)`"));
            };
            let target = self.resolve_statement(
                matched_expr,
                "`erase!` can only act on a `match_stmt![..]` before the rewrite, or one of its results",
            )?;
            (StmtKind::Erase { stmt: target }, target)
        } else if mac.path.is_ident("replace") {
            let args = Self::macro_args(mac)?;
            let [matched_expr, replacement_expr] = args.as_slice() else {
                return Err(syn::Error::new_spanned(
                    mac,
                    "expected `replace!(matched, replacement)`",
                ));
            };
            let matched = self.parse_use(matched_expr)?;
            if !self.model().is_matched_statement_result(matched.value) {
                return Err(syn::Error::new_spanned(
                    matched_expr,
                    "`replace!` can only act on the result of a `match_stmt![..]` before the rewrite",
                ));
            }
            let replacement = self.parse_use(replacement_expr)?;
            if self.model().is_matched_native_result(replacement.value) {
                return Err(syn::Error::new_spanned(
                    replacement_expr,
                    "cannot `replace!` with the result of a native function called before `rewrite!`: call it in the `rewrite!` body",
                ));
            }
            if replacement.value == matched.value {
                return Err(syn::Error::new_spanned(
                    replacement_expr,
                    "`replace!` cannot redirect a value to itself",
                ));
            }

            (
                StmtKind::Replace {
                    matched,
                    replacement,
                },
                self.model().value(matched.value).stmt,
            )
        } else if mac.path.is_ident("rewrite") {
            return Err(syn::Error::new_spanned(
                mac,
                "`rewrite!` macros cannot be nested",
            ));
        } else if let Some(name) = WALK_MACROS.iter().find(|name| mac.path.is_ident(name)) {
            return Err(syn::Error::new_spanned(
                mac,
                format!(
                    "`{name}!()` can only be the last expression of the body of `rewrite!`, without a semicolon"
                ),
            ));
        } else if StmtMacro::of(mac) == Some(StmtMacro::Create) {
            return Err(syn::Error::new_spanned(
                mac,
                "a `create![..]` must be bound with `let`: write `let () = create![..];` for a statement without results",
            ));
        } else {
            return Err(syn::Error::new_spanned(
                mac,
                "expected `erase!` or `replace!` in the body of `rewrite!`",
            ));
        };
        Ok((self.add_statement(mac.span(), kind, vec![])?, target))
    }

    /// A macro's comma-separated arguments.
    fn macro_args(mac: &syn::Macro) -> syn::Result<Vec<syn::Expr>> {
        Ok(mac
            .parse_body_with(Punctuated::<syn::Expr, Token![,]>::parse_terminated)?
            .into_iter()
            .collect())
    }
}

/// Whether `expr` is `..`, a rest in a list argument.
fn is_rest(expr: &syn::Expr) -> bool {
    matches!(
        expr,
        syn::Expr::Range(syn::ExprRange {
            start: None,
            limits: syn::RangeLimits::HalfOpen(_),
            end: None,
            ..
        })
    )
}
