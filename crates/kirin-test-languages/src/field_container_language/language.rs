use std::collections::{BTreeMap, HashMap};

use indexmap::IndexMap;
use kirin_arith::ArithType;
use kirin_ir::Dialect;
use smallvec::SmallVec;

use super::adapters::{BoundedFormat, Bracketed, InlineFormat, OrderedFormat};

pub(super) type InlineValues = SmallVec<[u32; 2]>;

#[derive(
    Debug, Clone, PartialEq, Dialect, kirin_chumsky::HasParser, kirin_derive_chumsky::PrettyPrint,
)]
#[kirin(type = ArithType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum FieldContainerLanguage {
    #[chumsky(format = "$literal [[{values}]]")]
    Literal { values: Vec<f64> },
    #[chumsky(format = "$retry {count}[, limit {limit}]")]
    Retry { count: u32, limit: Option<u32> },
    #[chumsky(format = "$samples [[{values}]]")]
    Samples { values: [u32; 2] },
    #[chumsky(format = "$nested [[{items}]], [[{pair}]][, {optional}]")]
    Nested {
        items: Vec<Bracketed>,
        pair: [Bracketed; 2],
        optional: Option<Bracketed>,
    },
    #[chumsky(format = "$sorted [[{entries}]]")]
    Sorted { entries: BTreeMap<String, u32> },
    #[chumsky(format = "$config [[{entries}]]")]
    Config { entries: HashMap<String, u32> },
    #[chumsky(format = "$bindings @f<{phases}>[[{values}]]")]
    Bindings { phases: Vec<u32>, values: Vec<u32> },
    #[chumsky(format = "$inline {label}[ [[{values}]] ]")]
    Inline {
        label: u32,
        #[chumsky(with = InlineFormat)]
        values: InlineValues,
    },
    #[chumsky(format = "$ordered [[{entries}]]")]
    Ordered {
        #[chumsky(with = OrderedFormat)]
        entries: IndexMap<String, u32>,
    },
    #[chumsky(format = "$bounded [[{values}]]")]
    Bounded {
        #[chumsky(with = BoundedFormat)]
        values: heapless::Vec<u32, 2>,
    },
}
