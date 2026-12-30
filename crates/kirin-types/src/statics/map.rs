use std::collections::HashMap;

use super::{IndexKind, StaticTerm, StaticTermId, Statics};

impl<S: IndexKind, C: Clone> Statics<S, C> {
    /// Maps `term` and its children nodes with function `f`. Traversal of
    /// the nodes is done bottom-up, such that a node's children are mapped
    /// before the node itself. Each term is mapped once per binder depth.
    /// The function `f` is called with the following arguments:
    ///  * `self`: the `Statics` object to allocate any new terms.
    ///  * `term`: the id of the original node being visited.
    ///  * `&rebuilt`: the version of the current node but with the children
    ///    already mapped by `f`.
    ///  * `depth`: The number of enclosing binders.
    pub(super) fn map_term<E>(
        &mut self,
        term: StaticTermId,
        depth: usize,
        f: &impl Fn(
            &mut Self,
            StaticTermId,
            &StaticTerm<S, C>,
            usize,
        ) -> Result<Option<StaticTermId>, E>,
    ) -> Result<StaticTermId, E> {
        // What is left to do is kept on explicit stacks rather than the call
        // stack, so that deep terms cannot overflow it.
        let mut pending = vec![Step::Visit { term, depth }];
        // The nodes whose children are being mapped, innermost last
        let mut open = Vec::new();
        // The mapped terms that their parent has not picked up yet
        let mut mapped = Vec::new();
        let mut cache = HashMap::new();

        while let Some(step) = pending.pop() {
            match step {
                Step::Visit { term, depth } => {
                    if let Some(&result) = cache.get(&(term, depth)) {
                        mapped.push(result);
                        continue;
                    }
                    let mut node = self.term(term).clone();
                    let child_depth = match node {
                        StaticTerm::Forall(..) | StaticTerm::Exists(..) => depth + 1,
                        _ => depth,
                    };
                    pending.push(Step::Rebuild);
                    // The stack pops from the end, so the first child goes last
                    pending.extend(node.children_mut().rev().map(|child| Step::Visit {
                        term: *child,
                        depth: child_depth,
                    }));
                    open.push((term, node, depth));
                }
                Step::Rebuild => {
                    let (term, mut node, depth) =
                        open.pop().expect("every `Rebuild` has an open node");
                    let mut changed = false;
                    // The last child was mapped last
                    for child in node.children_mut().rev() {
                        let new = mapped.pop().expect("every child was mapped");
                        changed |= new != *child;
                        *child = new;
                    }
                    // Apply `f` to the node. If it makes no change, keep the
                    // rebuilt node only if any of its children changed.
                    let result = match f(self, term, &node, depth)? {
                        Some(replacement) => replacement,
                        None if changed => self.alloc(node),
                        None => term,
                    };
                    cache.insert((term, depth), result);
                    mapped.push(result);
                }
            }
        }
        Ok(mapped.pop().expect("the root was mapped"))
    }
}

/// What [`Statics::map_term`] has left to do.
enum Step {
    /// Map a term found under `depth` binders.
    Visit { term: StaticTermId, depth: usize },
    /// Rebuild the innermost open node from its mapped children.
    Rebuild,
}
