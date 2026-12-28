use syn::{GenericArgument, PathArguments, Type};

/// Whether a field declared as `ty` prints as a quoted string literal. Only
/// `String` and `Option<String>` can be recognized without type resolution.
pub(super) fn prints_quoted(ty: &Type) -> bool {
    let Type::Path(path) = option_item(ty).unwrap_or(ty) else {
        return false;
    };
    let segments = &path.path.segments;
    path.qself.is_none()
        && segments
            .iter()
            .all(|segment| matches!(segment.arguments, PathArguments::None))
        && match segments.len() {
            1 => segments[0].ident == "String",
            3 => {
                (segments[0].ident == "std" || segments[0].ident == "alloc")
                    && segments[1].ident == "string"
                    && segments[2].ident == "String"
            }
            _ => false,
        }
}

fn option_item(ty: &Type) -> Option<&Type> {
    let Type::Path(ty) = ty else { return None };
    let segment = ty.path.segments.last()?;
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(item) if segment.ident == "Option" => Some(item),
        _ => None,
    }
}
