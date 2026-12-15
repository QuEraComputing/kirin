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
   values unresolved. Either way the stage comes back holding what was
   built, with any failing value as an empty slot, which lookups treat as
   absent. A panic also puts the stage back, then resumes.
3. **Sealed slots.** Each `Arena` records how many slots the mirrors cover
   (`seal`, called whenever mirrors are installed), and whether any of them
   has been mutably borrowed since (`get_mut`, `IndexMut`, `iter_mut`,
   `delete` and `gc` record it).
4. **Incremental derivation.** `Since::incremental` decides where the
   end-of-session derivation starts. It starts past the sealed slots when none
   of the six mirrored arenas was written below its seal, every new statement
   sits in a new block or graph (or a module, or nowhere), and every new block
   sits in a new CFG (or a statement, or nowhere). Otherwise it starts at
   zero: a full derivation. Each mirror scans only the new slots, and an older
   value or block gains new uses or predecessors in place.
5. **Dangling references are rejected.** The derivation's findings end the
   session too: an operand or graph yield naming a value that is not live,
   a successor (also on a detached terminator) naming a block that is not
   live, or a parent naming a container that is not live, each reported in
   `FinalizeError::MalformedIR`. The incremental derivation finds them in
   what the session added. A stage left with a finding is unsealed, because
   a reference past the end of an arena may name an item a later session
   allocates, and only a full derivation revisits the older item holding
   it. So every later session derives in full, costing the size of the
   stage, and reports the finding again, until the reference resolves or
   its holder is removed.
6. **Discarding a failed attempt.** `BuilderStageInfo::checkpoint` marks
   where the SSA, statement, block, CFG and graph arenas end, and
   `discard_since` tombstones everything allocated after it, at the cost of
   what it discards. The parsers wrap each statement emission in one: a
   failed emission may have created a statement reading a forward reference
   that was never defined, and left in the stage that statement would fail
   the check of every later session. Only allocations are undone; an older
   item the attempt changed keeps its change.
7. **Same result.** Under those conditions an older container's mirror
   cannot change, and new statements and graphs come after older ones in
   arena order, so inserting an older value's new statement uses before its
   graph yields, and appending its new yields and predecessors, gives the list
   a full derivation gives. `tests/incremental_finalize.rs` checks this
   against a full derivation over random sessions, both paths included.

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
reference check: on a stage that holds a dangling reference they return
`FinalizeError::MalformedIR`. `Program::staged_function` reports it as
`ProgramStagedError::Finalize`, `PendingModule::attach` returns it, and the
function-text parser turns it into a `FunctionParseError`. The parsers
discard a failed emission (design item 6), so a parse error does not leave
such a reference behind.

## Costs

A `with_builder` call costs what it builds: moving the arenas, checking and
appending the layer, and deriving the new slots, plus one insertion per new
use of an older value. A session that changes older IR, or a stage edited by a
`Rewriter` since it was last finalized, pays for a full derivation once. A
stage left holding a dangling reference pays for a full derivation at the
end of every session until the reference is repaired.

## API breaks and migration

- `StageInfo::with_builder` returns `Result<R, FinalizeError>`. Use
  `try_with_builder` for a session that returns a `Result` whose error
  converts from `FinalizeError`. `EmitError` gains a `Finalize` variant, and
  `ChumskyError` and `FunctionParseError` convert from `FinalizeError`.
- `BuilderStageInfo::ssa_arena()` and `ssa_arena_mut()` are gone. Use
  `ssa_info(id)`, `ssa_infos()`, `ssa_mut(id)`, `new_ssa_mut(id)` and
  `next_ssa_id()`.
- `BuilderStageInfo::ssa()` takes the type as optional (`maybe_ty`), so a
  value can be created without one; ending the session reports it if it is
  still untyped.
- `PendingModule::attach` returns `Result<Module, FinalizeError>`, and
  `ProgramStagedError` gains a `Finalize` variant.
- `BuilderStageInfo::checkpoint` and `discard_since` (with the `Checkpoint`
  type) are new.
- `StageInfo`, `SSAInfo` and their serialized form are unchanged.
