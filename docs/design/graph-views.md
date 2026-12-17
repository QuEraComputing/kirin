# Borrowing graph bodies and choosing when to store topology

**Draft.** A consumer that wants one operand, a successor or the two
endpoints of a wire should be able to ask the graph body directly. Callers
that repeatedly scan all edges or run petgraph algorithms can still benefit
from a retained adjacency graph. The choice belongs to a body. The four
variants of `Body` are unchanged.

## Using the view

A graph handle and a stage give a read-only view. Lookup returns `None` for
an absent or erased graph. The borrow prevents mutation during the walk.
The view exposes the existing `GraphInfo` accessors, including `nodes()`,
`members()`, `edge_ports()`, `capture_ports()` and directed `yields()`.

```rust
let view = graph.view(&stage).expect("live DiGraph");
for reader in view.nodes() {
    for (slot, value) in view.inputs(reader).enumerate() {
        // Includes external inputs. Only local results have a local producer.
        let source = view.producer(value);
        println!("{source:?} -> {reader:?}[{slot}] via {value}");
    }
}
```

`predecessors(node)` walks local definitions in operand order.
`successors(node)` follows the node's declared results through their use
lists. Repeated slots count separately. `consumers(value)` returns local
`(node, operand_index)` pairs in use-list order, which can change after an
edit. This excludes graph yields, nested bodies and reads in other graphs.
`edges()` yields one `(producer, consumer, value)` per internal operand slot.
A cyclic graph is fine for these queries. No schedule is computed.

```rust
let view = graph.view(&stage).expect("live UnGraph");
for wire in view.wires() {
    for (node, slot) in view.endpoints(wire) {
        println!("{wire} touches {node:?}[{slot}]");
    }
}
```

`wires()` includes boundary edge ports and the results of `edge_statements()`,
even unused ones. Capture ports can have consumers but are never wires.
`endpoints` includes both slots of a self-loop. Exactly two slots produce an
unordered `(node, node, wire)` in `edges()`. During an edit a third endpoint is
observable even though it makes the IR invalid. Finalization and
`verify_derived` still reject such a wire.

## Storage and migration

```rust
let graph = builder.digraph().without_topology()
    .node(producer).node(user).yield_value(result).new();
let stage = builder.finalize().unwrap();
let view = graph.view(&stage).unwrap();
assert!(view.graph().is_none());
let topology = view.materialize();
let order = petgraph::algo::toposort(topology.as_ref(), None).unwrap();
let schedule: Vec<_> = order.into_iter().map(|i| topology[i]).collect();
```

* Builders retain the petgraph by default. `without_topology()` on either
  graph builder omits its node and edge allocations. The member map, role
  per member, SSA records, uses and space for an optional graph header
  remain. The interpreter can still schedule directed bodies through
  `materialize()`. This borrows retained topology or constructs a temporary
  graph and node map, without installing a cache. Keep the result for
  repeated algorithms. Temporary indices belong only to that result.
* `GraphInfo::graph()` now returns `Option<&StableGraph<...>>`.
  `GraphMember::Node` carries an `Option<NodeIndex>`. Use `is_node(stmt)` for
  membership and `member_index(stmt)` for dense, borrow-scoped scratch
  arrays. The rewrite driver's dead-code cleanup uses both member order and
  `predecessors` without allocating a temporary predecessor vector.
* Both modes maintain membership and uses and report the same logical
  topology events. A deep copy inherits its source's policy. Rewriter
  allocation of a fresh body and text parsing currently choose the default.
  JSON preserves the choice. Binary serde compatibility with older versions
  is untested and the new option tags may change the encoding.
* Verification always checks members, roles, assigned or absent indices,
  uses and wire degrees. Only retained graphs require deriving the expected
  edge list and comparing it with stored adjacency. Undirected verification
  still groups wire endpoints, and undirected rewrites still take endpoint
  snapshots for change events. The view relies on valid IR. Use
  `verify_derived` at pass boundaries.

## Benchmark

Run `cargo +1.98.0 bench --locked -p kirin-ir --bench graph_views --no-run`
then run the reported executable with `taskset -c 6` on Linux. It emits
raw CSV in nanoseconds. The workload uses a directed chain of N operands
or an undirected ring of N two-ended wires. Redirect every fourth node's
first operand to a spare value and restore it, making N/2 individual
`Rewriter::replace_operand` calls.

Each trial times fixture construction, finalization, rewrites including
events, `verify_derived`, one complete edge scan into a vector and cleanup.
An independent check derives the expected triples from the chain or ring
formula and compares sorted results outside the timer. A balanced Latin
square and its reverse vary both run position and previous mode.

