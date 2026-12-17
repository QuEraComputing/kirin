# Incremental `with_builder`

## Problem

`StageInfo::with_builder` lent a stage to a builder by converting its whole
SSA arena into `BuilderSSAInfo`, and took it back by converting the arena
again and deriving every mirror (uses, predecessors, block bodies, CFG block
lists, graph topology) over the whole stage. Each call cost the size of the
stage. The program parser calls it about three times per function, so
parsing a program was quadratic in its number of functions. It also turned
any value left without a type into a tombstone, and gave an unresolved value
a made-up kind, without saying so.

## Design

1. **Two SSA tiers.** `StageInfo` keeps `Arena<SSAValue, Option<SSAInfo<L>>>`,
   whose values have a type and a resolved `SSAKind`. A builder made from a
   stage borrows that arena unchanged and puts the values it creates in a
   layer of `BuilderSSAInfo<L>`, numbered after the arena's slots
   (`builder/ssas.rs`). Reading goes through `ssa_info`, which returns an
   `SSARef` of either tier. Writing goes through `ssa_mut`, whose `SSAMut`
   gives an existing value only a type or a resolved kind, or through
   `new_ssa_mut`, which reaches only the layer, the one place a placeholder
   kind or a missing type can live. So finished IR can never hold a
   placeholder, by type.
2. **Explicit end-of-session check.** Ending a session checks only the layer:
   every new value is resolved, is not a `Test` placeholder, and has a type.
   `with_builder` returns `Result<R, FinalizeError>` naming the first value
   that fails; `try_with_builder` takes a fallible session and returns its
   own error first, since a session that stopped part way may well leave
   values unresolved. A failed session is undone (design item 6), and so is
   one that panics, before the panic resumes, whether the panic comes from
   the closure or from dialect code run while the session is checked.
