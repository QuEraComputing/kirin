use super::BuilderStageInfo;
use crate::{BuilderSSAInfo, BuilderSSAKind, Dialect, ResolutionInfo, ResultValue};

#[bon::bon]
impl<L: Dialect> BuilderStageInfo<L> {
    /// Allocate a result of a statement whose definition does not exist yet.
    ///
    /// Put the value in the result list of exactly one definition passed to
    /// [`statement`](Self::statement), which binds it to that statement at its
    /// position in [`results`](crate::HasResults::results). Like
    /// [`block_argument`](Self::block_argument), it is single-use: passing it
    /// to a second statement panics, and an unused one fails
    /// [`finalize`](Self::finalize).
    ///
    /// `name` labels a fresh SSA value; it does not look up or shadow other
    /// values, and the builder does not check that one statement's result names
    /// differ, so a reader with scoping rules checks them itself. Leave `ty`
    /// unset when the type is not known yet; a value still untyped at
    /// [`finalize`](Self::finalize) fails it.
    #[builder(finish_fn = new)]
    pub fn statement_result(
        &mut self,
        #[builder(into)] name: Option<String>,
        ty: Option<L::Type>,
    ) -> ResultValue {
        let name = name.map(|name| self.symbols.intern(name));
        let id = self.ssas.next_id();
        // The statement builder assigns the index from the result's position.
        let kind = BuilderSSAKind::Unresolved(ResolutionInfo::Result(0));
        let _ = self.ssas.alloc(BuilderSSAInfo::new(id, name, ty, kind));
        id.into()
    }
}