| Mode | Stored petgraph | Edge scan |
| --- | --- | --- |
| Stored | Yes | Read petgraph directly |
| Borrowed | Yes | Borrow via `view.materialize()`, then the same petgraph scan |
| StoredView | Yes | Traverse SSA via `view.edges()` |
| OmittedView | No | Traverse SSA via `view.edges()` |
| Temporary | No | Build via `view.materialize()`, scan and drop the temporary |

Median total milliseconds, 30 paired trials after ten warm-ups, Rust 1.98.0
release profile on AMD EPYC 9R14 CPU 6. The final column isolates omission
while keeping the query identical. It gives the median paired
OmittedView/StoredView ratio with a 95% bootstrap interval (5,000 resamples,
seed 42).

| Workload | Stored | Borrowed | StoredView | OmittedView | Temporary | Omission ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Chain 256 | 0.123 | 0.123 | 0.131 | 0.098 | 0.107 | 0.752 [0.746, 0.755] |
| Chain 4096 | 3.088 | 3.099 | 3.261 | 2.539 | 2.677 | 0.775 [0.772, 0.787] |
| Chain 16384 | 13.45 | 13.61 | 14.36 | 10.59 | 11.19 | 0.740 [0.733, 0.745] |
| Ring 256 | 0.228 | 0.229 | 0.240 | 0.214 | 0.224 | 0.887 [0.880, 0.894] |
| Ring 4096 | 3.726 | 3.676 | 3.988 | 3.515 | 3.831 | 0.884 [0.874, 0.903] |
| Ring 16384 | 24.65 | 24.69 | 25.91 | 23.64 | 24.68 | 0.909 [0.898, 0.912] |

At 16,384 edges, phase medians and total p95 in milliseconds were as follows.
Medians of individual phases need not add to the median total.

| Workload and mode | Build | Finalize | Edit | Verify | Scan | Drop | Total p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chain Stored | 4.469 | 2.119 | 0.771 | 5.184 | 0.041 | 0.876 | 14.438 |
| Chain StoredView | 4.458 | 2.119 | 0.775 | 5.200 | 0.870 | 0.883 | 15.367 |
| Chain OmittedView | 4.441 | 1.168 | 0.585 | 2.879 | 0.859 | 0.672 | 11.327 |
| Chain Temporary | 4.417 | 1.162 | 0.587 | 2.882 | 1.452 | 0.687 | 12.218 |
| Ring Stored | 7.974 | 4.917 | 2.177 | 8.137 | 0.039 | 1.513 | 28.128 |
| Ring StoredView | 7.901 | 4.944 | 2.186 | 8.134 | 1.200 | 1.509 | 30.036 |
| Ring OmittedView | 8.025 | 4.590 | 2.058 | 6.211 | 1.332 | 1.397 | 26.786 |
| Ring Temporary | 7.988 | 4.574 | 2.070 | 6.165 | 2.380 | 1.436 | 27.992 |

Borrowing stored topology cost about the same as direct access. The paired
scan ratios at 16,384 were 1.011 [0.996, 1.023] and 0.999 [0.988, 1.015].
**Full SSA scans were much slower** than reading retained adjacency, about
21× on the chain and 31× on the ring with the same storage. The test
dialect allocates short vectors for operand and result iterators. Omission
saved enough in finalization, editing and verification to offset one such
scan. Repeated scans may favor retaining adjacency. Temporary materialization
gave little advantage on the ring.

Separate probes with `stats_alloc` 0.1.10 and `peak_alloc` 0.3.0 on the
largest fixtures measured live heap bytes after finalization and peak
heap through the scan, including fixture data. The same SSA scan was used.

| Shape and mode | Live bytes | Peak bytes | Allocation calls | Reallocations |
| --- | ---: | ---: | ---: | ---: |
| Chain StoredView | 11,207,632 | 15,303,840 | 163,885 | 205 |
| Chain OmittedView | 9,896,912 | 12,518,528 | 131,110 | 144 |
| Ring StoredView | 15,467,344 | 21,857,288 | 213,074 | 220 |
| Ring OmittedView | 14,549,840 | 20,874,248 | 213,067 | 160 |

## Review questions

* Should parsing and fresh rewriter bodies inherit a stage preference or
  should each creation site choose independently?
* Should full edge scans use stored adjacency automatically when available?
  That would change iteration order. Slot-aware queries would still need SSA.
* Which clients need a persistent node index across edits, and which could
  instead hold a temporary graph for one analysis?
