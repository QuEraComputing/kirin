use std::collections::{BTreeMap, HashMap};

use indexmap::IndexMap;
use kirin_arith::ArithType;
use kirin_function::{Function, Return};
use kirin_ir::Dialect;
use kirin_test_types::Label;
use smallvec::SmallVec;

use super::adapters::{BoundedFormat, Bracketed, InlineFormat, OrderedFormat};

pub(super) type InlineValues = SmallVec<[u32; 2]>;
type BracketedItems = Vec<Bracketed>;
type BracketedPair = [Bracketed; 2];
type MaybeBracketed = Option<Bracketed>;

#[derive(
    Debug, Clone, PartialEq, Dialect, kirin_chumsky::HasParser, kirin_derive_chumsky::PrettyPrint,
)]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum FieldContainerLanguage {
    #[wraps]
    Function(Function<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
    #[chumsky(format = "$literal [[{values}]]")]
    Literal { values: Vec<f64> },
    #[chumsky(format = "$labels [[{labels}]]")]
    Labels { labels: Vec<Label> },
    #[chumsky(format = "$retry {count}[, limit {limit}]")]
    Retry { count: u32, limit: Option<u32> },
    #[chumsky(format = "$retry_window {count}[, limit {limit}, timeout {timeout}]")]
    RetryWindow {
        count: u32,
        limit: Option<u32>,
        timeout: Option<u32>,
    },
    #[chumsky(format = "$samples [[{values}]]")]
    Samples { values: [u32; 2] },
    #[chumsky(format = "$nested [[{items}]], [[{pair}]][, {optional}]")]
    Nested {
        items: BracketedItems,
        pair: BracketedPair,
        optional: MaybeBracketed,
    },
    #[chumsky(format = "$mixed[ [[{values}]], limit {limit}]")]
    Mixed {
        values: Vec<u32>,
        limit: Option<u32>,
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

#[derive(
    Debug, Clone, PartialEq, Dialect, kirin_chumsky::HasParser, kirin_derive_chumsky::PrettyPrint,
)]
#[kirin(type = ArithType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky, format = "$sized [[{values}]]")]
#[pretty(crate = kirin_prettyless)]
pub struct SizedSamples<
    T: Clone + std::fmt::Debug + PartialEq + kirin_prettyless::PrettyPrint = u32,
    const N: usize = 2,
> {
    pub values: [T; N],
}
