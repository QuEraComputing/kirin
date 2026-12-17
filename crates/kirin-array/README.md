# Kirin arrays

## Dense storage

`DenseArray<V>` stores its shape in an `Arc<[usize]>` and its row-major
elements in an `Arc<Vec<V>>`. It does not depend on the `cpu` feature, so a
language can use it as an IR constant payload (text, printing, serde) with any
runtime.

Shared ownership makes cloning a snapshot or constant independent of the element
count, and a clone allocates nothing. Reshape changes the shape and retains the
buffer. An update copies the elements before writing when another handle shares
the buffer (`Arc::make_mut`). The forward evaluator reads its operand as a clone
of the SSA binding, so `array.set` always copies the buffer; it never updates
one in place. `ArrayRef` owns the shared identity of the mutable slot.
Replacing the slot is visible to all its aliases, while an earlier snapshot
keeps its old value.

`ArrayType`, `ArrayRefType`, `DenseArray`, and the operations are available
with the `cpu` feature disabled. A runtime supplies forward execution through
`ArrayEval`. With `cpu` enabled, a value domain that implements `ArrayValue`
gets the CPU evaluator; any other value domain can still implement `ArrayEval`
generically, so enabling `cpu` elsewhere in the build does not conflict.

`ArrayType`, `ArrayRefType`, and the operations are available with the `cpu`
feature disabled. `Array` holds the value operations, which are pure, and
`ArrayRefOps` holds `new_ref`, `snapshot`, and `replace`, which are not. A
language registers each dialect it needs, and its IR type implements
`HasArrayType` to project onto the array types it embeds. A runtime supplies
forward execution through `ArrayEval` for value operations and `ArrayRefEval`
for reference operations. With the `cpu` feature, which is on by default, every
value that implements `ArrayTypedValue<E>` (or `ArrayRefValue<E>`) gets the CPU
implementation of these hooks for every IR type whose element type is `E`.
Because Cargo unifies features, a different value domain should implement
`ArrayEval<I, T>` for each concrete type `T` it does not connect through
`ArrayTypedValue`: an impl generic over `T` overlaps with the CPU one while
`cpu` is enabled anywhere in the build.

When executing `array.from_elements`, the CPU interpreter first checks every
element with `ArrayTypedValue::matches_element_type`, then asks the value domain
for an optional typed factory through `ArrayTypedValue::array_factory`, given
the declared result element type. The value domain chooses the factory, so the
type enum does not depend on any interpreter value and one type can serve
several value domains. It can select `ArrayStorage::typed_factory::<T>()` using
`TryFrom<Value>` for `T` and `From<T>` for `Value`; `TryFrom` only converts the
representation. The factory gets the declared element type directly, including
for empty arrays. The CPU runtime packs the
elements into the same `DenseArray<T>` used for constants. `ArrayStorage<'a, V, E>` gives the
interpreter one handle for a concrete buffer whose Rust element type may be
erased. It exposes the shape and declared element type and can carry borrows
valid for `'a`. Dense constants can obtain the element type from `Typeof` and
pass the existing `DenseArray` to `ArrayStorage::typed` to share its elements.

An element type can also select a custom factory that returns an `ArrayStorage`
created with `from_buffer`. An `ArrayBuffer` supplies its fixed shape and
reconstructs one value at a flat index. For example, a future record buffer can
hold one child `ArrayStorage` per field and read those children with `get_flat`
to reconstruct a single record. `ArrayValue` requires shape and flat element
reads and writes, so rank, dimension, length, extraction, and
`array.set` can use specialized storage directly. `ArrayStorage::set_flat` keeps
a native buffer typed when the new element converts to `T`; otherwise the
result stores values. Other operations and references convert the buffer to a
new `DenseArray<Value>` each time and return that form. Nothing caches the
converted copy.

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
