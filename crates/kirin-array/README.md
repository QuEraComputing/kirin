# Kirin arrays

## CPU storage

`DenseArray<V>` uses `ndarray::ArcArray<V, IxDyn>` behind the default `cpu`
feature. `IxDyn` lets the same Rust value type represent any rank. The array's
shape and strides describe a contiguous row-major buffer.

Shared ownership makes cloning a snapshot or constant independent of the element
count. Reshape changes the shape and strides while retaining the buffer.
`array.set` and the other updates are functional: they copy the buffer whenever
another value shares it. In the interpreter, reading an operand clones the value
out of its environment slot, so the slot always shares the buffer and every
`array.set` costs O(n). A loop that writes n elements one at a time costs
O(n^2). `ArrayRef` owns the shared identity of the mutable slot. Replacing the
slot is visible to all its aliases, while an earlier snapshot keeps its old
value.

`ArrayD` is useful for constructing a buffer, but cloning it copies the elements.
`ArrayView` and `ArrayViewMut` are useful as temporary kernel arguments because
they borrow the owner's buffer. `CowArray` can borrow or uniquely own its data,
so any borrowed array still has to keep its owner alive. `ArcArray` lets each
snapshot own a share of the buffer independently.

`ArrayType`, `ArrayRefType`, and the operations are available with the `cpu`
feature disabled. `Array` holds the value operations, which are pure, and
`ArrayRefOps` holds `new_ref`, `snapshot`, and `replace`, which are not. A
language registers each dialect it needs. A runtime supplies forward execution
through `ArrayEval` for value operations and `ArrayRefEval` for reference
operations. With the `cpu` feature, which is on by default, every value that
implements `ArrayTypedValue<T>` (or `ArrayRefValue<T>`) gets the CPU
implementation of these hooks for that `T`. Because Cargo unifies features, a
different value domain should implement `ArrayEval<I, T>` for each concrete
type `T` it does not connect through `ArrayTypedValue<T>`: an impl generic over
`T` overlaps with the CPU one while `cpu` is enabled anywhere in the build.

When executing `array.from_elements`, the CPU interpreter asks the declared
result element type for an optional typed factory. The language can select
`ArrayStorage::typed_factory::<T>()` using `TryFrom<Value>` for `T` and
`From<T>` for `Value`. The `derive` feature exposes `ArrayElementType` for
generating this mapping from `#[array(value = Value)]` on an enum and
`#[array(native = T)]` on its typed variants. The factory gets the declared
element type directly, including for empty arrays. The CPU runtime packs the
elements into the same `DenseArray<T>` used for constants. `ArrayStorage<'a, V, E>` gives the
interpreter one handle for a concrete buffer whose Rust element type may be
erased. It exposes the shape and declared element type and can carry borrows
valid for `'a`. Dense constants can obtain the element type from `Typeof` and
pass the existing `DenseArray` to `ArrayStorage::typed` to share its elements.

An element type can also select a custom factory that returns an `ArrayStorage`
created with `from_buffer`. An `ArrayBuffer` supplies its fixed shape and
reconstructs one value at a flat index. For example, a future record buffer can
hold one child `ArrayStorage` per field and read those children with `get_flat`
to reconstruct a single record. `ArrayValue` exposes shape and flat element
reads to the evaluator so rank, dimension, length, and extraction can use
specialized storage directly. Other operations and references convert the
buffer to a new `DenseArray<Value>` each time and return that form. Nothing
caches the converted copy.

## Constants in Kirin text

A language can register `Constant<DenseArray<V>, LangType>` alongside its scalar
`Constant` variants. Both use the `constant` keyword. The existing operation
uses the `HasParser` implementation on `DenseArray<V>`, which delegates to `V`
for each element. Printing likewise delegates to each element's `PrettyPrint`.

```kirin
%scalar = constant 7 -> i64;
%inferred = constant dense<[2, 2], [1, 2, 3, 4]>;
%matrix = constant dense<[2, 2], [1, 2, 3, 4]> -> array<2x2xi64>;
```

The first list in `dense` is the concrete shape. The second is the flat row-major
element list. The payload parser rejects a count that disagrees with the shape
or an element that fails its parser. The language supplies `Typeof<LangType>` for
the Rust builder and a conversion from the payload to its interpreter value.

`Constant::new` and unannotated text both derive the SSA result type from
`value.type_of()`. The parser resolves the payload against an explicit type with
`Typeof::resolve_annotation` and keeps the annotation when it is compatible.
The array test language accepts dynamic extents such as `array<?x2xi64>` for
the matrix above. It rejects a conflicting static extent, rank, or element type.
Printing includes the resolved SSA type in either form.