3. **Sealed slots.** Each `Arena` records how many slots the mirrors cover
   (`seal`, called whenever mirrors are installed), and whether any of them
   has been mutably borrowed since (`get_mut`, `IndexMut`, `iter_mut`,
   `delete` and `gc` record it). Module membership is mirrored nowhere, so
   attaching a detached statement to a module writes it through
   `get_mut_unmirrored`, which records the prior value for rollback but
   leaves the seal unwritten: program text creates each module in a session
   after the one that emitted its members, and stays incremental. Likewise
   no mirror reads a value's type, so `ssa_mut(v).set_ty(..)` on an older
   value leaves the seal unwritten; `set_kind` marks it written, since graph
   topology reads which statement a value is a result of. Sealing also
   stamps all six mirrored arenas (SSA values, statements, blocks, CFGs,
   digraphs, ungraphs) with one process-unique derivation number. A clone
   keeps its arena's number, so a clone of a whole stage stays incremental;
   arenas put together from different stages, or from copies taken at
   different times (`*stage = other_arenas` through `DerefMut`, or
   `mem::swap` of two stages' `StageArenas`), carry different numbers.
4. **Incremental derivation.** `Since::incremental` decides where the
   end-of-session derivation starts. It starts past the sealed slots when one
   derivation sealed all six mirrored arenas, none of them was written below
   its seal, every new statement
   sits in a new block or graph (or a module, or nowhere), and every new block
   sits in a new CFG (or a statement, or nowhere). Otherwise it starts at
   zero: a full derivation. Each mirror scans only the new slots, and an older
   value or block gains new uses or predecessors in place.
5. **Dangling references are rejected.** The derivation's findings end the
   session too: an operand or graph yield naming a value that is not live,
   a successor (also on a detached terminator) naming a block that is not
   live, a parent naming a container that is not live, a body (block, CFG
   or graph) whose parent statement is not live, or a value whose kind
   names a statement, block or graph that is not live as its owner, each
   reported in `FinalizeError::MalformedIR`. The incremental derivation finds them in
   what the session added, and the session is undone, so no stage keeps a
   dangling reference a later session would have to look for.
6. **All-or-nothing sessions.** A session that fails (the closure of
   `try_with_builder` returns `Err`, the end-of-session check fails, or the
   closure panics) is rolled back: the stage is exactly as it was before
   the call. Each arena, the symbol table and the module index keep a stack
   of *frames* (`arena/journal.rs`, `builder/session.rs`). A frame records
   the arena's length, its seal, and, the first time a slot older than the
   frame is mutably borrowed, that slot's prior value; `get_mut` (and so
   `IndexMut` and `delete`) records it, and `iter_mut` records every older
   slot. Rolling back truncates each arena to its length, which also
   restores the next ids, and puts back the recorded values and the seal,
   so the derived metadata of older items is restored with them and the
   next session takes the incremental path again. A successful session
   drops its frames before the mirrors are installed. Both cost what the
   session did, not the size of the stage. `BuilderStageInfo::savepoint`
   opens a nested frame inside a session (or on a builder that is not in
   one): `rollback_to` undoes what was done since, and `release` keeps it
   while the enclosing frame can still undo it. Each frame has a serial
   unique within the process (from a static counter, which each thread
   draws from in blocks, so the parser's per-statement savepoints rarely
   touch it; an unrelated builder never shares one, and
   a clone of an arena, the symbol table, the module index or a whole stage
   carries no open frames: it is a fresh copy of the current state, so a
   failed session on it undoes only itself), and a `Savepoint` carries its
   frame's, so one that was closed, or taken in another session or on
   another builder, is rejected rather than
   undoing whatever frame is open at its depth. Since the frames live
   inside the arenas and the symbol table, `BuilderStageInfo` dereferences
   to `StageArenas` only immutably and its `symbol_table_mut` returns an
   append-only `SymbolTableMut`: a session cannot replace or swap out the
   storage that undoes it. Nor can it replace the builder as a whole
   (`mem::take(b)`, `*b = ..`, `mem::swap(b, ..)`), which would take the IR
   and its frames with the old value: the closure is lent a `Builder<'_, L>`
   handle, not a `&mut BuilderStageInfo<L>`. The handle has the builder's
   methods (each forwards to the method of the same name) and dereferences
   to it only immutably; it has no `Default` or public constructor, and its
   lifetime keeps handles of other sessions, or of builders made in the
   session, from being swapped or assigned in. Even a handle replaced some
   other way only points the closure elsewhere, while the session's builder
   stays where `with_builder` put it. As a backstop, the session's outermost
   frame is a savepoint, so ending the session checks in constant time that
   it is still open at its depth on the builder it finds (ending a session
   closes only that frame and the frames opened inside it); if not, it panics,
   or, if the closure was already panicking, resumes that panic, and the
   stage is left empty, since nothing can restore it. The parsers wrap each
   statement emission in a savepoint, so a failed emission leaves no
   statement reading a forward reference that was never defined, even on a
   builder that is not in a session; the names that emission bound to the
   values and blocks it created are forgotten with them. Ids carry no
   generation, so an id obtained inside undone work must not be used
   afterwards: rolling back hands it out again. `with_builder`,
   `try_with_builder` and `rollback_to` say so under `# Hazards`. Keeping
   rolled-back slots as tombstones would keep ids unique, but a failed
   session would then leave the stage larger than before.
7. **Same result.** Under those conditions an older container's mirror
   cannot change, and new statements and graphs come after older ones in
   arena order, so inserting an older value's new statement uses before its
   graph yields, and appending its new yields and predecessors, gives the list
   a full derivation gives. `tests/incremental_finalize.rs` checks this
   against a full derivation over random sessions, both paths included, and
   `derived/since_tests.rs` checks that sessions adding IR to a stage of ten
   thousand blocks derive only what they add.

Checked `finalize()` still validates every value the builder created and
derives everything, reporting malformed IR.

## Why the callers fit the layer

