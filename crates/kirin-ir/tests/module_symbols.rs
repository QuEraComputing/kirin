mod common;
use common::TestType;
use kirin_ir::{Dialect, HasModuleSymbols, ModuleSymbolRef, Symbol};

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir)]
struct Named {
    #[kirin(module_symbol)]
    name: Symbol,
    ordinary_symbol: Symbol,
    reference: ModuleSymbolRef,
    optional: Option<ModuleSymbolRef>,
    many: Vec<ModuleSymbolRef>,
}

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir)]
enum Wrapped {
    Op {
        #[wraps]
        inner: Named,
        extra: ModuleSymbolRef,
    },
}

#[test]
fn explicit_name_and_reference_fields_delegate_without_confusing_symbols() {
    let local = ModuleSymbolRef::local("gate");
    let qualified = ModuleSymbolRef::qualified("uarch", "gate");
    let op = Wrapped::Op {
        inner: Named {
            name: 0.into(),
            ordinary_symbol: 1.into(),
            reference: local.clone(),
            optional: Some(qualified.clone()),
            many: vec![local.clone()],
        },
        extra: qualified.clone(),
    };
    assert_eq!(op.module_symbol(), Some(0.into()));
    let mut references = Vec::new();
    op.visit_module_symbol_refs(&mut |r| references.push(r.clone()));
    assert_eq!(
        references,
        [local.clone(), qualified.clone(), local, qualified]
    );
}

#[test]
fn field_named_visit_does_not_shadow_the_generated_callback() {
    #[derive(HasModuleSymbols)]
    #[kirin(type = TestType, crate = kirin_ir)]
    struct Consumer {
        visit: ModuleSymbolRef,
    }

    let reference = ModuleSymbolRef::local("gate");
    let consumer = Consumer {
        visit: reference.clone(),
    };
    let mut references = Vec::new();
    consumer.visit_module_symbol_refs(&mut |visited| references.push(visited.clone()));
    assert_eq!(references, [reference]);
}
