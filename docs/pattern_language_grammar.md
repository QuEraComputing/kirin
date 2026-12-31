# Pattern Language

Formal definition of the pattern matching language used in defining Kirin's rewrite rules.
Currently, matching considers neither statement types nor attributes (e.g. constant's value).
This is a planned extension. A built statement's results get the placeholder type, as the dialect's
builder gives a result without `#[kirin(type = ..)]`.

## 1. Grammar

Metavariables:
* $x, y$ value names;
* $s$ statement names (same namespace as values);
* $O$ statements (referenced as `Dialect::stmt`, e.g. `Arith::add`);
* $f$ native functions;
* $n$ pattern names.

$$
\begin{align*}
p ::=\ & \textsf{pattern}\ @n\ \{\ e\ \} && \text{patterns} \\
e ::=\ & \textsf{let}\ x = \square;\ e && \text{hole} \\
\mid\ & \textsf{let}\ s\ @\ (y_1, \ldots, y_n) = O(x_1, \ldots, x_m);\ e && \text{statement match} \\
\mid\ & \textsf{let}\ (y_1, \ldots, y_n) = f(x_1, \ldots, x_m);\ e && \text{native computation} \\
\mid\ & \textsf{constraint}\ x;\ e && \text{constraint} \\
\mid\ & \textsf{rewrite}\ s\ \{\ r\ \} && \text{rewrite} \\
r ::=\ & w \mid a;\ r && \text{rewrite body} \\
w ::=\ & \epsilon \mid \textsf{advance} \mid \textsf{skip} \mid \textsf{interrupt} \mid \textsf{walk}\ x && \text{walk result} \\
a ::=\ & \textsf{let}\ (y_1, \ldots, y_n) = O(x_1, \ldots, x_m) && \text{build} \\
\mid\ & \textsf{let}\ (y_1, \ldots, y_n) = f(x_1, \ldots, x_m) && \text{native computation} \\
\mid\ & \textsf{replace}\ y\ \textsf{with}\ x && \text{redirect uses} \\
\mid\ & \textsf{erase}\ s && \text{erase} \\
b ::=\ & \textsf{block}\ (z_1, \ldots, z_k)\ \{\ c\ \} && \text{block, an argument of a build} \\
c ::=\ & O(x_1, \ldots, x_m) && \text{its terminator} \\
\mid\ & \textsf{let}\ (y_1, \ldots, y_n) = O(x_1, \ldots, x_m);\ c && \text{build}
\end{align*}
$$

The grammar is split into two sets of statements:

1. $e$: the match, i.e. the statements being matched and any constraints upon them.
   Also includes the $\textsf{rewrite}\ s\ \{\ r\ \}$ statement which declares the body of rewrite actions.
2. $r, a$: the rewrite body and actions. These define the actions that modify the IR: creating,
   replacing, and erasing statements. Note that native computations in a rewrite body may also
   perform these actions.
3. $w$: the walk result ending the rewrite body, telling the rewrite driver how to go on walking
   once the actions have run: go on ($\epsilon$ or $\textsf{advance}$), go on without walking the
   statements nested in the root ($\textsf{skip}$), end the current walk ($\textsf{interrupt}$),
   or as the value $x$ a native computation of the rewrite body returned says
   ($\textsf{walk}\ x$).

#### Clarifications
Statement matching binds both the statement at $s$ and its results at $y_i$. We bind $s$ to have
some kind of name with which to reach zero-result statements. This allows us to later
$\textsf{erase}$ them. Statement building binds only its results: a built statement is never the
root, replaced, or erased, so a name for it could never be used.

An argument $x_i$ of a build may also be a block $b$, filling a block field of the statement, as
the arms of `scf.if` and the body of `scf.for`. The block binds its block arguments $z_j$ and holds only
builds, ending in the build of its terminator, which binds no results. The names a block binds,
its arguments included, are visible only inside it, and cannot repeat a name visible where the
block is written.

$\textsf{constraint}\ x$ takes a boolean value, which in the current grammar, can only be produced by a
native computation. The typing rules below do not enforce this due to the current absence of a type system,
but the kirin-wildcard rewrite rule macro does.

## 2. Operation and Function Signatures

A statement signature is defined as an argument count and a result count, $O : m \to n$; its
arguments are its [`kirin_ir::SSAValue`](../crates/kirin-ir/src/node/ssa.rs#L10-L17) fields and its
results are its [`kirin_ir::ResultValue`](../crates/kirin-ir/src/node/ssa.rs#L19-L22) fields, each
in declaration order.

A native function signature is defined by its argument count and result types:
$f : m \to (\tau_1, \ldots, \tau_n)$, $\tau_i \in \{\textsf{ir}, \textsf{host}\}$.
The result types currently just describe whether it is an IR value the function builds or a host value it computes.

$\textsf{let}$ statements bind their signatures: $m$ arguments, $n$ bound names (`_` counts as a name).

## 3. Sorts, contexts, judgments

$$\tau ::= \textsf{ir} \mid \textsf{host} \qquad \sigma ::= \tau \mid \dagger \qquad \Gamma ::= \cdot \mid \Gamma, x{:}\sigma \qquad \Sigma ::= \cdot \mid \Sigma, s \mapsto (y_1, \ldots, y_n)$$

- $\textsf{ir}$: an IR SSA value.
- $\textsf{host}$: a value a native function computes; never IR.
- $\dagger$: a replaced statement result; its uses have been redirected and it must therefore not be referenced again.
- $\sigma$ is the set of sorts $\tau$ plus $\dagger$ needed to tombstone replaced results.
- $\Gamma$ maps each value name to its sort.
- $\Sigma$ maps each matched statement to its results' names. It records two things $\Gamma$ cannot:
  - Ownership. Only matched statements are in $\Sigma$, so only they can be the root, have their
    results replaced, or be erased. Holes and the results of built statements
    ($\text{B\footnotesize UILD}$) are instead $\textsf{ir}$ in $\Gamma$ just like matched results.
  - Which results belong to which statement. $\Gamma$ holds only values, with no record of the statement
    that produced them, so $\text{R\footnotesize EPLACE}$ needs $\Sigma(s)$ to check that $y$ is a result
    of a matched statement, and $\text{E\footnotesize RASE}$ needs it to know which names leave scope
    with $s$.

Given the current absence of a proper type system, we define only well-formedness judgments over the grammar.
These are split for the match statements and rewrite statements:
- $\Gamma;\Sigma \vdash_{\textsf{m}} e\ \textsf{ok}$: match statements (§4);
- $\Gamma;\Sigma \vdash_{\textsf{rw}} r\ \textsf{ok}$: rewrite actions (§5);
- $\vdash p\ \textsf{ok}$: patterns (§6).

The split carries meaning the syntax does not. A native computation has the same syntax in $e$ and
$r$, so it must be the judgment checking it that decides whether it may produce $\textsf{ir}$ (only
under $\vdash_{\textsf{rw}}$). Likewise, the judgment decides whether a statement is matched
($\text{M\footnotesize ATCH}$, added to $\Sigma$) or built ($\text{B\footnotesize UILD}$): the two
differ only in that a matched statement is named with $s\ @$. The surface syntax writes a matched
statement as `match_stmt![..]` and a built one as `create![..]`.

## 4. Match rules

$$\frac{\Gamma, x{:}\textsf{ir};\ \Sigma \vdash_{\textsf{m}} e\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{m}} \textsf{let}\ x = \square;\ e\ \textsf{ok}}\ \text{H\footnotesize OLE}$$

$$\frac{O : m \to n \qquad \Gamma(x_j) = \textsf{ir} \qquad \Gamma, y_1{:}\textsf{ir}, \ldots, y_n{:}\textsf{ir};\ \Sigma, s \mapsto (y_1, \ldots, y_n) \vdash_{\textsf{m}} e\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{m}} \textsf{let}\ s\ @\ (y_1, \ldots, y_n) = O(x_1, \ldots, x_m);\ e\ \textsf{ok}}\ \text{M\footnotesize ATCH}$$

$$\frac{f : m \to (\textsf{host}, \ldots, \textsf{host}) \qquad \Gamma(x_j) \in \{\textsf{ir}, \textsf{host}\} \qquad \Gamma, y_1{:}\textsf{host}, \ldots, y_n{:}\textsf{host};\ \Sigma \vdash_{\textsf{m}} e\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{m}} \textsf{let}\ (y_1, \ldots, y_n) = f(x_1, \ldots, x_m);\ e\ \textsf{ok}}\ \text{N\footnotesize ATIVE}$$

