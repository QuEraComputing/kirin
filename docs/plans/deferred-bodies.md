# Deferred bodies: nesting without recursion

## Problem

Parsing, emitting and printing a statement recursed once per nested body.
A few hundred levels of nesting overflowed a 2 MiB stack and aborted the
process, which no caller can catch. Growing the stack, or rejecting deep
input with a fixed limit, only moves the failure: the stack a level costs
depends on the language and the build profile, and a limit breaks the
print → parse round trip for valid IR.

The recursion came from one choice: the AST nested. A parsed statement held
its bodies' parsed statements, so every phase mirrored the nesting with Rust
recursion.

## Design

Bodies are deferred. Every phase walks the nesting with an explicit, heap
allocated stack, so depth costs memory, not stack.

### Parsing

- Chumsky combinators still parse everything within one statement: the
  format, operands, attributes, types and body headers (labels, block
  arguments, ports, captures).
- A body's braced statement list is captured as an `ast::Region`: its source
  span and its kind. The capture counts braces with an explicit counter.
  Parsing one statement therefore never re-enters the language parser.
- `parse_ast` is the driver. It parses the root statement, then parses each
  pending region with the language's statement parser, queueing the regions
  those statements contain. It returns `Parsed`: the root statement plus the
  content of every region, keyed by span. Errors anywhere are reported up
  front, as before.
- Region content grammars belong to the framework:
  - block: `stmt;*`
  - digraph: `stmt;* (yield names;)?`
  - ungraph: `(edge? stmt;)*`
  - ordered: `stmt* <literal tail> names`, where the literal tail comes from
    the format, as in `{{ {body:statements} return {body:yields} }}`.
- Ordered-body tails are one or more literal tokens, with no SSA name and
  not a lone `,`. The tail is the only separator between the statements and
  the yields. The driver splits the exit, `tail yields`, off the end of the
  region before parsing statements: the yields are SSA names up to the end
  and the tail holds none, so the split is exact and no statement can take
  the exit. A dialect with several exits uses one statement per exit
  keyword.

Composition is unchanged. `HasDialectParser` parses one statement of one
dialect and loses its recursive parameter; a host's parser is still a choice
over its wrapped dialects, under their namespaces. Every region is parsed
with the outermost language, so a body inside a wrapped dialect can contain
any host statement.

### Emission

`HasParserEmitIR::emit_parsed` is the driver. It emits children first, which
keeps today's scoping: a statement's bodies see the names defined before it,
and its own results become visible after its bodies.

- A dialect's `open_body(output, index, ctx)` emits the header of its
  `index`-th body (argument and port types, names, labels) and returns an
  `OpenBody` holding only IR-level data.
- The driver emits that body's statements, closes it into an IR body, and
  continues with the next.
- After the last body, the dialect's `emit_output(output, ctx, bodies)`
  builds the definition from its operands and the finished bodies.
- Each body frame owns its scope. An isolated graph's scope is a barrier
  that lookups do not cross, replacing a fresh `EmitContext`. Relaxed
  dominance is a property of the frame, and forward references are recorded
  in the scope of the graph that allows them.

### Printing

`Document::print_statement` prints the statements nested under a statement
in post order, using the IR's own walk, and memoizes their documents. A body
printer only looks up its statements.

## Consequences

- A statement is chosen from the text before its bodies, so two statements
  cannot differ only inside a body. With literal tails, each exit keyword is
  its own statement.
- `FunctionDefinition::<L>::parse` returns the symbol and the parse; it is
  no longer a `HasParser`, whose regions would be parsed with the wrong
  language.
- `Parsed` equality is structural, like `Spanned`: a region compares by
  kind and its content in parse order.
- No crate grows the stack; chumsky's `stacker` feature is off.
- ASTs no longer carry the host language: `FooAST<'t, ..>` without
  `__Language`, and `HasDialectParser::Output` without a type parameter.
- `HasDialectEmitIR` loses its recursive callback.
- Handwritten parsers capture bodies with the region combinators instead of
  threading a recursive handle.
- Parse time is linear in the text, however deeply it nests. Lexing
  records each `{`'s matching `}`, and each parse sees its own tokens with
  the bodies nested in them folded to their two braces, at their original
  positions. A region capture then spans the same text but finds its end in
  one step, so every token is read a constant number of times: 8,000 levels
  parse in 15 ms in a release build, where rescanning took 3.9 s.
- Two kinds of group are parsed in place by their statement, so they are
  not folded; the bodies inside them are. A CFG's blocks open with a block
  label, and a callable's tagged body opens with `block`, `digraph` or
  `ungraph`; both end with a body's `}`. A body never ends with `}`, as its
  statements end with `;` and an ordered body with its yields, so no body
  is kept, every group inside a kept one is folded, and keeping costs one
  scan of the group. Keeping is always exact. A CFG written with `;` after
  its last block, which the printer never emits, is folded and takes the
  exact parse.
- Folding assumes braces delimit bodies, and a derived statement format
  may write `{{`/`}}` only right around a body projection. A
  `#[chumsky(value)]` record has no bodies, and its `{{`/`}}` need only
  pair up, each optional section on its own: the record can be a field of
  a statement inside a body, and a lone brace would hide the body's end
  from the brace count. Its paired braces are folded like a body and not
  captured, so a parse that reads them takes the exact parse below, at a
  cost that grows with nesting. Each parse checks that every group it
  folded was captured as a body or lies inside one; if one was not, or
  the parse errors, the whole source is parsed again without folding,
  which is exact, so errors are reported exactly as before. A
  parser that reads braces in place, such as a type `record {i32}`, still
  parses, at the old quadratic cost when it nests.
- The check cannot see a handwritten parser that reads into a group and
  still succeeds on its folded form: one that looks ahead into a body it
  captures, or one that reads braces in place, is tried before a body
  capture of the same group, and rejects the folded `{ }`. Such a parser
  sees the folded group. Derived parsers never read into a group they do
  not capture.
- Module text pairs its members' brackets with a stack on the heap rather
  than a recursive token tree, so a deeply nested member costs no stack
  either.
