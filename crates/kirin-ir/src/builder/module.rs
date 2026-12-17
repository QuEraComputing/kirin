use rustc_hash::FxHashSet;

use crate::node::Module;
use crate::{BuilderStageInfo, Dialect, Statement, StatementParent, Symbol};

#[bon::bon]
impl<L: Dialect> BuilderStageInfo<L> {
    /// Create a module, optionally named and with initial members.
    ///
    /// # Panics
    ///
    /// If the module name is already used, a member is invalid, or two
    /// initial members declare the same name.
    #[builder(finish_fn = new)]
    pub fn module(&mut self, name: Option<Symbol>, members: Option<Vec<Statement>>) -> Module {
        let members = members.unwrap_or_default();
        self.check_module_members(&members)
            .unwrap_or_else(|(_, message)| panic!("{message}"));
        assert!(
            name.is_none_or(|symbol| self.symbol_table().resolve(symbol).is_some()),
            "unknown module name symbol"
        );
        let id = self
            .nodes
            .modules
            .alloc(name)
            .unwrap_or_else(|name| panic!("Stage already has a module named `{name:?}`"));
        for member in members {
            self.add_module_member(id, member);
        }
        id
    }
}

impl<L: Dialect> BuilderStageInfo<L> {
    /// Append `member` to `module`.
    ///
    /// Panics where [`try_add_module_member`](Self::try_add_module_member)
    /// returns `Err`.
    pub fn add_module_member(&mut self, module: Module, member: Statement) {
        self.try_add_module_member(module, member)
            .unwrap_or_else(|message| panic!("{message}"));
    }

    /// Validate membership before attaching the statement. A failed append
    /// leaves the module and the statement unchanged.
    pub fn try_add_module_member(
        &mut self,
        module: Module,
        member: Statement,
    ) -> Result<(), String> {
        self.check_module_member(member)?;
        if self.module_arena().get(module).is_none() {
            return Err(format!("module {module:?} is deleted or not in this stage"));
        }
        if let Some(name) = self.nodes.statements[member].definition.module_symbol() {
            self.nodes
                .modules
                .insert_symbol(module, name, member)
                .map_err(|name| {
                    let spelled = self
                        .symbol_table()
                        .resolve(name)
                        .expect("checked module member name");
                    format!("duplicate module symbol @{spelled}")
                })?;
        }
        let members = self
            .nodes
            .modules
            .members_mut(module)
            .expect("checked that the module is live");
        let tail = members.tail;
        members.head.get_or_insert(member);
        members.tail = Some(member);
        members.len += 1;
        // Module membership is mirrored nowhere, so attaching an older
        // detached statement keeps the next derivation incremental.
        let statements = &mut self.nodes.statements;
        let info = statements
            .get_mut_unmirrored(member)
            .expect("checked that the member is live");
        info.parent = Some(StatementParent::Module(module));
        info.node.prev = tail;
        if let Some(tail) = tail {
            statements
                .get_mut_unmirrored(tail)
                .expect("a module's tail is live")
                .node
                .next = Some(member);
        }
        Ok(())
    }

    /// Check that `member` could be appended to a module: it is live,
    /// unattached, not a terminator, and has no successors. Lets a caller
    /// check every member before it creates the module.
    /// Any declared module member name must be interned in the stage's symbol table.
    pub fn check_module_member(&self, member: Statement) -> Result<(), String> {
        let info = self
            .nodes
            .statements
            .get(member)
            .ok_or_else(|| format!("statement {member:?} is deleted or not in this stage"))?;
        if info.parent.is_some() || info.node.prev.is_some() || info.node.next.is_some() {
            return Err(format!("statement {member:?} is already attached"));
        }
        if let Some(symbol) = info.definition.module_symbol()
            && self.symbol_table().resolve(symbol).is_none()
        {
            return Err(format!("unknown module member symbol {symbol:?}"));
        }
        if info.definition.is_terminator() {
            return Err("a terminator cannot be a module member".into());
        }
        if info.definition.successors().next().is_some() {
            return Err("a statement with successors cannot be a module member".into());
        }
        Ok(())
    }

    /// Check every initial member of a new module, including that no two of
    /// them declare the same name. On failure, returns the index of the first
    /// offending member and the reason.
    pub fn check_module_members(&self, members: &[Statement]) -> Result<(), (usize, String)> {
        let mut names = FxHashSet::default();
        let mut statements = FxHashSet::default();
        for (index, &member) in members.iter().enumerate() {
            if !statements.insert(member) {
                return Err((index, format!("repeated module member {member:?}")));
            }
            self.check_module_member(member)
                .map_err(|message| (index, message))?;
            if let Some(name) = self.nodes.statements[member].definition.module_symbol()
                && !names.insert(name)
            {
                let name = self
                    .symbol_table()
                    .resolve(name)
                    .expect("checked module member name");
                return Err((index, format!("duplicate module symbol @{name}")));
            }
        }
        Ok(())
    }
}