$$\frac{\Gamma(x) = \textsf{host} \qquad \Gamma;\ \Sigma \vdash_{\textsf{m}} e\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{m}} \textsf{constraint}\ x;\ e\ \textsf{ok}}\ \text{C\footnotesize ONSTRAINT}
\qquad \frac{s \in \mathrm{dom}(\Sigma) \qquad \Gamma;\ \Sigma \vdash_{\textsf{rw}} r\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{m}} \textsf{rewrite}\ s\ \{\ r\ \}\ \textsf{ok}}\ \text{R\footnotesize EWRITE}$$

## 5. Rewrite rules

$$\frac{w \in \{\epsilon, \textsf{advance}, \textsf{skip}, \textsf{interrupt}\}}{\Gamma;\ \Sigma \vdash_{\textsf{rw}} w\ \textsf{ok}}\ \text{D\footnotesize ONE}
\qquad \frac{\Gamma(x) = \textsf{host}}{\Gamma;\ \Sigma \vdash_{\textsf{rw}} \textsf{walk}\ x\ \textsf{ok}}\ \text{W\footnotesize ALK}$$

$$\frac{O : m \to n \qquad \Gamma(x_j) = \textsf{ir} \qquad \Gamma, y_1{:}\textsf{ir}, \ldots, y_n{:}\textsf{ir};\ \Sigma \vdash_{\textsf{rw}} r\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{rw}} \textsf{let}\ (y_1, \ldots, y_n) = O(x_1, \ldots, x_m);\ r\ \textsf{ok}}\ \text{B\footnotesize UILD}$$

