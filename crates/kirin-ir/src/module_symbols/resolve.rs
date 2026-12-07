use crate::{
    CompileStage, Dialect, GetInfo, HasStageInfo, Module, ModuleSymbolRef, Program, StageInfo,
    Statement,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleSymbolError {
    QualifiedReferenceRequired,
    UnavailableStage(CompileStage),
    MissingModule(String),
    MissingLocalModule,
    MissingSymbol {
        name: String,
        module: Module,
        module_name: Option<String>,
    },
}

impl<L: Dialect> StageInfo<L> {
    /// Resolve a local or module-qualified path in this stage only.
    /// `local_module` is used only for unqualified paths and must belong here.
    pub fn resolve_module_symbol(
        &self,
        reference: &ModuleSymbolRef,
        local_module: Option<Module>,
    ) -> Result<Statement, ModuleSymbolError> {
        let module = if let Some(name) = &reference.module {
            self.symbol_table()
                .lookup(name.as_str())
                .and_then(|symbol| self.module_by_name(symbol))
                .ok_or_else(|| ModuleSymbolError::MissingModule(name.clone()))?
        } else {
            local_module.ok_or(ModuleSymbolError::MissingLocalModule)?
        };
        self.symbol_table()
            .lookup(reference.member.as_str())
            .and_then(|symbol| self.modules.member_by_symbol(module, symbol))
            .ok_or_else(|| ModuleSymbolError::MissingSymbol {
                name: reference.member.clone(),
                module,
                module_name: module
                    .get_info(self)
                    .and_then(|info| info.name())
                    .and_then(|name| self.symbol_table().resolve(name))
                    .cloned(),
            })
    }
}

impl<S> Program<S> {
    /// Resolve a module-qualified path in an explicitly selected target stage.
    ///
    /// The caller supplies the target dialect `L` and target stage. Names in
    /// the reference are looked up in that stage. For an unqualified path,
    /// use [`StageInfo::resolve_module_symbol`] with the consumer's enclosing
    /// module in its own stage. The returned statement belongs to
    /// `target_stage`'s arena. Consumers validate its kind.
    pub fn resolve_module_symbol<L: Dialect>(
        &self,
        target_stage: CompileStage,
        reference: &ModuleSymbolRef,
    ) -> Result<Statement, ModuleSymbolError>
    where
        S: HasStageInfo<L>,
    {
        if reference.module.is_none() {
            return Err(ModuleSymbolError::QualifiedReferenceRequired);
        }
        let stage = self
            .stage(target_stage)
            .and_then(S::try_stage_info)
            .ok_or(ModuleSymbolError::UnavailableStage(target_stage))?;
        stage.resolve_module_symbol(reference, None)
    }
}

impl std::fmt::Display for ModuleSymbolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::QualifiedReferenceRequired => write!(
                f,
                "program module-symbol lookup requires a qualified reference (@module::@name)"
            ),
            Self::UnavailableStage(stage) => write!(
                f,
                "target stage {stage:?} is unavailable or has a different dialect"
            ),
            Self::MissingModule(name) => {
                write!(f, "module @{name} does not exist in the target stage")
            }
            Self::MissingLocalModule => write!(
                f,
                "local module-symbol reference requires an enclosing module in the same stage"
            ),
            Self::MissingSymbol {
                name,
                module_name: Some(module_name),
                ..
            } => write!(
                f,
                "module symbol @{name} does not exist in module @{module_name}"
            ),
            Self::MissingSymbol {
                name,
                module,
                module_name: None,
            } => write!(f, "module symbol @{name} does not exist in {module:?}"),
        }
    }
}
impl std::error::Error for ModuleSymbolError {}
