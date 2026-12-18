//! Validation for format strings and field usage.

use std::collections::HashSet;

use kirin_derive_toolkit::ir::Statement;
use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory, FieldInfo};
use kirin_lexer::Token;

use crate::ChumskyLayout;
use crate::attribute::Attribute;
use crate::field_kind::FieldCategoryExt;
use crate::format::{Format, FormatOption};
use crate::visitor::FormatVisitor;

/// Validates a format string against collected fields.
pub fn validate_format<'ir>(
    stmt: &'ir Statement<ChumskyLayout>,
    format: &Format<'_>,
    collected: &'ir [FieldInfo<ChumskyLayout>],
) -> syn::Result<ValidationResult<'ir>> {
    let mut variadic = false;
    for field in collected
        .iter()
        .filter(|f| f.category() == FieldCategory::Result)
    {
        if variadic {
            return Err(syn::Error::new(
                stmt.name.span(),
                "a variadic result must be the final result field",
            ));
        }
        variadic = field.collection.is_variadic();
    }
    // First, validate optional section structural rules
    validate_optional_sections(format, stmt, collected)?;
    crate::regions::validate_regions(format, stmt.name.span())?;
    // Then run the existing visitor-based validation
    ValidationVisitor::new().validate(stmt, format, collected)
}

