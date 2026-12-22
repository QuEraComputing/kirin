use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote, quote_spanned};
use syn::{ext::IdentExt, spanned::Spanned};

use super::RuleCodegen;
use crate::model::{Arg, ResultField, RuleModel, StmtId, StmtKind, Use, ValueId, WalkResult};

impl RuleCodegen {
    /// The code building statement `id`, by its kind.
    pub(super) fn statement(&self, id: StmtId) -> TokenStream {
        match &self.model.statement(id).kind {
            StmtKind::Hole => self.hole(id),
            StmtKind::Rest => self.rest(id),
            StmtKind::Dialect {
                path,
                args,
                result_fields,
            } => self.dialect_statement(id, path, args, result_fields),
            StmtKind::NativeCompute { func, args, .. } => self.native_compute(id, func, args),
            StmtKind::Constraint { success } => self.constraint(id, *success),
            StmtKind::Rewrite {
                root,
                body,
                walk_result,
            } => self.rewrite(id, *root, body, *walk_result),
            StmtKind::Replace {
                matched,
                replacement,
            } => self.replace(id, matched.value, replacement.value),
            StmtKind::Erase { stmt: target } => self.erase(id, *target),
            StmtKind::WalkResult(walk_result) => self.walk_result(id, walk_result),
            StmtKind::Block { stmts } => self.block(id, stmts),
        }
    }

