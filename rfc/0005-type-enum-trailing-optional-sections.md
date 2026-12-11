# RFC 0005: Trailing Optional Sections for Type Enums

- **Status**: Draft
- **Authors**: ystade, claude
- **Created**: 2026-12-11
- **Last Updated**: 2026-12-11
- **Depends on**: type enums with fields (PR #937, including tight angle-bracket spacing)

## Summary

Extend type-enum `#[chumsky(format = "...")]` strings with a **trailing
optional section** written `[...]`, so a variant can omit a suffix of its
fields when they equal `Default::default()`. The brackets themselves are
omitted when every field inside is default. A non-trailing default that must
still appear (because a later field is non-default) prints and parses as
`?`.

This is **type-enum only**. Statement formats already use `[...]` for a
different, all-or-nothing `Option`/`Vec` rule; that meaning is unchanged.

## Motivation

Type enums today require every interpolated field to appear in the printed
text. Many value types have a natural "unknown" / default payload that
authors want to leave out at the end of the spelling:

```text
Grid                 // rows, cols, depth all default
Grid[4]              // only rows known
Grid[4, ?]           // rows known, cols default, depth known → needs `?`
Grid[4, 2, 3]        // all known
```

Named fields need the same shape:

```text
Wave                 // kind and length default
Wave[real]           // only kind known
Wave[real, 10]       // both known
```

Hand-written parsers exist for these forms today. The derive should cover
them so value types stay in the type-enum path.

## Design

### Syntax

A type-enum format may contain **at most one** optional section, written with
unescaped `[` … `]`, and it must be a **suffix** of the format: nothing may
follow the closing `]`.

```text
format         ::= (literal | field)* [ trailing_optional ]
trailing_optional ::= '[' part (',' part)* ']'
part           ::= (literal | field)+
```

Examples:

```rust
#[chumsky(format = "Grid[{0}, {1}, {2}]")]
Grid(Index, Index, Index),

#[chumsky(format = "Wave[{kind}, {length}]")]
Wave { kind: Kind, length: Index },

#[chumsky(format = "Boxed[[{0}]][{1}]")]
// literal brackets via `[[` / `]]`, then a trailing optional section
BoxedSized(Shape, Index),
```

#### Coexistence with `[[` / `]]`

Escaped brackets remain literal `[` / `]` tokens, as today. They never open
or close an optional section. A format that needs both literal brackets and a
trailing optional section uses escapes for the literals:

```text
"Wrap[[{0}]][{1}]"   → prints `Wrap[small]` or `Wrap[small][3]`
```

#### Coexistence with statement optional sections

| | Statements | Type enums (this RFC) |
|--|------------|------------------------|
| Syntax | `[...]` | `[...]` (same tokens) |
| Who | dialects / languages with `#[kirin(type)]` | type enums only |
| Fields inside | `Option<T>` or `Vec<T>` | plain `T: Default + PartialEq + Display + HasParser` |
| Print | all-or-nothing (first field present?) | omit longest **trailing** run of `Default` parts; use `?` for non-trailing defaults |
| Parse | absent → `None` / empty `Vec` | absent suffix → `Default`; `?` → `Default` |
| Nesting | forbidden | forbidden |
| Position | anywhere in the format | **trailing only** (suffix of the format) |

Detection already keeps statement enums off the type-enum path
(`#[kirin(type)]`, `$keyword`, IR fields, …). A format that used to be a type
enum could not contain `[...]` at all (detection rejected it). Enabling
trailing optionals for type enums therefore does not change the meaning of
any format that compiled before.

#### Nesting

Nested `[...]` inside a trailing optional section is **rejected**, matching
statements. Authors that need structure inside a part use a nested type enum
field, not a nested section.

### Field rules

1. Every field of the variant still appears **exactly once** in the format
   (required or optional section).
2. Every field whose reference lies **inside** the trailing optional section
   must implement `Default + PartialEq` (in addition to the usual
   `HasParser<'t, Output = Self> + Display` bounds).
3. Fields **outside** the section keep today's bounds only.
4. The section may contain literals (commas, keywords) between fields; those
   literals are printed only for parts that are present (see Printing).

`Option<T>` / `Vec<T>` are **not** required and are **not** given statement
semantics inside a type-enum section. If a field type is `Option<T>`, its
`Default` is `None` and its `Display` / `HasParser` must make sense for that
type on their own.

### Printing

Let the optional section's **parts** be the comma-separated sequences inside
`[...]`. Each part owns the fields (and literals) between commas.

1. Evaluate each part's fields. A part is **default** when every field in it
   equals `Default::default()` (by `PartialEq`).
2. Drop the longest **trailing** run of default parts.
3. If no parts remain, print only the prefix outside the section (no
   brackets).
4. Otherwise print `[`, then the kept parts separated by `, `, then `]`.
5. Inside a kept part, a field that equals `Default` (because a later field
   in the same part, or a later kept part, forced the part to stay) prints
   as the token `?` instead of the field's `Display`. Literals in that part
   still print normally.

Worked examples for `Grid[{0}, {1}, {2}]` with `Default` written `⊥`:

| Value | Printed |
|-------|---------|
| `(⊥, ⊥, ⊥)` | `Grid` |
| `(4, ⊥, ⊥)` | `Grid[4]` |
| `(4, 2, ⊥)` | `Grid[4, 2]` |
| `(4, 2, 3)` | `Grid[4, 2, 3]` |
| `(4, ⊥, 3)` | `Grid[4, ?, 3]` |
| `(⊥, 2, 3)` | `Grid[?, 2, 3]` |
| `(⊥, ⊥, 3)` | `Grid[?, ?, 3]` |

### Parsing

1. Parse the mandatory prefix.
2. If the next token is not `[`, fill every optional-section field with
   `Default::default()` and succeed.
3. Otherwise parse `[`, then a comma-separated list of parts, then `]`.
4. Each part parses its fields with the field type's `HasParser`, **or** a
   single `?` token which binds `Default::default()` for every field in that
   part.
5. After `]`, any fields belonging to omitted trailing parts are filled with
   `Default::default()`.
6. Too many parts (more commas than the format allows) is an error. A missing
   `]` is an error. Trailing tokens after the variant remain an error at the
   `parse_ast` layer as today.

`?` is the lexer token `Token::QuestionMark`. It is only legal where a part's
fields would appear, not as a free-floating literal in the mandatory prefix
unless the format puts it there explicitly.

### Generated bounds

For a type enum variant with a trailing optional section, the derive adds:

- `FieldTy: HasParser<'t, Output = FieldTy> + Display` for every field (as
  today, plus `+ 't` / `Self: Clone + PartialEq` on the enum as today);
- `FieldTy: Default + PartialEq` for every field referenced inside the
  section.

### Detection changes

`VariantFormat::of` currently returns `None` on any `FormatElement::Optional`.
Under this RFC it accepts **one** trailing `Optional` whose inner elements
are only literals and default `{field}` interpolations, with the same
exactly-once field rule over the whole format. Other uses of `Optional`
(non-trailing, nested, empty of fields, projections, keywords) still
disqualify the enum from the type-enum path or, if the rest qualifies, fail
derive with a spanned error.

## Alternatives

### `Option<T>` fields with statement semantics

Reuse statement `[...]` rules (`Option`/`Vec`, all-or-nothing). Rejected:
downstream values are not naturally `Option`; "unknown" is a domain
`Default` (for example an index lattice top), and authors need **partial**
suffixes (`Grid[4]`), not only present/absent for the whole section.

### Nested / multiple optional sections

Allow `[...][...]` or nested sections for independent optional tails.
Rejected for v1: trailing-run omission already expresses prefix lengths; more
sections complicate parsing and conflict with the single trailing-section
rule. Can be revisited later without breaking this RFC if we require new
syntax.

### Per-field `#[chumsky(default)]` / `default = "..."` markers

Mark omittable fields in attributes instead of with `[...]`. Rejected: the
brackets are part of the surface syntax authors already write; putting
omissibility only in attributes would desync the format string from the
text. A field attribute could still be added later as an extra constraint,
but it is not sufficient alone.

### A different delimiter for type-enum optionals

e.g. `⟨...⟩` or `?...`. Rejected: `[...]` matches the written form and
`[[` / `]]` already free literal brackets; sharing the token with statements
is safe because the two paths never share a format.

## Compatibility

- **No existing format changes meaning.** Formats that compiled as type enums
  could not contain `[...]`. Statement `[...]` is unchanged.
- Unit and fieldful type enums without a trailing section keep today's
  codegen.
- Enums that somehow relied on detection *failing* because of `[...]` so they
  fell through to the dialect path would now become type enums if they
  otherwise qualify. None exist in-tree; dialects should keep
  `#[kirin(type)]` / `$keyword` / IR fields.

## Test plan

- Round-trip every prefix for a three-field `Grid` and a named `Wave`,
  including `?` in a non-trailing position and fully omitted brackets.
- Reject missing `]`, too many parts, and nested `[...]`.
- Insta snapshots for detection, `Display`, and `HasParser` codegen.
- Docs in the "Type Enums" section of `format.rs`.
- Confirm statement optional-section snapshots and round-trips are unchanged.

## Decisions

- A part with several fields accepts a **single** `?` that defaults every
  field in that part.
- A trailing section with no field references is **rejected**.
- When a type parameter appears only inside the section, the derive adds
  `T: Default + PartialEq` (along with the usual parser/display bounds) so
  generic type enums stay usable.