/// Validates structural rules for optional sections `[...]` in the format string.
fn validate_optional_sections(
    format: &Format<'_>,
    stmt: &Statement<ChumskyLayout>,
    collected: &[FieldInfo<ChumskyLayout>],
) -> syn::Result<()> {
    use crate::format::FormatElement;
    let span = stmt.name.span();

    // Build field lookup
    let field_map = crate::visitor::build_field_map(stmt, collected);

    // Track fields inside optional sections vs outside
    let mut fields_in_optional: HashSet<usize> = HashSet::new();
    let mut fields_outside_optional: HashSet<usize> = HashSet::new();

    // Check for nested optional sections (disallowed)
    fn check_no_nesting(
        elements: &[FormatElement<'_>],
        inside_optional: bool,
        span: proc_macro2::Span,
    ) -> syn::Result<()> {
        for elem in elements {
            if let FormatElement::Optional(inner) = elem {
                if inside_optional {
                    return Err(syn::Error::new(
                        span,
                        "Nested `[...]` optional sections are not allowed. \
                         Use a single `[...]` section or restructure the format string.",
                    ));
                }
                check_no_nesting(inner, true, span)?;
            }
        }
        Ok(())
    }
    check_no_nesting(format.elements(), false, span)?;

    // Collect field references inside and outside optional sections
    fn collect_field_refs(
        elements: &[FormatElement<'_>],
        inside_optional: bool,
        fields_in_optional: &mut HashSet<usize>,
        fields_outside_optional: &mut HashSet<usize>,
        field_map: &std::collections::HashMap<String, &FieldInfo<ChumskyLayout>>,
    ) {
        for elem in elements {
            match elem {
                FormatElement::Field(name, _) => {
                    if let Some(field) = field_map.get(*name) {
                        if inside_optional {
                            fields_in_optional.insert(field.index);
                        } else {
                            fields_outside_optional.insert(field.index);
                        }
                    }
                }
                FormatElement::Optional(inner) => {
                    collect_field_refs(
                        inner,
                        true,
                        fields_in_optional,
                        fields_outside_optional,
                        field_map,
                    );
                }
                _ => {}
            }
        }
    }
    collect_field_refs(
        format.elements(),
        false,
        &mut fields_in_optional,
        &mut fields_outside_optional,
        &field_map,
    );

    let mut errors = Vec::new();

    // Structural fields use Option or a list that may be empty. Attribute
    // adapters supply their own absence rule.
    for field_idx in &fields_in_optional {
        let Some(field) = collected
            .iter()
            .find(|f| f.index == *field_idx)
            .filter(|f| f.category() != FieldCategory::Value)
        else {
            continue;
        };
        match &field.collection {
            Collection::Single => errors.push(syn::Error::new(
                span,
                format!(
                    "Field '{}' inside an optional section `[...]` must be `Option<T>` or `Vec<T>`, \
                     not a bare (non-collection) type. Wrap the field type in `Option<...>` or `Vec<...>`.",
                    field
                ),
            )),
            Collection::Storage(storage) if storage.fixed_len().is_some() => {
                errors.push(syn::Error::new(
                    span,
                    format!(
                        "Field '{}' inside an optional section `[...]` has a fixed length, so it can \
                         never be absent. Use `Vec<T>`, `SmallVec` or a custom container for a list \
                         that may be absent, or move the field out of `[...]`.",
                        field
                    ),
                ))
            }
            _ => {}
        }
    }

    // Rule 2: Option<T> fields referenced outside [...] are an error
    for field_idx in &fields_outside_optional {
        if let Some(field) = collected
            .iter()
            .find(|f| f.index == *field_idx)
            .filter(|f| {
                f.collection == Collection::Option
                    || Attribute::of(f).is_some_and(|attribute| {
                        attribute.with.is_none() && attribute.has_type_name("Option")
                    })
            })
        {
            errors.push(syn::Error::new(
                span,
                format!(
                    "Option field '{}' appears in the format string outside of an optional section `[...]`. \
                     Move it inside `[...]` to clarify which tokens are optional, or change the type to non-Option.",
                    field
                ),
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        let mut iter = errors.into_iter();
        let mut combined = iter.next().unwrap();
        for err in iter {
            combined.combine(err);
        }
        Err(combined)
    }
}

/// Validates that `ir_path` is available when DiGraph/UnGraph fields use body projections.
///
/// Body projections on graph fields (`{field:ports}`, `{field:captures}`, `{field:body}`)
/// require `ir_path` (the `#[kirin(crate = ...)]` path) for pretty-print code generation.
/// Call this before pretty-print codegen to surface a proper `syn::Error` instead of a panic.
pub fn validate_ir_path_for_body_projections<L: kirin_derive_toolkit::ir::Layout>(
    format: &Format<'_>,
    collected: &[FieldInfo<L>],
    ir_path: Option<&syn::Path>,
    span: proc_macro2::Span,
) -> syn::Result<()> {
    if ir_path.is_some() {
        return Ok(());
    }

    check_body_projections_in_elements(format.elements(), collected, span)?;

    fn check_body_projections_in_elements<L: kirin_derive_toolkit::ir::Layout>(
        elements: &[crate::format::FormatElement<'_>],
        collected: &[FieldInfo<L>],
        span: proc_macro2::Span,
    ) -> syn::Result<()> {
        for elem in elements {
            match elem {
                crate::format::FormatElement::Field(name, crate::format::FormatOption::Body(_)) => {
                    let field = collected.iter().find(|f| {
                        f.ident.as_ref().is_some_and(|id| id == name)
                            || f.index.to_string() == *name
                    });
                    if let Some(field) = field.filter(|f| {
                        matches!(
                            f.category(),
                            FieldCategory::DiGraph | FieldCategory::UnGraph
                        )
                    }) {
                        let kind = match field.category() {
                            FieldCategory::DiGraph => "DiGraph",
                            FieldCategory::UnGraph => "UnGraph",
                            _ => unreachable!(),
                        };
                        return Err(syn::Error::new(
                            span,
                            format!(
                                "{kind} field '{field}' uses body projections which require \
                                 the IR crate path for code generation. Ensure a \
                                 `#[kirin(crate = ...)]` attribute is present.",
                            ),
                        ));
                    }
                }
                crate::format::FormatElement::Optional(inner) => {
                    check_body_projections_in_elements(inner, collected, span)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    Ok(())
}

/// Result of validation containing field occurrences.
#[derive(Debug)]
pub struct ValidationResult<'a> {
    /// Field occurrences in format string order
    pub occurrences: Vec<FieldOccurrence<'a>>,
}

/// Represents an occurrence of a field in the format string.
#[derive(Debug, Clone)]
pub struct FieldOccurrence<'a> {
    /// The collected field info.
    pub field: &'a FieldInfo<ChumskyLayout>,
    /// The format option for this occurrence.
    pub option: FormatOption,
    /// The unique variable name for this occurrence.
    pub var_name: syn::Ident,
    /// Whether this occurrence is inside an optional section `[...]`.
    ///
    /// When true and the field is `Vec<T>`, the parsed variable has type
    /// `Option<Vec<T>>` and must be converted via `.unwrap_or_default()`.
    pub in_optional: bool,
}

/// Visitor that validates format string usage.
pub struct ValidationVisitor<'ir> {
    /// The statement being validated (set in enter_statement)
    stmt_span: proc_macro2::Span,
    /// Field occurrences found so far
    occurrences: Vec<FieldOccurrence<'ir>>,
    /// Set of field indices that have default occurrences
    default_occurrences: HashSet<usize>,
    /// Set of field indices that have been referenced
    referenced_fields: HashSet<usize>,
    /// Fields that have name occurrence (default or :name)
    name_occurrences: HashSet<usize>,
    /// ResultValue fields that have name occurrence (default or :name)
    result_name_occurrences: HashSet<usize>,
    /// Body projections seen per field index (for completeness checking)
    body_projections: std::collections::HashMap<usize, Vec<crate::format::BodyProjection>>,
    /// Accumulated errors
    errors: Vec<syn::Error>,
    /// Whether we are currently inside an optional section `[...]`.
    in_optional_depth: usize,
}

impl<'ir> ValidationVisitor<'ir> {
    /// Creates a new validation visitor.
    pub fn new() -> Self {
        Self {
            stmt_span: proc_macro2::Span::call_site(),
            occurrences: Vec::new(),
            default_occurrences: HashSet::new(),
            referenced_fields: HashSet::new(),
            name_occurrences: HashSet::new(),
            result_name_occurrences: HashSet::new(),
            body_projections: std::collections::HashMap::new(),
            errors: Vec::new(),
            in_optional_depth: 0,
        }
    }

    /// Validates and returns the result, or an error.
    pub fn validate(
        mut self,
        stmt: &'ir Statement<ChumskyLayout>,
        format: &Format<'_>,
        collected: &'ir [FieldInfo<ChumskyLayout>],
    ) -> syn::Result<ValidationResult<'ir>> {
        crate::visitor::visit_format(&mut self, stmt, format, collected)?;

        // Reject legacy result name usage: ResultValue fields must NOT have :name occurrences
        if !self.result_name_occurrences.is_empty() {
            self.add_error(
                "Result names are parsed generically. Remove `{result:name} =` from your \
                 format string and use `$keyword` syntax. ResultValue fields should only \
                 have `{field:type}` or no occurrence at all.",
            );
        }

        // Post-validation: check all required fields are present
        for field in collected {
            let is_result = field.category() == FieldCategory::Result;

            if !self.referenced_fields.contains(&field.index) && !field.has_default() {
                // ResultValue fields are allowed to have no occurrence
                // (names are parsed generically, types use auto-placeholder)
                if !is_result {
                    self.add_error(format!(
                        "field '{}' is not mentioned in the format string. \
                         All fields must appear in the format string unless they have a default value. \
                         Use {{{}}} or {{{}:type}} to include this field, \
                         or add #[kirin(default)] or #[kirin(default = expr)] to provide a default value.",
                        field, field, field
                    ));
                }
            }

            // Validate SSA fields have name occurrence (Result fields are handled generically)
            if field.category().is_ssa_like()
                && !is_result
                && self.referenced_fields.contains(&field.index)
                && !self.name_occurrences.contains(&field.index)
            {
                self.add_error(format!(
                    "SSA field '{}' must have {{{}}} or {{{}:name}} in the format string. \
                     Using only {{{}:type}} is not sufficient because the name cannot be inferred.",
                    field, field, field, field
                ));
            }
        }

        // Validate body projection completeness: when a field has ANY body projection,
        // all required projections must be present for roundtrip correctness.
        for field in collected {
            if let Some(projs) = self.body_projections.get(&field.index) {
                use crate::format::BodyProjection;
                let has = |p: BodyProjection| projs.contains(&p);
                if has(BodyProjection::Statements) || has(BodyProjection::Yields) {
                    if !has(BodyProjection::Statements)
                        || !has(BodyProjection::Yields)
                        || has(BodyProjection::Body)
                        || has(BodyProjection::Captures)
                        || self.default_occurrences.contains(&field.index)
                    {
                        self.add_error(format!("ordered graph '{field}' requires :statements and :yields, with optional :ports only"));
                    }
                    continue;
                }
                let (required, field_kind): (&[BodyProjection], &str) = match field.category() {
                    FieldCategory::DiGraph => (
                        &[
                            BodyProjection::Ports,
                            BodyProjection::Captures,
                            BodyProjection::Body,
                        ],
                        "DiGraph",
                    ),
                    FieldCategory::UnGraph => (
                        &[
                            BodyProjection::Ports,
                            BodyProjection::Captures,
                            BodyProjection::Body,
                        ],
                        "UnGraph",
                    ),
                    FieldCategory::Block => {
                        (&[BodyProjection::Args, BodyProjection::Body], "Block")
                    }
                    FieldCategory::CFG => (&[BodyProjection::Body], "CFG"),
                    _ => continue,
                };
                let missing: Vec<&str> = required
                    .iter()
                    .filter(|r| !has(**r))
                    .map(|r| match r {
                        BodyProjection::Ports => ":ports",
                        BodyProjection::Captures => ":captures",
                        BodyProjection::Args => ":args",
                        BodyProjection::Body => ":body",
                        BodyProjection::Statements => ":statements",
                        BodyProjection::Yields => ":yields",
                    })
                    .collect();
                if !missing.is_empty() {
                    self.add_error(format!(
                        "{} field '{}' uses body projections but is missing required projection(s): {}. \
                         All structural parts must be present for roundtrip correctness.",
                        field_kind,
                        field,
                        missing.join(", "),
                    ));
                }
            }
        }

        if self.errors.is_empty() {
            Ok(ValidationResult {
                occurrences: self.occurrences,
            })
        } else {
            // Combine all errors
            let mut iter = self.errors.into_iter();
            let mut combined = iter.next().unwrap();
            for err in iter {
                combined.combine(err);
            }
            Err(combined)
        }
    }

    /// Generates a unique variable name for a field occurrence.
    fn generate_var_name(
        &self,
        field: &FieldInfo<ChumskyLayout>,
        option: &FormatOption,
    ) -> syn::Ident {
        match option {
            FormatOption::Name => {
                syn::Ident::new(&format!("{}_name", field), proc_macro2::Span::call_site())
            }
            FormatOption::Type => {
                syn::Ident::new(&format!("{}_type", field), proc_macro2::Span::call_site())
            }
            FormatOption::Default | FormatOption::Callable => {
                field.ident.clone().unwrap_or_else(|| {
                    syn::Ident::new(&format!("{}", field), proc_macro2::Span::call_site())
                })
            }
            FormatOption::Body(proj) => {
                let suffix = match proj {
                    crate::format::BodyProjection::Ports => format!("{}_ports", field),
                    crate::format::BodyProjection::Captures => format!("{}_captures", field),
                    crate::format::BodyProjection::Args => format!("{}_args", field),
                    crate::format::BodyProjection::Statements => format!("{}_statements", field),
                    crate::format::BodyProjection::Yields => format!("{}_yields", field),
                    crate::format::BodyProjection::Body => format!("{}_body", field),
                };
                syn::Ident::new(&suffix, proc_macro2::Span::call_site())
            }
            FormatOption::Signature(proj) => {
                let suffix = match proj {
                    crate::format::SignatureProjection::Inputs => format!("{}_inputs", field),
                    crate::format::SignatureProjection::Return => format!("{}_return", field),
                };
                syn::Ident::new(&suffix, proc_macro2::Span::call_site())
            }
        }
    }

    fn add_error(&mut self, msg: impl std::fmt::Display) {
        self.errors
            .push(syn::Error::new(self.stmt_span, msg.to_string()));
    }
}

impl Default for ValidationVisitor<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'ir> FormatVisitor<'ir> for ValidationVisitor<'ir> {
    fn enter_statement(
        &mut self,
        stmt: &'ir Statement<ChumskyLayout>,
        _format: &Format<'_>,
    ) -> syn::Result<()> {
        self.stmt_span = stmt.name.span();
        Ok(())
    }

    fn visit_field_occurrence(
        &mut self,
        field: &'ir FieldInfo<ChumskyLayout>,
        option: &FormatOption,
    ) -> syn::Result<()> {
        // Track that this field was referenced
        self.referenced_fields.insert(field.index);

        // Validate that :name and :type options are only used on SSA/Result fields
        if matches!(option, FormatOption::Name | FormatOption::Type)
            && !field.category().is_ssa_like()
        {
            let option_name = match option {
                FormatOption::Name => ":name",
                FormatOption::Type => ":type",
                FormatOption::Default
                | FormatOption::Callable
                | FormatOption::Body(_)
                | FormatOption::Signature(_) => {
                    unreachable!()
                }
            };
            self.add_error(format!(
                "format option '{}' cannot be used on {} field '{}'. \
                 The :name and :type options are only valid for SSAValue and ResultValue fields.",
                option_name,
                field.category().ast_kind_name(),
                field
            ));
            return Ok(());
        }

        if matches!(option, FormatOption::Callable)
            && (!matches!(
                field.category(),
                FieldCategory::Block
                    | FieldCategory::CFG
                    | FieldCategory::DiGraph
                    | FieldCategory::UnGraph
            ) || field.collection != Collection::Single)
        {
            self.add_error(format!(
                "':callable' requires a single Block, CFG, DiGraph, or UnGraph field, but was used on '{}'",
                field
            ));
            return Ok(());
        }

        // Validate body projections against field category
        if let FormatOption::Body(proj) = option {
            use crate::format::BodyProjection;
            let category = field.category();
            let valid = match proj {
                BodyProjection::Statements | BodyProjection::Yields => {
                    matches!(category, FieldCategory::DiGraph)
                        && matches!(field.collection, Collection::Single)
                }
                BodyProjection::Ports | BodyProjection::Captures => {
                    matches!(category, FieldCategory::DiGraph | FieldCategory::UnGraph)
                }
                BodyProjection::Args => {
                    matches!(category, FieldCategory::Block)
                }
                BodyProjection::Body => {
                    matches!(
                        category,
                        FieldCategory::DiGraph
                            | FieldCategory::UnGraph
                            | FieldCategory::CFG
                            | FieldCategory::Block
                    )
                }
            };

            if !valid {
                let proj_name = match proj {
                    BodyProjection::Ports => ":ports",
                    BodyProjection::Captures => ":captures",
                    BodyProjection::Args => ":args",
                    BodyProjection::Body => ":body",
                    BodyProjection::Statements => ":statements",
                    BodyProjection::Yields => ":yields",
                };
                let valid_on = match proj {
                    BodyProjection::Statements | BodyProjection::Yields => "single DiGraph",
                    BodyProjection::Ports | BodyProjection::Captures => "DiGraph or UnGraph",
                    BodyProjection::Args => "Block",
                    BodyProjection::Body => "DiGraph, UnGraph, CFG, or Block",
                };
                self.add_error(format!(
                    "'{}' projection is only valid on {} fields, but '{}' is a {} field",
                    proj_name,
                    valid_on,
                    field,
                    field.category().ast_kind_name(),
                ));
                return Ok(());
            }
        }

        // Track body projections per field for completeness checking
        if let FormatOption::Body(proj) = option {
            if self
                .body_projections
                .get(&field.index)
                .is_some_and(|seen| seen.contains(proj))
            {
                self.add_error(format!("duplicate graph projection {proj:?} on '{field}'"));
                return Ok(());
            }
            self.body_projections
                .entry(field.index)
                .or_default()
                .push(*proj);
        }

        // Check for duplicate default occurrences
        if matches!(option, FormatOption::Default | FormatOption::Callable) {
            if self.default_occurrences.contains(&field.index) {
                self.add_error(format!(
                    "field '{}' appears multiple times with default format option. \
                     Each field can only have one default occurrence. \
                     Use {{{}:name}} or {{{}:type}} for additional occurrences.",
                    field, field, field
                ));
                return Ok(());
            }
            self.default_occurrences.insert(field.index);
        }

        // Track name occurrences for SSA/Result field validation
        if matches!(option, FormatOption::Default | FormatOption::Name) {
            self.name_occurrences.insert(field.index);
            // Also track specifically for ResultValue fields (for format mode detection)
            if field.category() == FieldCategory::Result {
                self.result_name_occurrences.insert(field.index);
            }
        }

        // Generate variable name and add occurrence
        let var_name = self.generate_var_name(field, option);
        self.occurrences.push(FieldOccurrence {
            field,
            option: option.clone(),
            var_name,
            in_optional: self.in_optional_depth > 0,
        });

        Ok(())
    }

    fn visit_tokens(&mut self, _tokens: &[Token<'_>]) -> syn::Result<()> {
        // No validation needed for tokens
        Ok(())
    }

    fn enter_optional(&mut self) -> syn::Result<()> {
        self.in_optional_depth += 1;
        Ok(())
    }

    fn exit_optional(&mut self) -> syn::Result<()> {
        self.in_optional_depth -= 1;
        Ok(())
    }

    fn visit_default_field(&mut self, _field: &'ir FieldInfo<ChumskyLayout>) -> syn::Result<()> {
        // Fields with defaults that aren't in format are fine
        Ok(())
    }

    fn exit_statement(&mut self, _stmt: &'ir Statement<ChumskyLayout>) -> syn::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attrs::{ChumskyFieldAttrs, ChumskyStatementAttrs};
    use kirin_derive_toolkit::ir::StatementOptions;
    use kirin_derive_toolkit::ir::fields::{Collection, FieldData, SsaStorage, StorageShape};

    /// Helper to build a minimal Statement<ChumskyLayout> for tests.
    fn make_stmt(fields: Vec<FieldInfo<ChumskyLayout>>) -> Statement<ChumskyLayout> {
        Statement {
            name: syn::Ident::new("TestOp", proc_macro2::Span::call_site()),
            attrs: StatementOptions {
                format: None,
                builder: None,
                constant: false,
                pure: false,
                speculatable: false,
                terminator: false,
                edge: false,
            },
            fields,
            callable_body: None,
            module_symbol: None,
            wraps: None,
            extra: (),
            extra_attrs: ChumskyStatementAttrs { format: None },
            raw_attrs: vec![],
        }
    }

    fn make_argument(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::Argument {
                ssa_type: Some(syn::parse_quote!(Placeholder::placeholder())),
            },
        }
    }

    fn make_result(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::Result {
                ssa_type: syn::parse_quote!(MyType),
                is_auto_placeholder: false,
            },
        }
    }

    fn make_value(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::Value {
                ty: syn::parse_quote!(i64),
                default: None,
                into: false,
                extra: ChumskyFieldAttrs::default(),
            },
        }
    }

    #[test]
    fn result_with_only_type_is_valid() {
        // Format: "$h {qubit} -> {result:type}"
        // ResultValue field "result" only has :type occurrence -> valid
        let fields = vec![make_argument(0, "qubit"), make_result(1, "result")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$h {qubit} -> {result:type}", None).unwrap();

        let result = validate_format(&stmt, &format, &fields).unwrap();
        assert_eq!(result.occurrences.len(), 2);
    }

    #[test]
    fn legacy_result_name_rejected() {
        // Format uses {result:name} which is now rejected
        let fields = vec![
            make_argument(0, "lhs"),
            make_argument(1, "rhs"),
            make_result(2, "result"),
        ];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$add {lhs}, {rhs} -> {result:name}", None).unwrap();

        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string()
                .contains("Result names are parsed generically"),
            "Error should reject legacy result:name: {}",
            err
        );
    }

    #[test]
    fn legacy_result_default_rejected() {
        // Format uses {result} (default occurrence for ResultValue implies name) which is now rejected
        let fields = vec![
            make_argument(0, "lhs"),
            make_argument(1, "rhs"),
            make_result(2, "result"),
        ];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$add {result}, {lhs}, {rhs}", None).unwrap();

        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string()
                .contains("Result names are parsed generically"),
            "Error should reject legacy result default: {}",
            err
        );
    }

    #[test]
    fn no_result_fields_is_valid() {
        // Format: "$ret {value}"
        // No ResultValue fields -> valid
        let fields = vec![make_argument(0, "value")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$ret {value}", None).unwrap();

        let result = validate_format(&stmt, &format, &fields).unwrap();
        assert_eq!(result.occurrences.len(), 1);
    }

    #[test]
    fn result_not_in_format_is_valid() {
        // Format: "$h {qubit}"
        // ResultValue field "result" has no occurrence at all -> valid
        // (auto-placeholder for type, names from generic parser)
        let fields = vec![make_argument(0, "qubit"), make_result(1, "result")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$h {qubit}", None).unwrap();

        let result = validate_format(&stmt, &format, &fields).unwrap();
        assert_eq!(result.occurrences.len(), 1);
    }

    #[test]
    fn variadic_result_must_be_last() {
        for last in [make_result(1, "last"), make_vec_result(1, "last")] {
            let fields = vec![make_vec_result(0, "rest"), last];
            let stmt = make_stmt(fields.clone());
            let format = Format::parse("$op", None).unwrap();
            let err = validate_format(&stmt, &format, &fields).unwrap_err();
            assert!(err.to_string().contains("final result field"));
        }
    }

    #[test]
    fn multi_result_type_only_is_valid() {
        // Format: "$cnot {ctrl}, {tgt} -> {ctrl_out:type}, {tgt_out:type}"
        // Two ResultValue fields with only :type -> valid
        let fields = vec![
            make_argument(0, "ctrl"),
            make_argument(1, "tgt"),
            make_result(2, "ctrl_out"),
            make_result(3, "tgt_out"),
        ];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse(
            "$cnot {ctrl}, {tgt} -> {ctrl_out:type}, {tgt_out:type}",
            None,
        )
        .unwrap();

        let result = validate_format(&stmt, &format, &fields).unwrap();
        assert_eq!(result.occurrences.len(), 4);
    }

    // ---- Body projection validation tests ----

    fn make_block(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::Block,
        }
    }

    fn make_cfg(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::CFG,
        }
    }

    #[test]
    fn ordered_graph_projections_require_a_consistent_pair() {
        let fields = vec![make_digraph(0, "body")];
        let stmt = make_stmt(fields.clone());
        for text in [
            "$op {body:statements}",
            "$op {body:yields}",
            "$op {body:statements} {body:statements} {body:yields}",
            "$op {body:body} {body:statements} {body:yields}",
            "$op {body:captures} {body:statements} {body:yields}",
            "$op {body} {body:statements} {body:yields}",
            // The statements are captured by counting braces.
            "$op {body:statements} return {body:yields}",
            "$op {{ {body:statements} return {body:yields}",
            // An ordered tail is literal, so its end is known.
            "$op {{ {body:statements} {body:ports} {body:yields} }}",
            "$op {{ {body:statements} return }} {body:yields}",
            // Without a tail nothing separates the statements from the yields.
            "$op ({body:ports}) {{ {body:statements} {body:yields} }}",
            // The exit is split off from the end, past SSA names and commas.
            "$op ({body:ports}) {{ {body:statements} out %done {body:yields} }}",
            "$op ({body:ports}) {{ {body:statements} , {body:yields} }}",
        ] {
            let fmt = Format::parse(text, None).unwrap();
            assert!(validate_format(&stmt, &fmt, &fields).is_err(), "{text}");
        }
        for text in [
            "$op {{ {body:statements} return {body:yields} }}",
            "$op ({body:ports}) {{ {body:statements} return now {body:yields} }}",
            "$op ({body:ports}) {{ {body:statements} out , {body:yields} }}",
        ] {
            let fmt = Format::parse(text, None).unwrap();
            validate_format(&stmt, &fmt, &fields).unwrap_or_else(|err| panic!("{text}: {err}"));
        }
    }

    #[test]
    fn body_projections_are_braced_and_required() {
        let fields = vec![make_digraph(0, "body")];
        let stmt = make_stmt(fields.clone());
        for text in [
            "$op ({body:ports}) {body:body}",
            "$op ({body:ports}) {{ {body:body} done }}",
            "$op ({body:ports}) [{{ {body:body} }}]",
        ] {
            let fmt = Format::parse(text, None).unwrap();
            assert!(validate_format(&stmt, &fmt, &fields).is_err(), "{text}");
        }
    }

    #[test]
    fn literal_braces_only_delimit_bodies() {
        let fields = vec![make_cfg(0, "body")];
        let stmt = make_stmt(fields.clone());
        for text in [
            "$op {{ {body} }}",
            "$op {{ }} {{ {body:body} }}",
            "$op {{ {body:body} }} }}",
            "$op {{ {{ {body:body} }}",
        ] {
            let fmt = Format::parse(text, None).unwrap();
            assert!(validate_format(&stmt, &fmt, &fields).is_err(), "{text}");
        }
    }

    fn make_digraph(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::DiGraph,
        }
    }

    #[test]
    fn complete_digraph_projections_are_valid() {
        let fields = vec![make_digraph(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse(
            "({body:ports}) captures ({body:captures}) {{ {body:body} }}",
            None,
        )
        .unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }

    #[test]
    fn incomplete_digraph_projections_are_invalid() {
        // Only :body without :ports and :captures
        let fields = vec![make_digraph(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{{ {body:body} }}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains(":ports"),
            "Error should mention missing :ports: {}",
            err
        );
    }

    #[test]
    fn body_projection_on_cfg_is_valid() {
        let fields = vec![make_cfg(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{{ {body:body} }}", None).unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }

    #[test]
    fn args_projection_on_block_is_valid() {
        let fields = vec![make_block(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("({body:args}) {{ {body:body} }}", None).unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }

    #[test]
    fn ports_projection_on_cfg_is_invalid() {
        let fields = vec![make_cfg(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{body:ports}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains(":ports"),
            "Error should mention :ports: {}",
            err
        );
    }

    #[test]
    fn args_projection_on_cfg_is_invalid() {
        let fields = vec![make_cfg(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{body:args}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains(":args"),
            "Error should mention :args: {}",
            err
        );
    }

    #[test]
    fn body_projection_on_value_is_invalid() {
        let fields = vec![make_value(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{{ {body:body} }}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains(":body"),
            "Error should mention :body: {}",
            err
        );
    }

    #[test]
    fn captures_projection_on_block_is_invalid() {
        let fields = vec![make_block(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{body:captures}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains(":captures"),
            "Error should mention :captures: {}",
            err
        );
    }

    #[test]
    fn yields_requires_a_directed_graph() {
        let fields = vec![make_value(0, "body")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("{body:yields}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(err.to_string().contains("single DiGraph"));
    }

    // ---- Optional section validation tests ----

    fn make_option_result(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Option,
            data: FieldData::Result {
                ssa_type: syn::parse_quote!(MyType),
                is_auto_placeholder: false,
            },
        }
    }

    fn make_vec_result(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Vec,
            data: FieldData::Result {
                ssa_type: syn::parse_quote!(MyType),
                is_auto_placeholder: false,
            },
        }
    }

    fn make_option_value(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Single,
            data: FieldData::Value {
                ty: syn::parse_quote!(::std::option::Option<i64>),
                default: None,
                into: false,
                extra: ChumskyFieldAttrs::default(),
            },
        }
    }

    fn make_vec_value(index: usize, name: &str) -> FieldInfo<ChumskyLayout> {
        FieldInfo {
            index,
            ident: Some(syn::Ident::new(name, proc_macro2::Span::call_site())),
            collection: Collection::Vec,
            data: FieldData::Value {
                ty: syn::parse_quote!(i64),
                default: None,
                into: false,
                extra: ChumskyFieldAttrs::default(),
            },
        }
    }

    #[test]
    fn validation_optional_section_with_option_field_is_valid() {
        let fields = vec![make_argument(0, "cond"), make_option_result(1, "result")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$if {cond}[ -> {result:type}]", None).unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }

    #[test]
    fn validation_optional_section_with_vec_field_is_valid() {
        let fields = vec![make_argument(0, "target"), make_vec_result(1, "results")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$call {target}[ -> {results:type}]", None).unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }

    #[test]
    fn validation_bare_field_inside_optional_is_invalid() {
        // Single (non-collection) field inside [...] -> error
        let fields = vec![make_argument(0, "cond"), make_result(1, "result")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$if {cond}[ -> {result:type}]", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains("Option<T>") || err.to_string().contains("Vec<T>"),
            "Error should mention Option or Vec: {}",
            err
        );
    }

    #[test]
    fn validation_fixed_storage_inside_optional_is_invalid() {
        for shape in [
            StorageShape::Array(syn::parse_quote!(2)),
            StorageShape::Array(syn::parse_quote!(N)),
            StorageShape::BoxedArray(syn::parse_quote!(2)),
            StorageShape::BoxedSingle,
        ] {
            let mut result = make_result(1, "outs");
            result.collection = Collection::Storage(Box::new(SsaStorage {
                ty: syn::parse_quote!(Outs),
                shape: shape.clone(),
                item: "ResultValue",
            }));
            let fields = vec![make_argument(0, "x"), result];
            let stmt = make_stmt(fields.clone());
            let format = Format::parse("$op {x}[ -> {outs:type}]", None).unwrap();
            let err = validate_format(&stmt, &format, &fields).unwrap_err();
            assert!(err.to_string().contains("fixed length"), "{shape:?}: {err}");
        }
    }

    #[test]
    fn validation_option_field_outside_optional_is_invalid() {
        // Option<T> field referenced outside [...] -> error
        let fields = vec![make_argument(0, "x"), make_option_value(1, "y")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$op {x}, {y}", None).unwrap();
        let err = validate_format(&stmt, &format, &fields).unwrap_err();
        assert!(
            err.to_string().contains("outside of an optional section"),
            "Error should mention outside optional: {}",
            err
        );
    }

    #[test]
    fn validation_nested_optional_is_invalid() {
        // Nested [...] inside [...] -> compile error
        let result = Format::parse("$op {x}[[ -> {y}]]", None);
        // Note: [[ is an escaped bracket, not nested [...].
        // To test actual nesting we'd need [ inside [...], but the parser
        // doesn't allow [ inside an optional section (it's consumed by the
        // outer [...] parsing). Nesting is structurally prevented by the parser.
        // The validation check exists for safety if the parser is ever changed.
        assert!(
            result.is_ok(),
            "Escaped brackets should be valid: {:?}",
            result
        );
    }

    #[test]
    fn validation_vec_field_outside_optional_is_valid() {
        // Vec<T> field outside [...] -> OK (they handle emptiness via separator)
        let fields = vec![make_argument(0, "x"), make_vec_value(1, "items")];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$op {x}, {items}", None).unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }

    #[test]
    fn validation_multiple_optional_sections_are_valid() {
        let fields = vec![
            make_argument(0, "x"),
            make_option_result(1, "a"),
            make_option_result(2, "b"),
        ];
        let stmt = make_stmt(fields.clone());
        let format = Format::parse("$op {x}[ -> {a:type}][ -> {b:type}]", None).unwrap();
        assert!(validate_format(&stmt, &format, &fields).is_ok());
    }
}