    /// Allocate the results of `stmt` in order with `statement_result()`,
    /// before the statement exists; inserting the statement binds each at its
    /// position in the result list.
    ///
    /// Returns the code generating the `ResultValue`s, alongside the results'
    /// idents in order.
    pub(super) fn results(&self, stmt: StmtId) -> (TokenStream, Vec<syn::Ident>) {
        let ir = self.ir_path();
        let stage = self.stage_ident();
        let values = &self.model.statement(stmt).results;

        let idents: Vec<_> = values.iter().map(|&id| self.value_ident(id)).collect();
        let declarations = values.iter().zip(&idents).map(|(&id, value)| {
            // Give the SSA value the name from the rule's binding, unless it is `_`.
            let name = self.model.value(id).name.as_ref().map(|name| {
                let name = name.unraw().to_string();
                quote! { .name(#name) }
            });
            quote! {
                let #value: #ir::ResultValue = #stage
                    .statement_result()
                    #name
                    // A matched statement's result types are not compared,
                    // and a built statement's results keep this type, as the
                    // builder gives a result without `#[kirin(type = ..)]`.
                    .ty(#ir::Placeholder::placeholder())
                    .new();
            }
        });
        let code = quote! { #(#declarations)* };
        (code, idents)
    }

    /// Cast an operand `value` as an `SSAValue` which will have been bound
    /// to some `ResultValue` above.
    pub(super) fn operand(&self, value: Use) -> TokenStream {
        let ir = self.ir_path();
        let span = Span::mixed_site().located_at(value.span);

        // Only the location moves: the local keeps its mixed-site hygiene,
        // so it still resolves to the value's declaration.
        let mut local = self.value_ident(value.value);
        local.set_span(span);
        quote_spanned! {span=> <#ir::SSAValue>::from(#local) }
    }

    /// Generate a `wildcard.hole` for the hole statement `stmt`, whose value
    /// is named after the rule's name for it unless it is `_`.
    pub(super) fn hole(&self, stmt: StmtId) -> TokenStream {
        let krate = &self.args.crate_path;
        let ty = self.ir_type();
        self.wildcard_value(stmt, quote! { #krate::Hole::<#ty>::new_hole })
    }

    /// Generate a `wildcard.rest` for the rest statement `stmt`, written `..`.
    pub(super) fn rest(&self, stmt: StmtId) -> TokenStream {
        let krate = &self.args.crate_path;
        let ty = self.ir_type();
        self.wildcard_value(stmt, quote! { #krate::Rest::<#ty>::new_rest })
    }

    /// Generate the wildcard statement `stmt`, built by `constructor` from
    /// its one result.
    fn wildcard_value(&self, stmt: StmtId, constructor: TokenStream) -> TokenStream {
        let krate = &self.args.crate_path;
        let language = &self.args.language;
        let stage = self.stage_ident();

        let statement = self.statement_ident(stmt);
        let (declare_results, result_values) = self.results(stmt);
        quote! {
            #declare_results
            let #statement = #stage
                .statement()
                .definition(#krate::PatternLanguage::<#language>::wildcard(
                    #constructor(#(#result_values),*)
                ))
                .new();
        }
    }

    /// `let r = match_stmt![Arith::mul(x, c)];`, or `create![..]` in a
    /// `rewrite!` body: a statement of the language, built by the dialect's
    /// generated constructor `Arith::new_mul(x, c, r)` and passed to
    /// `PatternLanguage::stmt`, which converts it with `Embed`, so the
    /// statement may sit in a dialect the language wraps, as `NewTuple` sits
    /// in `Tuple`.
    ///
    /// Operands are passed as `SSAValue` and results as `ResultValue`, so a
    /// statement declaring its fields in another order fails to compile. A
    /// list `[..]` is passed as a `Vec` of them, so a list where the statement
    /// has a single value, or the reverse, fails to compile too.
    pub(super) fn dialect_statement(
        &self,
        stmt: StmtId,
        path: &syn::Path,
        args: &[Arg],
        result_fields: &[ResultField],
    ) -> TokenStream {
        let ir = self.ir_path();
        let krate = &self.args.crate_path;
        let language = &self.args.language;
        let stage = self.stage_ident();

        // `Arith::add` becomes `Arith::new_add`, located at `add` so a
        // missing statement is reported there.
        let mut constructor = path.clone();
        let name = &mut constructor
            .segments
            .last_mut()
            .expect("the parser checks that a statement path names its dialect")
            .ident;
        let span = Span::mixed_site().located_at(name.span());
        *name = format_ident!("new_{}", name.unraw(), span = span);

        let statement = self.statement_ident(stmt);
        // The blocks are built before the statement, whose constructor takes
        // them.
        let blocks = args.iter().filter_map(|arg| match *arg {
            Arg::Block(block) => Some(self.statement(block)),
            _ => None,
        });
        let blocks = quote! { #(#blocks)* };
        let (declare_results, result_values) = self.results(stmt);
        let operand_ty = quote!(#ir::SSAValue);
        let operands = args
            .iter()
            .map(|arg| match arg {
                Arg::One(value) => self.operand(*value),
                Arg::List(values, span) => Self::list(
                    values.iter().map(|&value| self.operand(value)),
                    *span,
                    &operand_ty,
                ),
                Arg::Block(block) => {
                    let block = self.block_ident(*block);
                    quote!(#block)
                }
            })
            .collect::<Vec<_>>();
        let result_ty = quote!(#ir::ResultValue);
        let mut result_values = result_values.iter().map(|value| quote!(#value));
        let results = result_fields
            .iter()
            .map(|field| match *field {
                ResultField::One => result_values
                    .next()
                    .expect("the parser gives each result field its values"),
                ResultField::List { len, span } => {
                    Self::list(result_values.by_ref().take(len), span, &result_ty)
                }
            })
            .collect::<Vec<_>>();
        // `PatternLanguage::stmt` is spanned at the statement's path to report
        // there when the language does not hold the statement.
        let pattern_stmt =
            quote_spanned! {path.span()=> #krate::PatternLanguage::<#language>::stmt };
        quote! {
            #blocks
            #declare_results
            let #statement = #stage
                .statement()
                .definition(#pattern_stmt(#constructor(#(#operands,)* #(#results),*)))
                .new();
        }
    }

    /// A block written in `create![..]`, bound to [`Self::block_ident`].
    /// The block is built with its block arguments before its statements,
    /// which may read them, then the statements are attached to it. A
    /// placeholder for one of its block arguments would be resolved by the
    /// first block built that reads it, which for a block nested in this one
    /// is the wrong one.
    ///
    /// The statements are built inside a Rust block, so their locals, named
    /// after the rule's names, go out of scope with the block's names.
    pub(super) fn block(&self, id: StmtId, stmts: &[StmtId]) -> TokenStream {
        let ir = self.ir_path();
        let ty = self.ir_type();
        let stage = self.stage_ident();
        let block = self.block_ident(id);

        let params = &self.model.statement(id).results;
        let arguments = params.iter().map(|&param| {
            let name = self.model.value(param).name.as_ref().map(|name| {
                let name = name.unraw().to_string();
                quote! { .arg_name(#name) }
            });
            quote! { .argument(<#ty as #ir::Placeholder>::placeholder()) #name }
        });
        let read_arguments = params.iter().enumerate().map(|(index, &param)| {
            let value = self.value_ident(param);
            quote! {
                let #value: #ir::BlockArgument = #stage
                    .block_arena()
                    .get(#block)
                    .expect("the block was just built")
                    .arguments()[#index];
            }
        });
        let build = stmts.iter().map(|&stmt| self.statement(stmt));
        let ids = stmts.iter().map(|&stmt| self.statement_ident(stmt));
        // The terminator goes in the chain with the others: in the pattern,
        // no statement of the language is a terminator, as a pattern body
        // matching one also ends in its `wildcard.rewrite`.
        quote! {
            let #block = {
                let #block = #stage.block() #(#arguments)* .new();
                #(#read_arguments)*
                #(#build)*
                #stage.attach_statements_to_block(
                    #block,
                    &[#(#ids),*],
                    ::core::option::Option::None,
                );
                #block
            };
        }
    }

    /// A list field's values as a `Vec<ty>` located at the list, so a list
    /// the statement takes as one value is reported there. The `Vec` is
    /// spelled out so an empty list `[]` has a type.
    fn list(
        values: impl IntoIterator<Item = TokenStream>,
        span: Span,
        ty: &TokenStream,
    ) -> TokenStream {
        let values = values.into_iter();
        let span = Span::mixed_site().located_at(span);
        quote_spanned! {span=> <::std::vec::Vec<#ty>>::from([#(#values),*]) }
    }

    /// `let log_val = math::log2(val);`: a `wildcard.native_call` named
    /// `"math::log2"` computing the results of `stmt`. The function itself is
    /// called by the rule's [`Self::natives`].
    pub(super) fn native_compute(
        &self,
        stmt: StmtId,
        func: &syn::Path,
        args: &[Use],
    ) -> TokenStream {
        let name = RuleModel::native_name(func);
        let krate = &self.args.crate_path;
        let language = &self.args.language;
        let stage = self.stage_ident();
        let ty = self.ir_type();

        let statement = self.statement_ident(stmt);
        let (declare_results, result_values) = self.results(stmt);
        let operands = args.iter().map(|&arg| self.operand(arg));
        quote! {
            #declare_results
            let #statement = #stage
                .statement()
                .definition(#krate::PatternLanguage::<#language>::wildcard(
                    #krate::NativeCall::<#ty>::new_native_call(
                        ::std::string::String::from(#name),
                        ::std::vec![#(#operands),*],
                        ::std::vec![#(#result_values),*],
                    )
                ))
                .new();
        }
    }

    /// `wildcard.constraint`, requiring `success` to hold: the second statement
    /// of a constraint call like `is_power_of_two(val);`. The `NativeCompute`
    /// producing `success` comes just before it.
    pub(super) fn constraint(&self, stmt: StmtId, success: ValueId) -> TokenStream {
        let krate = &self.args.crate_path;
        let stage = self.stage_ident();
        let ty = self.ir_type();

        let success_id = self.value_ident(success);
        let stmt_id = self.statement_ident(stmt);

        quote! {
            let #stmt_id = #krate::Constraint::<#ty>::new(#stage, #success_id).id;
        }
    }

    /// `rewrite!(root, { .. })`: the `wildcard.rewrite` terminator for the
    /// pattern block. Establishes `root` for the rewrite rule driver. `root`
    /// is identified by the `Statement` built for it in the pattern body.
    /// The body block ends in `walk_result`, if the body has one.
    pub(super) fn rewrite(
        &self,
        stmt: StmtId,
        root: StmtId,
        body: &[StmtId],
        walk_result: Option<StmtId>,
    ) -> TokenStream {
        let krate = &self.args.crate_path;
        let stage = self.stage_ident();
        let ty = self.ir_type();

        let root_id = self.statement_ident(root);
        let stmt_id = self.statement_ident(stmt);

        let span = Span::mixed_site().located_at(self.model.statement(stmt).span);
        let body_id = syn::Ident::new("rewrite_body", span);

        let body_quotes = body.iter().chain(&walk_result).map(|&s| self.statement(s));
        let body_ids = body.iter().map(|&s| self.statement_ident(s));
        let terminator = walk_result.map(|walk_result| {
            let walk_result_id = self.statement_ident(walk_result);
            quote! { .terminator(#walk_result_id) }
        });
        let block_name = format!("{}_rw", self.model.name());

        quote! {
            #(#body_quotes)*
            let #body_id = #stage
                .block()
                .name(#block_name)
                #(.stmt(#body_ids))*
                #terminator
                .new();
            let #stmt_id =
                #krate::Rewrite::<#ty>::new(#stage, #root_id, #body_id).id;
        }
    }

    /// `replace!(matched, replacement);`: a `wildcard.replace`.
    pub(super) fn replace(
        &self,
        stmt: StmtId,
        matched: ValueId,
        replacement: ValueId,
    ) -> TokenStream {
        let krate = &self.args.crate_path;
        let stage = self.stage_ident();
        let ty = self.ir_type();

        let matched_id = self.value_ident(matched);
        let replacement_id = self.value_ident(replacement);
        let stmt_id = self.statement_ident(stmt);

        quote! {
            let #stmt_id =
                #krate::Replace::<#ty>::new(#stage, #matched_id, #replacement_id).id;
        }
    }

    /// `erase!(matched);`: a `wildcard.erase` of the matched statement `target`
    /// which is identified by the `Statement` built for it in the pattern body.
    pub(super) fn erase(&self, stmt: StmtId, target: StmtId) -> TokenStream {
        let krate = &self.args.crate_path;
        let stage = self.stage_ident();
        let ty = self.ir_type();

        let target_id = self.statement_ident(target);
        let stmt_id = self.statement_ident(stmt);

        quote! {
            let #stmt_id = #krate::Erase::<#ty>::new(#stage, #target_id).id;
        }
    }

    /// The tail expression of a `rewrite!` body: a `wildcard.advance`,
    /// `wildcard.skip` or `wildcard.interrupt`, or a `wildcard.walk_result`
    /// of a native function's result.
    pub(super) fn walk_result(&self, stmt: StmtId, walk_result: &WalkResult) -> TokenStream {
        let krate = &self.args.crate_path;
        let stage = self.stage_ident();
        let ty = self.ir_type();
        let stmt_id = self.statement_ident(stmt);

        let build = match walk_result {
            WalkResult::Advance => quote! { #krate::Advance::<#ty>::new(#stage) },
            WalkResult::Skip => quote! { #krate::Skip::<#ty>::new(#stage) },
            WalkResult::Interrupt => quote! { #krate::Interrupt::<#ty>::new(#stage) },
            WalkResult::Value(value) => {
                let value_id = self.value_ident(value.value);
                quote! { #krate::WalkResultOf::<#ty>::new(#stage, #value_id) }
            }
        };
        quote! {
            let #stmt_id = #build.id;
        }
    }
}
