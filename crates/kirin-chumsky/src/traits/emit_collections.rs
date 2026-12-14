use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hash};

use kirin_ir::Dialect;

use super::{EmitContext, EmitDefaultField, EmitError, EmitIR, ParseField};

impl<T, L> EmitIR<L> for Vec<T>
where
    L: Dialect,
    T: EmitIR<L>,
{
    type Output = Vec<T::Output>;

    fn emit(&self, ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        let mut values = Vec::with_capacity(self.len());
        for item in self {
            values.push(item.emit(ctx)?);
        }
        Ok(values)
    }
}

impl<T, L> EmitIR<L> for Option<T>
where
    L: Dialect,
    T: EmitIR<L>,
{
    type Output = Option<T::Output>;

    fn emit(&self, ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        self.as_ref().map(|item| item.emit(ctx)).transpose()
    }
}

impl<T, L, const N: usize> EmitIR<L> for [T; N]
where
    L: Dialect,
    T: EmitIR<L>,
{
    type Output = [T::Output; N];

    fn emit(&self, ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        let items: Vec<_> = self
            .iter()
            .map(|item| item.emit(ctx))
            .collect::<Result<_, _>>()?;
        Ok(items
            .try_into()
            .ok()
            .expect("emission preserves array length"))
    }
}

impl<K, V, L> EmitIR<L> for BTreeMap<K, V>
where
    L: Dialect,
    K: EmitIR<L>,
    K::Output: Ord,
    V: EmitIR<L>,
{
    type Output = BTreeMap<K::Output, V::Output>;

    fn emit(&self, ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        let mut entries = BTreeMap::new();
        for (key, value) in self {
            if entries.insert(key.emit(ctx)?, value.emit(ctx)?).is_some() {
                return Err(EmitError::Custom("duplicate map key after emission".into()));
            }
        }
        Ok(entries)
    }
}

impl<K, V, S, L> EmitIR<L> for HashMap<K, V, S>
where
    L: Dialect,
    K: EmitIR<L>,
    K::Output: Eq + Hash,
    V: EmitIR<L>,
    S: BuildHasher + Clone,
{
    type Output = HashMap<K::Output, V::Output, S>;

    fn emit(&self, ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        let mut entries = HashMap::with_capacity_and_hasher(self.len(), self.hasher().clone());
        for (key, value) in self {
            if entries.insert(key.emit(ctx)?, value.emit(ctx)?).is_some() {
                return Err(EmitError::Custom("duplicate map key after emission".into()));
            }
        }
        Ok(entries)
    }
}

impl<'t, T, L> EmitDefaultField<'t, <Self as ParseField<'t, Self>>::Parsed, L> for Vec<T>
where
    Self: ParseField<'t, Self>,
    <Self as ParseField<'t, Self>>::Parsed: EmitIR<L, Output = Self>,
    L: Dialect,
{
    fn emit_default_field(
        parsed: &<Self as ParseField<'t, Self>>::Parsed,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Self, EmitError> {
        parsed.emit(ctx)
    }
}

impl<'t, T, L> EmitDefaultField<'t, <Self as ParseField<'t, Self>>::Parsed, L> for Option<T>
where
    Self: ParseField<'t, Self>,
    <Self as ParseField<'t, Self>>::Parsed: EmitIR<L, Output = Self>,
    L: Dialect,
{
    fn emit_default_field(
        parsed: &<Self as ParseField<'t, Self>>::Parsed,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Self, EmitError> {
        parsed.emit(ctx)
    }
}

impl<'t, T, L, const N: usize> EmitDefaultField<'t, <Self as ParseField<'t, Self>>::Parsed, L>
    for [T; N]
where
    Self: ParseField<'t, Self>,
    <Self as ParseField<'t, Self>>::Parsed: EmitIR<L, Output = Self>,
    L: Dialect,
{
    fn emit_default_field(
        parsed: &<Self as ParseField<'t, Self>>::Parsed,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Self, EmitError> {
        parsed.emit(ctx)
    }
}

impl<'t, K, V, L> EmitDefaultField<'t, Self, L> for BTreeMap<K, V>
where
    Self: Clone,
    L: Dialect,
{
    fn emit_default_field(parsed: &Self, _: &mut EmitContext<'_, L>) -> Result<Self, EmitError> {
        Ok(parsed.clone())
    }
}

impl<'t, K, V, S, L> EmitDefaultField<'t, Self, L> for HashMap<K, V, S>
where
    Self: Clone,
    L: Dialect,
{
    fn emit_default_field(parsed: &Self, _: &mut EmitContext<'_, L>) -> Result<Self, EmitError> {
        Ok(parsed.clone())
    }
}