Every place that makes a value unresolved or leaves it untyped acts on a value
created in the same session: block-argument, port and capture placeholders;
results resolved by `statement().new()`; and the parser's forward references,
created and bound within one emission. The `Rewriter`'s `new_result`, deep
copy and inlining work on a finalized `StageInfo`, not a builder. Sessions
that only create a staged function, a specialization or a module create no
values, so their SSA check cannot fail, but they still end with the
reference check. `Program::staged_function` reports a failure as
`ProgramStagedError::Finalize`, `PendingModule::attach` returns it, and the
function-text parser turns it into a `FunctionParseError`. Since a failed
session is undone (design item 6), a stage never holds a reference a
session rejected.

## Costs

A `with_builder` call costs what it builds: moving the arenas, checking and
appending the layer, and deriving the new slots, plus one insertion per new
use of an older value. A session that changes older IR, or a stage edited by a
`Rewriter` since it was last finalized, pays for a full derivation once. A
session records the prior value of each older item it writes, once, and a
failed session costs what it did to undo; afterwards the stage is sealed as
before, so later sessions still cost what they build.

Known limits: `ParseStatementText::parse_statement` seeds its emit context
with every named value of the stage, so parsing one statement at a time
still costs the size of the stage per call. Resolving names on demand would
need a name index kept on the stage. Recording an older slot clones the
whole item, even for a write of a few fields; the clone is shallow (bodies
are ids), and each slot is recorded at most once per frame.

## API breaks and migration

- `StageInfo::with_builder` returns `Result<R, FinalizeError>`. Use
  `try_with_builder` for a session that returns a `Result` whose error
  converts from `FinalizeError`: `with_builder` ignores what its closure
  returns, so an `Err` from it keeps what the closure built. `EmitError` gains a `Finalize` variant, and
  `ChumskyError` and `FunctionParseError` convert from `FinalizeError`.
- `BuilderStageInfo::ssa_arena()` and `ssa_arena_mut()` are gone. Use
  `ssa_info(id)`, `ssa_infos()`, `ssa_mut(id)`, `new_ssa_mut(id)` and
  `next_ssa_id()`.
- `BuilderStageInfo::untyped_ssa()` creates a value without a type (a
  forward reference, or a result whose definition sets its type later);
  ending the session reports it if it is still untyped. `ssa()` still
  requires the type.
- `PendingModule::attach` returns `Result<Module, FinalizeError>`, and
  `ProgramStagedError` gains a `Finalize` variant (and converts from
  `FinalizeError`).
- A session that fails, or panics, is undone rather than leaving what it
  built in the stage.
- `with_builder` and `try_with_builder` lend the closure a `&mut
  Builder<'_, L>` instead of a `&mut BuilderStageInfo<L>`. Closures that call
  builder methods on it compile unchanged; a function the closure passes it
  to takes `&mut Builder<'_, L>` (a type rename), or `&mut impl
  AsBuildStage<L>` if it is also called with an owned builder, which lends a
  handle with `BuilderStageInfo::builder()`. `AsBuildStage::as_build_stage`
  returns a `Builder<'_, L>` by value; derive-generated constructors already
  take `&mut impl AsBuildStage<L>`, so callers do not change. A generic
  function over `impl AsBuildStage<L>` passed by name to `with_builder` must
  now be wrapped in a closure (`|b| rule(b)`), since the handle's lifetime
  makes the session closure higher-ranked. `EmitContext::stage` is a
  `Builder<'a, L>`, and `EmitContext::new` takes either kind of builder.
- `BuilderStageInfo::savepoint`, `rollback_to` and `release` (with the
  `Savepoint` type) are new.
- `BuilderStageInfo` no longer implements `DerefMut<Target = StageArenas>`.
  It has its own `set_name`, `set_stage_id` and `set_staged_name_policy`,
  and its `symbol_table_mut` returns a `SymbolTableMut`, which interns and
  reads but cannot be assigned over.
- `StageInfo`, `SSAInfo` and their serialized form are unchanged.
