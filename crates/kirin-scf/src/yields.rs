use kirin::prelude::*;

use crate::{For, If, Yield};

/// Result `i` is value `i` of both arms' yields.
impl<T: CompileTimeValue> YieldsIntoResults for If<T> {
    fn without_results(&self, dropped: &[usize]) -> Option<Self> {
        Some(If {
            results: without(&self.results, dropped),
            ..self.clone()
        })
    }

    fn without_yielded(&self, _dropped: &[usize]) -> Option<Self> {
        None
    }

    fn results_from_yields(&self) -> Option<ResultsFromYields> {
        Some(ResultsFromYields {
            first_carried_arg: None,
        })
    }
}

/// Result `i` is value `i` of the body's yield, which the body receives back
/// as argument `i + 1` (after the induction variable), starting from
/// `init_args[i]`.
impl<T: CompileTimeValue> YieldsIntoResults for For<T> {
    fn without_results(&self, dropped: &[usize]) -> Option<Self> {
        Some(For {
            init_args: without(&self.init_args, dropped),
            results: without(&self.results, dropped),
            ..self.clone()
        })
    }

    fn without_yielded(&self, _dropped: &[usize]) -> Option<Self> {
        None
    }

    fn results_from_yields(&self) -> Option<ResultsFromYields> {
        Some(ResultsFromYields {
            first_carried_arg: Some(1),
        })
    }
}

impl<T: CompileTimeValue> YieldsIntoResults for Yield<T> {
    fn without_results(&self, _dropped: &[usize]) -> Option<Self> {
        None
    }

    fn without_yielded(&self, dropped: &[usize]) -> Option<Self> {
        Some(Yield {
            values: without(&self.values, dropped),
            ..self.clone()
        })
    }

    fn results_from_yields(&self) -> Option<ResultsFromYields> {
        None
    }
}

/// Return `items` without the ones at the indices in `dropped`.
fn without<V: Copy>(items: &[V], dropped: &[usize]) -> Vec<V> {
    items
        .iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(_, &item)| item)
        .collect()
}