$$\frac{f : m \to (\tau_1, \ldots, \tau_n) \qquad \Gamma(x_j) \in \{\textsf{ir}, \textsf{host}\} \qquad \Gamma, y_1{:}\tau_1, \ldots, y_n{:}\tau_n;\ \Sigma \vdash_{\textsf{rw}} r\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{rw}} \textsf{let}\ (y_1, \ldots, y_n) = f(x_1, \ldots, x_m);\ r\ \textsf{ok}}\ \text{C\footnotesize OMPUTE}$$

$$\frac{s \in \mathrm{dom}(\Sigma) \qquad y \in \Sigma(s)  \qquad \Gamma(y) = \textsf{ir} \qquad \Gamma(x) = \textsf{ir} \qquad x \neq y \qquad \Gamma[y \mapsto \dagger];\ \Sigma \vdash_{\textsf{rw}} r\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{rw}} \textsf{replace}\ y\ \textsf{with}\ x;\ r\ \textsf{ok}}\ \text{R\footnotesize EPLACE}$$

$$\frac{\Sigma(s) = (y_1, \ldots, y_n) \qquad \Gamma \setminus \{y_1, \ldots, y_n\};\ \Sigma \setminus s \vdash_{\textsf{rw}} r\ \textsf{ok}}{\Gamma;\ \Sigma \vdash_{\textsf{rw}} \textsf{erase}\ s;\ r\ \textsf{ok}}\ \text{E\footnotesize RASE}$$

- All bound names, both results and statements, are assumed to be fresh and distinct.
- $\text{B\footnotesize UILD}$ adds nothing to $\Sigma$: a built statement is never the root, replaced, or erased.
- Native results in the match must be $\textsf{host}$: the match may still fail, so a match-time native
  cannot build IR. In the rewrite body each result has the sort its signature gives; a $\textsf{host}$
  result can only flow into other native calls (and, once attributes exist, attribute positions).
- $\text{R\footnotesize EPLACE}$ kills its target: no later action uses it, replaces it again, or uses it as a replacement.
- $\text{E\footnotesize RASE}$ After erasing a statement $s$, it and its
  results are out of scope. Erasing $s$ while one of its results is still used is a mistake in the
  rule, reported when it runs (§7).
- $\text{W\footnotesize ALK}$: $x$ must be computed by a native computation of the rewrite body,
  not of the match. $\Gamma$ does not record where a $\textsf{host}$ value was computed, so the
  rule does not show this; the macro checks it.

## 6. Patterns

$$\frac{\cdot;\ \cdot \vdash_{\textsf{m}} e\ \textsf{ok} }{\vdash \textsf{pattern}\ @n\ \{\ e\ \}\ \textsf{ok}}$$

Additionally, a pattern must also satisfy the following conditions.
- Every matched statement feeds the root, the statement named by $\textsf{rewrite}$. A traversal
  starting at the root and following each statement's arguments back to the matched statements that
  produce them, must reach every matched statement. Every hole must also be an argument of one of
  the statements reached. A pattern therefore cannot match a statement or bind a hole that has no
  bearing on the root.
- The rewrite body contains at least one `replace`, `erase` or native computation before its
  walk result. Otherwise the rule would only build values that nothing uses, or only steer the walk
  without changing the IR. A native computation counts because it
  may act on the IR itself; what it erases or replaces is invisible to the macro, so the checks
  on what the body uses after removing it (§5) do not cover a native's actions.

## 7. Surface syntax (`#[rewrite_rule]`)

