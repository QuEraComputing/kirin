use kirin::prelude::*;

/// Structural array operations. Invalid runtime indices and shapes are
/// observable, so checked operations cannot be discarded as pure.
///
/// Only the operations that carry a `ty` operand (`new_ref`, `snapshot`,
/// `from_elements`, `reshape`) check their result against it at runtime. The
/// `-> {result:type}` annotation of every other operation is recorded in SSA
/// but not checked by the interpreter, so a pass must not trust its static
/// extents without verifying them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[non_exhaustive]
#[kirin(builders, type = T)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Array<T: CompileTimeValue + PrettyPrint> {
    /// Allocate a fresh reference with the given element and shape contract.
    #[chumsky(format = "$new_ref {initial} -> {ty}")]
    NewRef {
        initial: SSAValue,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    /// Read the current array without changing the shared reference.
    #[chumsky(format = "$snapshot {reference} -> {ty}")]
    Snapshot {
        reference: SSAValue,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    /// Replace the current array for every alias of the reference.
    #[chumsky(format = "$replace {reference}, {contents}")]
    Replace {
        reference: SSAValue,
        contents: SSAValue,
    },
    /// Construct from row-major elements using the static result shape.
    #[chumsky(format = "$from_elements [[{elements}]] -> {ty}")]
    FromElements {
        elements: Vec<SSAValue>,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    /// Change the shape while preserving row-major element order.
    /// Extent operands fill the dynamic axes of the result type in order.
    #[chumsky(format = "$reshape {source}[ shape({dynamic_extents})] -> {ty}")]
    Reshape {
        source: SSAValue,
        dynamic_extents: Vec<SSAValue>,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    #[kirin(pure)]
    #[chumsky(format = "$rank {source} -> {result:type}")]
    Rank {
        source: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$dim {source}, {axis} -> {result:type}")]
    Dim {
        source: SSAValue,
        axis: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$len {source} -> {result:type}")]
    Len {
        source: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$extract {source}[[{indices}]] -> {result:type}")]
    Extract {
        source: SSAValue,
        indices: Vec<SSAValue>,
        result: ResultValue,
    },
    #[chumsky(format = "$set {source}[[{indices}]], {value} -> {result:type}")]
    Set {
        source: SSAValue,
        indices: Vec<SSAValue>,
        value: SSAValue,
        result: ResultValue,
    },
    /// Slice one axis with Python's signed step and optional bounds.
    /// The axis is static, so a type rule knows which extent changes.
    #[chumsky(
        format = "$slice {source}, axis {axis}[, start {start}][, stop {stop}], step {step} -> {result:type}"
    )]
    Slice {
        source: SSAValue,
        axis: usize,
        start: Option<SSAValue>,
        stop: Option<SSAValue>,
        step: SSAValue,
        result: ResultValue,
    },
    /// Read a fixed-size window on one static axis, with checked bounds.
    #[chumsky(format = "$window {source}, axis {axis}, {start}, {size} -> {result:type}")]
    Window {
        source: SSAValue,
        axis: usize,
        start: SSAValue,
        size: SSAValue,
        result: ResultValue,
    },
    /// Select the positions in `indices` along one static axis.
    #[chumsky(format = "$take {source}, axis {axis}, {indices} -> {result:type}")]
    Take {
        source: SSAValue,
        axis: usize,
        indices: SSAValue,
        result: ResultValue,
    },
    /// Replace a clipped contiguous range in a rank-one array.
    #[chumsky(format = "$splice {source}, {start}, {stop}, {replacement} -> {result:type}")]
    Splice {
        source: SSAValue,
        start: SSAValue,
        stop: SSAValue,
        replacement: SSAValue,
        result: ResultValue,
    },
    /// Replace a Python slice. Extended slices require a matching length.
    #[chumsky(
        format = "$set_slice {source}[, start {start}][, stop {stop}], step {step}, {replacement} -> {result:type}"
    )]
    SetSlice {
        source: SSAValue,
        start: Option<SSAValue>,
        stop: Option<SSAValue>,
        step: SSAValue,
        replacement: SSAValue,
        result: ResultValue,
    },
    /// Delete the selected positions while preserving the order of the rest.
    #[chumsky(
        format = "$delete_slice {source}[, start {start}][, stop {stop}], step {step} -> {result:type}"
    )]
    DeleteSlice {
        source: SSAValue,
        start: Option<SSAValue>,
        stop: Option<SSAValue>,
        step: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$concat {lhs}, {rhs} -> {result:type}")]
    Concat {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$repeat {source}, {count} -> {result:type}")]
    Repeat {
        source: SSAValue,
        count: SSAValue,
        result: ResultValue,
    },
}
