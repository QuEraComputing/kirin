use crate::Symbol;

/// A module-symbol path stored by spelling, independent of stage-local IDs.
///
/// Program lookup requires `@module::@member` and an explicit target stage.
/// A bare `@member` resolves in the consumer's enclosing module in its own stage.
/// References inside types are not traversed or resolved by this contract.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ModuleSymbolRef {
    pub module: Option<String>,
    pub member: String,
}

impl ModuleSymbolRef {
    pub fn local(member: impl Into<String>) -> Self {
        Self {
            module: None,
            member: member.into(),
        }
    }

    pub fn qualified(module: impl Into<String>, member: impl Into<String>) -> Self {
        Self {
            module: Some(module.into()),
            member: member.into(),
        }
    }
}

impl std::fmt::Display for ModuleSymbolRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(module) = &self.module {
            write!(f, "@{module}::")?;
        }
        write!(f, "@{}", self.member)
    }
}

/// The name a statement binds in its module, and the module-symbol references it holds.
///
/// `Dialect` derives the bound name from one `#[kirin(module_symbol)] Symbol`
/// field, and visits direct `ModuleSymbolRef`, `Option<ModuleSymbolRef>` and
/// `Vec<ModuleSymbolRef>` fields, delegating wrappers. Custom attribute
/// containers require a handwritten implementation. Ordinary symbols are
/// neither module symbols nor references unless explicitly designated.
pub trait HasModuleSymbols {
    fn module_symbol(&self) -> Option<Symbol> {
        None
    }
    fn visit_module_symbol_refs(&self, _visit: &mut dyn FnMut(&ModuleSymbolRef)) {}
}
