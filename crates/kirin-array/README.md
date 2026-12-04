# Kirin arrays

## CPU storage

`DenseArray<V>` uses `ndarray::ArcArray<V, IxDyn>` behind the default `cpu`
feature. `IxDyn` lets the same Rust value type represent any rank. The array's
shape and strides describe a contiguous row-major buffer.

Shared ownership makes cloning a snapshot or constant independent of the element
count. Reshape changes the shape and strides while retaining the buffer. An
update can reuse a uniquely owned buffer. When another snapshot shares that
buffer, the update copies the elements before writing. `ArrayRef` owns the
shared identity of the mutable slot. Replacing the slot is visible to all its
aliases, while an earlier snapshot keeps its old value.

`ArrayD` is useful for constructing a buffer, but cloning it copies the elements.
`ArrayView` and `ArrayViewMut` are useful as temporary kernel arguments because
they borrow the owner's buffer. `CowArray` can borrow or uniquely own its data,
so any borrowed array still has to keep its owner alive. `ArcArray` lets each
snapshot own a share of the buffer independently.

`ArrayType`, `ArrayRefType`, and the operations are available with the `cpu`
feature disabled. A runtime supplies forward execution through `ArrayEval`.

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
The array test language accepts dynamic extents such as `array<?x2xi64>` for
the matrix above. It rejects a conflicting static extent, rank, or element type.
Printing includes the resolved SSA type in either form.
