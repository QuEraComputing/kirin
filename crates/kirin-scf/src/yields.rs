use kirin::prelude::*;

use crate::{For, If, StructuredControlFlow, Yield};

impl<T: CompileTimeValue> YieldsIntoResults for StructuredControlFlow<T> {
    fn without_results(&self, dropped: &[usize]) -> Option<Self> {
        match self {
            StructuredControlFlow::If(op) => Some(StructuredControlFlow::If(If {
                results: without(&op.results, dropped),
                ..op.clone()
            })),
            StructuredControlFlow::For(op) => Some(StructuredControlFlow::For(For {
                init_args: without(&op.init_args, dropped),
                results: without(&op.results, dropped),
                ..op.clone()
            })),
            StructuredControlFlow::Yield(_) => None,
        }
    }

    fn without_yielded(&self, dropped: &[usize]) -> Option<Self> {
        match self {
            StructuredControlFlow::Yield(op) => Some(StructuredControlFlow::Yield(Yield {
                values: without(&op.values, dropped),
                ..op.clone()
            })),
            _ => None,
        }
    }

    fn first_carried_arg(&self) -> Option<usize> {
        match self {
            StructuredControlFlow::For(_) => Some(1),
            _ => None,
        }
    }
}

/// `items` without the ones at the indices in `dropped`.
fn without<V: Copy>(items: &[V], dropped: &[usize]) -> Vec<V> {
    items
        .iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(_, &item)| item)
        .collect()
}
