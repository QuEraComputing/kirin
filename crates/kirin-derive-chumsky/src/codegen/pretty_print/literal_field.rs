use syn::{PathArguments, Type};

/// Built-in literal types that can be recognized without type resolution.
pub(super) enum LiteralField {
    String,
    F64,
}

impl LiteralField {
    pub(super) fn of(ty: &Type) -> Option<Self> {
        let Type::Path(ty) = ty else { return None };
        if ty.qself.is_some() {
            return None;
        }
        let segments: Vec<_> = ty.path.segments.iter().collect();
        if segments
            .iter()
            .any(|segment| !matches!(segment.arguments, PathArguments::None))
        {
            return None;
        }
        let [first, rest @ ..] = segments.as_slice() else {
            return None;
        };
        match rest {
            [] if first.ident == "String" => Some(Self::String),
            [] if first.ident == "f64" => Some(Self::F64),
            [module, name]
                if (first.ident == "std" || first.ident == "alloc")
                    && module.ident == "string"
                    && name.ident == "String" =>
            {
                Some(Self::String)
            }
            [module, name]
                if (first.ident == "std" || first.ident == "core")
                    && module.ident == "primitive"
                    && name.ident == "f64" =>
            {
                Some(Self::F64)
            }
            _ => None,
        }
    }

    pub(super) fn option_item(ty: &Type) -> Option<&Type> {
        let Type::Path(ty) = ty else { return None };
        let segment = ty.path.segments.last()?;
        let PathArguments::AngleBracketed(args) = &segment.arguments else {
            return None;
        };
        match args.args.first()? {
            syn::GenericArgument::Type(item) if segment.ident == "Option" => Some(item),
            _ => None,
        }
    }
}