The recommended way of constructing a Rewrite Pattern in kirin is via the [`#[rewrite_rule]`](../crates/kirin-derive-wildcard/src/lib.rs#L10-L20) macro.
It wraps around a Rust function but only allows statements in the pattern language grammar in its body.
The table below describes the conversion from the the grammar syntax above to the surface Rust syntax:


| Core | Rust |
|---|---|
| $\textsf{let}\ x = \square$ | Any name used as a value before any `let` binds it (declared at first use). Also anonymous `_` as a statement argument |
| $\textsf{let}\ s\ @\ (\vec y) = O(\vec x)$ | `let s @ (y1, .., yn) = match_stmt![Dialect::stmt(x1, .., xm)];`. Binding for 1-result: `s @ y`, and 0-results: `s @ ()` |
| "" | Without binding the statement to `s`: `let (y1, .., yn) = match_stmt![..];` or `let y = match_stmt![..];` |
| $\textsf{let}\ (\vec y) = O(\vec x)$ | `let (y1, .., yn) = create![Dialect::stmt(x1, .., xm)];` in a `rewrite!` body. 1-result: `let y = create![..];`, 0-results: `let () = create![..];` |
| $\textsf{block}\ (\vec z)\ \{\ c\ \}$ | an argument of `create![..]`: `\|z1, .., zk\| { .. }`, or `{ .. }` for a block without block arguments. Block arguments take no types; they get the placeholder type, as built results do. Its last expression, without `let` or a semicolon, is the `create![..]` of its terminator: `create![For::r#for(lo, hi, st, [a], \|i, acc\| { let n = create![Arith::add(acc, i)]; create![Yield::r#yield([n])] })]` |
| $\textsf{let}\ (\vec y) = f(\vec x)$ | `let (y1, .., yn) = f(x1, ..);` or `let y = f(..);` |
| $\textsf{let}\ y = f(\vec x);\ \textsf{constraint}\ y$ | `f(x1, ..);`, with `f` returning `bool`|
| $\textsf{rewrite}\ s\ \{\ r\ \}$ | `rewrite!(s, { .. })` or `rewrite!(y, { .. })` with $y \in \Sigma(s)$
| $\textsf{erase}\ s$ | `erase!(s)` or `erase!(y)` with $y \in \Sigma(s)$ |
| $\textsf{replace}\ y\ \textsf{with}\ x$ | final `replace!(y, x)`, $y \in \Sigma(s)$  |
| $\textsf{rewrite}\ s\ \{\ \textsf{replace}\ y\ \textsf{with}\ x;\ \}$ | final `replace!(y, x)`, $y \in \Sigma(s)$ without having to write a `rewrite!()` block|
| $\textsf{rewrite}\ s\ \{\ \textsf{erase}\ s;\ \}$ | final `erase!(s)` without having to write a `rewrite!` block|
| $\textsf{advance}$, $\textsf{skip}$, $\textsf{interrupt}$ | `advance!()`, `skip!()`, `interrupt!()` as the last expression of a `rewrite!` body, without a semicolon |
| $\textsf{let}\ y = f(\vec x);\ \textsf{walk}\ y$ | `f(x1, ..)` as the last expression of a `rewrite!` body, without a semicolon |
| $\textsf{walk}\ y$ | `y`, bound by a native computation of the `rewrite!` body, as its last expression, without a semicolon |

A `_` result cannot be replaced; a statement with one can still be erased if the rule checks it is unused.

The core grammar lists a statement's arguments $\vec x$ and results $\vec y$ one value at a time.
The Rust syntax groups them by the fields of the statement's generated constructor `new_<name>`, in
order: a name or `_` fills a field holding one value, and a list `[..]` fills a `Vec` field. So
`ret %a, %b` is matched by `match_stmt![Return::r#return([a, b])]`, and
`let (q, [r1, r2]) = create![..]` fills a single result field, then a list of two. A list matches a
field holding exactly as many values, and `[]` an empty one; a statement whose results are a list
with no values is bound with `let [] = ..`. Lists do not nest, and a native call's `let` cannot use
one: a native function's values are taken apart with tuples.

In an argument list of a `match_stmt![..]`, `..` stands for zero or more values. The values before
it match the start of the field and those after it its end, so `[r, ..]` matches a list starting
with `r`, `[.., r]` one ending with it, `[r, _, ..]` one of at least two values, and `[..]` any list.
A list holds at most one `..`, and a `create![..]` none, as it builds every value. In the pattern,
`..` becomes `%rest = wildcard.rest`, whose value stands in the list where the `..` is.

The macro defines a `language` parameter describing the kirin Dialect that the rule aims to match.
The function may be generic, with `language = L` naming one of its generic parameters.
This allows the rule to apply to any language that implement the `where` bounds the rule
describes. Normally, these are the dialects the rule should apply to  e.g. `L: From<Arith<L::Type>>`.
A statement whose struct sits inside a dialect the language wraps, as `NewTuple` sits in `Tuple`, is
named in the bounds with `Embed` and a route parameter instead, e.g.
`fn rule<L, R>() where NewTuple<L::Type>: Embed<L, R>`; the caller passes `_` for `R`. A rule on a
concrete language needs no bounds and names statements at any depth.
See [dialect-rewrite-rules.md](design/dialect-rewrite-rules.md).

## 8. Where each condition is enforced

| Condition | Checked by |
|---|---|
| fresh names, no use before `let` | macro |
| `match_stmt!` only before `rewrite!`, `create!` only in its body | macro |
| built statements in a rewrite block are unnamed (no `s @` in a `rewrite!` body) | macro |
| a block holds only builds and ends in one, and its names are visible only inside it | macro |
| statement arguments are all $\textsf{ir}$ (no match-time native results) | macro |
| a built statement owns no CFGs, graphs or successors (blocks it may), and is not a terminator unless it ends a block | [`RuleSet::build`](../crates/kirin-rewrite/src/rule/rule_set.rs) (`BuiltStatementWithBodies`, `BuiltTerminator`) |
| each block of a built statement holds only statements of the language, ends in a terminator and has no other | [`RuleSet::build`](../crates/kirin-rewrite/src/rule/rule_set.rs) (`WildcardInBlock`, `BlockWithoutTerminator`, `TerminatorInBlock`) |
| a built statement's operands are bound: a hole a matched statement reads, a matched result, an earlier result of the rewrite body or of an enclosing block, or an argument of an enclosing block | macro (unread holes, in its verification pass; names in a block are visible only inside it); [`RuleSet::build`](../crates/kirin-rewrite/src/rule/rule_set.rs) (`UnboundOperand`) |
| root, `replace` and `erase` targets are matched in `match_stmt!` statements| macro |
| $\dagger$ and removal after `erase`: nothing used afterwards | macro
| erasing a statement whose results are still used | not checked statically: kirin-ir's [`Rewriter::erase_statement`](../crates/kirin-ir/src/rewrite/rewriter.rs#L451-L458) rejects it ([`StatementResultsInUse`](../crates/kirin-ir/src/rewrite/rewriter.rs#L109-L111)) and the pass quarantines the stage |
| $\textsf{rooted}$, $\textsf{acts}$ | macro ($\textsf{rooted}$ in its verification pass) |
| a walk result is last, at most once, and $\textsf{walk}\ x$ reads a native result of the rewrite body | macro; for patterns built without it, [`RuleSet::add_pattern_rule`](../crates/kirin-rewrite/src/rule/rule_set.rs) |
| $\textsf{walk}\ x$: the native returns a [`WalkResult`](../crates/kirin-ir/src/rewrite/walk/order.rs) | rustc, through the type the generated action declares for its result; for a rule built by hand, the driver fails the run with [`DriverError::NotAWalkResult`](../crates/kirin-rewrite/src/driver/error.rs) |
| $O : m \to n$ (argument and result counts, and which of them are lists `[..]`), $O$ in the language | rustc, through the generated constructor call `new_<stmt_name>`; for a generic rule, through the bounds its author writes |
| native call arity $m$ and result count $n$ | rustc, through the call of the function generated for each native call |
| native call result sorts $\tau_i$ | not checked statically: a `replace` with a $\textsf{host}$ value fails the run ([`NotAnSsaValue`](../crates/kirin-rewrite/src/driver/error.rs)) |
| distinct `match_stmt!` statements match distinct statements | the matcher |

## 9. Future Work

- A pattern registry into which the derived macro functions get added to.
- Type matching (type variables, statement type schemes)
- Attributes (compile-time value fields, e.g. [`Constant::value`](../crates/kirin-constant/src/lib.rs#L14)) are not matchable yet.
- `Option` fields, and matching a `Vec` field of any length (a `_` standing for the whole list).
- Statements with body fields (`Block` or `CFG`, e.g. `scf.if`, `scf.for`): `match_stmt![..]` and
  `create![..]` have no syntax for a body, so these statements can be neither matched nor built.
- Check native call argument types at compile time. They are checked when the rule runs
  ([`NativeArgument`](../crates/kirin-rewrite/src/driver/error.rs)).
