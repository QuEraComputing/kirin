# Kirin arrays

## CPU storage

`DenseArray<V>` uses `ndarray::ArcArray<V, IxDyn>` behind the default `cpu`
feature. `IxDyn` lets the same Rust value type represent any rank. The array's
shape and strides describe a contiguous row-major buffer.

Shared ownership makes cloning a snapshot or constant independent of the element
count. Reshape changes the shape and strides while retaining the buffer. An
update copies the elements before writing when another handle shares the
buffer. The forward evaluator reads its operand as a clone of the SSA binding,
so `array.set` always copies the buffer; it never updates one in place.
`ArrayRef` owns the shared identity of the mutable slot. Replacing the slot is visible to all its
aliases, while an earlier snapshot keeps its old value.

`ArrayD` is useful for constructing a buffer, but cloning it copies the elements.
`ArrayView` and `ArrayViewMut` are useful as temporary kernel arguments because
they borrow the owner's buffer. `CowArray` can borrow or uniquely own its data,
so any borrowed array still has to keep its owner alive. `ArcArray` lets each
snapshot own a share of the buffer independently.

`ArrayType`, `ArrayRefType`, and the operations are available with the `cpu`
feature disabled. A runtime supplies forward execution through `ArrayEval`.

When executing `array.from_elements`, the CPU interpreter first checks every
element with `ArrayRefValue::matches_element_type`, then asks the value domain
for an optional typed factory through `ArrayRefValue::array_factory`, given the
declared result element type. The value domain chooses the factory, so the type
enum does not depend on any interpreter value and one type can serve several
value domains. It can select `ArrayStorage::typed_factory::<T>()` using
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
reconstructs one value at a flat index. For example, `kirin-struct`'s
`StructBuffer` (feature `array`) holds one child array per field and reads those
children with `get_flat` to reconstruct a single record; a value domain returns
`StructBuffer::factory()` from `array_factory` for record element types, and
each field's column uses the factory the domain selects for the field type.
`ArrayValue` exposes shape and flat element reads and writes to the evaluator
so rank, dimension, length, extraction, and `array.set` can use specialized
storage directly. `ArrayStorage::set_flat` keeps a native buffer typed when the
new element converts to `T`; otherwise the result stores values. Other
operations and references use the `DenseArray<Value>` compatibility path.
`ArrayValue::as_array` returns a `Cow`, so that path builds a temporary copy of
a typed buffer and does not keep it.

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
`value.type_of()`. The parser validates an explicit type with
`Typeof::is_type_compatible` and keeps the annotation when it is compatible.
The default accepts every annotation, so only a value type that overrides it
rejects one; `DenseArray<i64>` in the test language does.
The array test language accepts dynamic extents such as `array<?x2xi64>` for
the matrix above. It rejects a conflicting static extent, rank, or element type.
Printing includes the resolved SSA type in either form.
