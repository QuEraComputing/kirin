use kirin::ir::Dialect;
use kirin::parsers::chumsky::prelude::{Parser as _, just};
use kirin::parsers::{
    BoxedParser, HasParser, NameofSSAValue, ParseField, StrictList, SymbolName, Token, TokenInput,
    parse_ast,
};
use kirin_arith::ArithType;
use std::marker::PhantomData;

#[derive(Debug, Clone, PartialEq, Eq, Hash, HasParser)]
enum Stage {
    #[chumsky(format = "a")]
    A,
    #[chumsky(format = "b")]
    B,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{stage} v1 {entry}[memory {bytes}]")]
struct Header<'t> {
    stage: Stage,
    entry: SymbolName<'t>,
    bytes: Option<u64>,
}

#[test]
fn record_borrows_source_and_retains_spans() {
    let header = parse_ast::<Header>("a v1 @main memory 4096").unwrap();
    assert_eq!(header.stage, Stage::A);
    assert_eq!(header.entry.name, "main");
    assert_eq!(header.entry.span.into_range(), 5..10);
    assert_eq!(header.bytes, Some(4096));
    assert_eq!(parse_ast::<Header>("b v1 @test").unwrap().bytes, None);
    for invalid in [
        "c v1 @x",
        "a v2 @x",
        "a v1 x",
        "a v1 @x memory",
        "a v1 @x memory -1",
    ] {
        assert!(parse_ast::<Header>(invalid).is_err(), "{invalid}");
    }
}

/// The input lifetime may have any name.
#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "entry {entry}")]
struct Entry<'src> {
    entry: SymbolName<'src>,
}

#[test]
fn record_names_its_input_lifetime_freely() {
    assert_eq!(parse_ast::<Entry>("entry @f").unwrap().entry.name, "f");
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{name}: {ty}")]
struct Parameter<'t, T> {
    name: NameofSSAValue<'t>,
    ty: T,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "({args}) -> ({outputs})")]
struct Signature<'t, T> {
    #[chumsky(with = StrictList)]
    args: Vec<Parameter<'t, T>>,
    outputs: Vec<T>,
}

#[test]
fn nested_generic_records() {
    let sig = parse_ast::<Signature<Stage>>("(%x: a, %y: b) -> (b, a,)").unwrap();
    assert_eq!(sig.args[0].name.name, "x");
    assert_eq!(sig.args[1].ty, Stage::B);
    assert_eq!(sig.outputs, [Stage::B, Stage::A]);
    assert!(parse_ast::<Signature<Stage>>("(%x: a,) -> ()").is_err());
}

/// Owned generic records need no input lifetime and no parser bounds.
#[derive(Debug, Clone, PartialEq, Eq, Hash, HasParser)]
#[chumsky(value, format = "<{ty}>")]
struct Typed<T> {
    ty: T,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{first}[ or {second}] with {rest}")]
struct Choices<T> {
    first: Typed<T>,
    second: Option<Typed<T>>,
    #[chumsky(with = StrictList)]
    rest: Vec<Typed<T>>,
}

/// An owned record is an ordinary field of a dialect statement.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = ArithType, crate = kirin::ir)]
#[chumsky(format = "$annotate {note}")]
struct Annotate {
    note: Typed<Stage>,
}

#[test]
fn owned_generic_records() {
    let annotate = parse_ast::<Annotate>("annotate <b>").unwrap();
    assert_eq!(annotate.note, Typed { ty: Stage::B });
    let choices = parse_ast::<Choices<Stage>>("<a> or <b> with <b>, <a>").unwrap();
    assert_eq!(choices.first, Typed { ty: Stage::A });
    assert_eq!(choices.second, Some(Typed { ty: Stage::B }));
    assert_eq!(choices.rest.len(), 2);
    let choices = parse_ast::<Choices<Stage>>("<b> with").unwrap();
    assert_eq!(choices.second, None);
    assert!(choices.rest.is_empty());
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "[{outputs} =] op({args})")]
struct Invocation<'t> {
    #[chumsky(with = StrictList::<1>)]
    outputs: Vec<NameofSSAValue<'t>>,
    #[chumsky(with = StrictList)]
    args: Vec<NameofSSAValue<'t>>,
}

#[test]
fn optional_list_requires_an_element_if_present() {
    let inv = parse_ast::<Invocation>("%x, %y = op(%z)")
        .unwrap()
        .into_root();
    assert_eq!(inv.outputs[1].name, "y");
    assert_eq!(inv.args[0].name, "z");
    assert!(parse_ast::<Invocation>("op()").unwrap().outputs.is_empty());
    for invalid in ["= op()", "%x, = op()", "op(%x,)"] {
        assert!(parse_ast::<Invocation>(invalid).is_err(), "{invalid}");
    }
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Mode {
    #[chumsky(format = "$default")]
    Default,
    #[chumsky(format = "memory {bytes}")]
    Limit { bytes: u64 },
}

#[test]
fn owned_value_enum_parses_only_the_chosen_variant() {
    assert_eq!(parse_ast::<Mode>("default").unwrap(), Mode::Default);
    assert_eq!(
        parse_ast::<Mode>("memory 32").unwrap(),
        Mode::Limit { bytes: 32 }
    );
    assert!(parse_ast::<Mode>("memory").is_err());
}

/// More than eight variants, most led by a keyword, so the parser
/// dispatches by keyword and groups its alternatives.
#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Setting<'t> {
    #[chumsky(format = "$off")]
    Off,
    #[chumsky(format = "$on")]
    On,
    #[chumsky(format = "$limit.soft {bytes}")]
    SoftLimit { bytes: u64 },
    #[chumsky(format = "$limit {bytes}")]
    Limit { bytes: u64 },
    #[chumsky(format = "$entry {name}")]
    Entry { name: SymbolName<'t> },
    #[chumsky(format = "$stage {stage}")]
    Stage { stage: Stage },
    #[chumsky(format = "$names ({names})")]
    Names { names: Vec<NameofSSAValue<'t>> },
    #[chumsky(format = "$pair {a}, {b}")]
    Pair { a: u64, b: u64 },
    #[chumsky(format = "$header {header}")]
    Header { header: Header<'t> },
    #[chumsky(format = "{name} = {value}")]
    Assign {
        name: NameofSSAValue<'t>,
        value: u64,
    },
}

#[test]
fn wide_value_enum_dispatches_by_keyword() {
    let parse = |text| parse_ast::<Setting>(text).map(|parsed| parsed.into_root());
    assert_eq!(parse("off").unwrap(), Setting::Off);
    assert_eq!(parse("on").unwrap(), Setting::On);
    assert_eq!(parse("limit 3").unwrap(), Setting::Limit { bytes: 3 });
    assert_eq!(
        parse("limit.soft 4").unwrap(),
        Setting::SoftLimit { bytes: 4 }
    );
    assert!(matches!(parse("entry @f").unwrap(), Setting::Entry { name } if name.name == "f"));
    assert_eq!(
        parse("stage b").unwrap(),
        Setting::Stage { stage: Stage::B }
    );
    assert!(
        matches!(parse("names (%a, %b)").unwrap(), Setting::Names { names } if names.len() == 2)
    );
    assert_eq!(parse("pair 1, 2").unwrap(), Setting::Pair { a: 1, b: 2 });
    assert!(matches!(
        parse("header a v1 @m memory 8").unwrap(),
        Setting::Header { header } if header.bytes == Some(8)
    ));
    assert!(matches!(
        parse("%x = 5").unwrap(),
        Setting::Assign { value: 5, .. }
    ));
    for invalid in ["of", "limit", "limit.hard 3", "pair 1", "%x = @f"] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}

/// A value is classified as a value whatever its type is named, so records
/// named like IR handles nest, directly or qualified.
mod named_like_ir {
    use kirin::parsers::HasParser;

    #[derive(Debug, Clone, PartialEq, HasParser)]
    #[chumsky(value, format = "sym {id}")]
    pub struct Symbol {
        pub id: u64,
    }
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "fn {sig} at {at}[ or {alt}] in {all}")]
struct Func<'t> {
    sig: Signature<'t, Stage>,
    at: named_like_ir::Symbol,
    alt: Option<named_like_ir::Symbol>,
    all: Vec<named_like_ir::Symbol>,
}

#[test]
fn records_named_like_ir_handles_nest() {
    let func = parse_ast::<Func>("fn (%x: a) -> (b) at sym 1 in sym 2, sym 3").unwrap();
    assert_eq!(func.sig.args[0].name.name, "x");
    assert_eq!(func.at, named_like_ir::Symbol { id: 1 });
    assert_eq!(func.alt, None);
    assert_eq!(func.all.len(), 2);
}

/// A field outside the format takes its default.
#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "<{x}>")]
struct Defaulted {
    x: u64,
    #[kirin(default)]
    cache: Vec<u8>,
    #[kirin(default = 7)]
    seven: u64,
}

#[test]
fn record_fields_outside_the_format_take_defaults() {
    let value = parse_ast::<Defaulted>("<3>").unwrap();
    assert_eq!(
        value,
        Defaulted {
            x: 3,
            cache: Vec::new(),
            seven: 7
        }
    );
}

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "metadata {value}")]
struct WithMetadata {
    value: i64,
    #[kirin(default)]
    marker: PhantomData<Self>,
}

#[test]
fn defaulted_self_metadata_does_not_make_the_grammar_recursive() {
    let parsed = parse_ast::<WithMetadata>("metadata 42").unwrap();
    assert_eq!(parsed.value, 42);
    assert_eq!(parsed.marker, PhantomData);
}

/// Parses the word `marker` without parsing `T`.
struct MarkerWord;

impl<'t, T: 't> ParseField<'t, PhantomData<T>> for MarkerWord {
    type Parsed = PhantomData<T>;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        just(Token::Identifier("marker")).to(PhantomData).boxed()
    }
}

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "{marker} {value}")]
struct WithAdapter {
    #[chumsky(with = MarkerWord)]
    marker: PhantomData<Self>,
    value: i64,
}

#[test]
fn an_adapter_may_parse_a_field_that_names_its_own_type() {
    let parsed = parse_ast::<WithAdapter>("marker 42").unwrap();
    assert_eq!(parsed.value, 42);
}

trait ValueType {
    type Out;
}

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "projected {value}")]
struct WithProjection {
    value: <Self as ValueType>::Out,
}

impl ValueType for WithProjection {
    type Out = i64;
}

#[test]
fn associated_types_of_self_do_not_make_the_grammar_recursive() {
    let parsed = parse_ast::<WithProjection>("projected 42").unwrap();
    assert_eq!(parsed.value, 42);
}

/// Parses only its value, never `T`.
#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "tagged {value}")]
struct Tagged<T> {
    value: i64,
    #[kirin(default)]
    marker: PhantomData<T>,
}

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "wrapped {inner}")]
struct WithTagged {
    inner: Tagged<Self>,
}

#[test]
fn a_wrapper_that_does_not_parse_its_argument_may_name_self() {
    let parsed = parse_ast::<WithTagged>("wrapped tagged 42").unwrap();
    assert_eq!(parsed.inner.value, 42);
}

trait HasLen {
    const LEN: usize;
}

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "array {values}")]
struct WithLength {
    values: [i64; <Self as HasLen>::LEN],
}

impl HasLen for WithLength {
    const LEN: usize = 2;
}

#[test]
fn an_array_length_may_name_self() {
    let parsed = parse_ast::<WithLength>("array 1, 2").unwrap();
    assert_eq!(parsed.values, [1, 2]);
}

#[derive(Clone, Debug, PartialEq, HasParser, kirin::parsers::PrettyPrint)]
#[chumsky(value)]
enum RootTy {
    #[chumsky(format = "int")]
    Int,
    #[chumsky(format = "ptr[[{0}]]")]
    Ptr(Box<crate::RootTy>),
}

#[test]
fn crate_qualified_recursive_values_roundtrip() {
    let source = "ptr[ptr[int]]";
    assert_eq!(parse_ast::<RootTy>(source).unwrap().to_string(), source);
}

/// A value that contains itself directly and through lists, maps, optional
/// sections and wrapper types.
mod recursive_values {
    use std::collections::{BTreeMap, HashMap};
    use std::hash::Hash;

    use kirin::parsers::StrictList;
    use kirin::prelude::{HasParser, PrettyPrint};

    use super::parse_ast;

    #[test]
    fn recursive_signatures_borrow_from_the_input() {
        use kirin::ir::Signature;
        use kirin::parsers::DirectlyParsable;

        #[derive(Clone, Debug, PartialEq, HasParser)]
        #[chumsky(value)]
        enum BorrowedTy<'t> {
            #[chumsky(format = "var {0}")]
            Var(&'t str),
            #[chumsky(format = "fn {0}")]
            Function(Box<Signature<Self>>),
        }

        impl DirectlyParsable for BorrowedTy<'_> {}

        fn assert_directly_parsable<T: DirectlyParsable>(_: &T) {}

        let source = String::from("fn (var x) -> var y");
        let parsed = parse_ast::<BorrowedTy>(&source).unwrap().into_root();
        let BorrowedTy::Function(signature) = parsed else {
            panic!("expected a function type");
        };
        assert_directly_parsable(signature.as_ref());
        assert_eq!(
            *signature,
            Signature::new()
                .takes([BorrowedTy::Var("x")])
                .returns(BorrowedTy::Var("y"))
        );
    }

    /// Reads its own brackets before `T`.
    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value, format = "list[[{item}]]")]
    struct List<T> {
        item: Box<T>,
    }

    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value)]
    enum Ty {
        #[chumsky(format = "int")]
        Int,
        #[chumsky(format = "ptr[[{0}]]")]
        Ptr(Box<Ty>),
        #[chumsky(format = "ref[[{0}]]")]
        Ref(Box<crate::recursive_values::Ty>),
        #[chumsky(format = "fn({0}, {1})")]
        Function(Box<Self>, Box<self::Ty>),
        #[chumsky(format = "{0}")]
        List(List<Self>),
    }

    fn assert_roundtrip<T>(text: &str)
    where
        T: for<'t> HasParser<'t, Output = T> + std::fmt::Display,
    {
        assert_eq!(parse_ast::<T>(text).unwrap().to_string(), text);
    }

    #[test]
    fn recursive_values_roundtrip() {
        for text in [
            "int",
            "ptr[ptr[int]]",
            "ref[ptr[ref[int]]]",
            "fn(ptr[int], list[fn(int, int)])",
            "list[list[ptr[list[int]]]]",
        ] {
            assert_roundtrip::<Ty>(text);
        }
        let depth = 100;
        assert_roundtrip::<Ty>(&format!("{}int{}", "ptr[".repeat(depth), "]".repeat(depth)));
    }

    #[test]
    fn nested_errors_point_at_the_inner_token() {
        let errors = parse_ast::<Ty>("ptr[list[float]]").unwrap_err();
        assert_eq!((errors[0].span.start, errors[0].span.end), (9, 14));
        assert!(errors[0].message.contains("'int'"), "{}", errors[0].message);
    }

    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value)]
    enum Tree<T> {
        #[chumsky(format = "leaf {0}")]
        Leaf(T),
        #[chumsky(format = "node({0}, {1})")]
        Node(Box<Tree<T>>, List<Tree<T>>),
    }

    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value)]
    enum Flip<A, const N: usize, B> {
        #[chumsky(format = "first {0}")]
        First(A),
        #[chumsky(format = "second {0}")]
        Second(Box<B>),
        #[chumsky(format = "flip({0})")]
        Swap(Box<Flip<B, { N }, A>>),
    }

    #[test]
    fn recursive_values_can_swap_type_arguments() {
        assert_roundtrip::<Flip<i64, 2, bool>>("flip(first true)");
        assert_roundtrip::<Flip<i64, 2, bool>>("flip(second 42)");
    }

    #[test]
    fn generic_recursive_values_roundtrip() {
        assert_roundtrip::<Tree<i64>>("node(node(leaf 1, list[leaf 2]), list[leaf 3])");
        assert_roundtrip::<Tree<Ty>>("node(leaf ptr[int], list[leaf int])");
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value)]
    enum MapFlip<A, const N: usize, B> {
        #[chumsky(format = "first({0})")]
        First(BTreeMap<A, i64>),
        #[chumsky(format = "second {0}")]
        Second(B),
        #[chumsky(format = "list({0})")]
        List(#[chumsky(with = StrictList::<1>)] Vec<A>),
        #[chumsky(format = "flip({0})")]
        Swap(Box<MapFlip<B, N, A>>),
    }

    #[test]
    fn swapped_parameters_keep_map_and_adapter_bounds() {
        let map = parse_ast::<MapFlip<i64, 2, bool>>("flip(first(true: 42))").unwrap();
        assert_eq!(
            map.into_root(),
            MapFlip::Swap(Box::new(MapFlip::First(BTreeMap::from([(true, 42)]))))
        );
        let list = parse_ast::<MapFlip<i64, 2, bool>>("flip(list(false))").unwrap();
        assert_eq!(
            list.into_root(),
            MapFlip::Swap(Box::new(MapFlip::List(vec![false])))
        );
        assert!(parse_ast::<MapFlip<i64, 2, bool>>("flip(list())").is_err());
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value)]
    enum Rotation<A, B, C> {
        #[chumsky(format = "map({0})")]
        Map(BTreeMap<A, i64>),
        #[chumsky(format = "pair({0}, {1})")]
        Pair(B, C),
        #[chumsky(format = "rotate({0})")]
        Rotate(Box<Rotation<B, C, A>>),
    }

    #[test]
    fn recursive_bounds_follow_more_than_one_rotation() {
        let text = "rotate(rotate(map(true: 42)))";
        let value = parse_ast::<Rotation<i64, String, bool>>(text).unwrap();
        assert_eq!(
            value.into_root(),
            Rotation::Rotate(Box::new(Rotation::Rotate(Box::new(Rotation::Map(
                BTreeMap::from([(true, 42)])
            )))))
        );
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "map({children})")]
    struct NamedTree<K> {
        children: BTreeMap<K, Self>,
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "map({children})")]
    struct UnorderedTree<K: Eq + Hash> {
        children: HashMap<K, Self>,
    }

    #[test]
    fn recursive_maps_infer_parser_bounds() {
        let ordered = parse_ast::<NamedTree<i64>>("map(1: map(2: map()))").unwrap();
        assert!(ordered.children[&1].children[&2].children.is_empty());

        let unordered = parse_ast::<UnorderedTree<i64>>("map(1: map(2: map()))").unwrap();
        assert!(unordered.children[&1].children[&2].children.is_empty());
    }

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, HasParser)]
    #[chumsky(value, format = "ordered({entries})")]
    struct OrderedKeys<T> {
        entries: BTreeMap<Self, T>,
    }

    #[derive(Clone, Debug, HasParser)]
    #[chumsky(value, format = "hashed {id} ({entries})")]
    struct HashedKeys<T> {
        id: T,
        entries: HashMap<Self, i64>,
    }

    // Key identity depends only on the id.
    impl<T: PartialEq> PartialEq for HashedKeys<T> {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }

    impl<T: Eq> Eq for HashedKeys<T> {}

    impl<T: Hash> Hash for HashedKeys<T> {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            self.id.hash(state);
        }
    }

    #[test]
    fn recursive_map_keys_preserve_order_and_hash_bounds() {
        let ordered = parse_ast::<OrderedKeys<i64>>("ordered(ordered(): 1)").unwrap();
        assert_eq!(ordered.entries.values().next(), Some(&1));
        let hashed = parse_ast::<HashedKeys<i64>>("hashed 1 (hashed 2 (): 3)").unwrap();
        assert_eq!(hashed.entries.values().next(), Some(&3));
    }

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, HasParser, PrettyPrint)]
    #[chumsky(value, format = "pair({first}, {second})")]
    struct Pair<T, U> {
        first: T,
        second: Box<U>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, HasParser)]
    #[chumsky(value, format = "keys({entries})")]
    struct WrappedKeys<T> {
        entries: BTreeMap<Pair<T, Self>, i64>,
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "values({entries})")]
    struct WrappedValues<T> {
        entries: HashMap<i64, Pair<T, Self>>,
    }

    #[test]
    fn recursive_map_wrappers_infer_independent_parser_bounds() {
        let keys = parse_ast::<WrappedKeys<i64>>("keys(pair(1, keys()): 2)").unwrap();
        assert_eq!(keys.entries.keys().next().unwrap().first, 1);
        let values = parse_ast::<WrappedValues<i64>>("values(1: pair(2, values()))").unwrap();
        assert_eq!(values.entries[&1].first, 2);
    }

    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value)]
    enum Chain<T> {
        #[chumsky(format = "end")]
        End,
        #[chumsky(format = "{0}")]
        Link(Pair<T, Self>),
    }

    #[test]
    fn recursive_wrapper_infers_parser_and_display_bounds() {
        assert_roundtrip::<Chain<i64>>("pair(1, pair(2, end))");
    }

    #[derive(PrettyPrint)]
    #[chumsky(value)]
    enum Signature {
        #[chumsky(format = "int")]
        Int,
        #[chumsky(format = "{0} -> {1}")]
        Arrow(Box<Self>, Box<Self>),
    }

    #[test]
    fn printer_only_formats_can_start_with_self() {
        let arrow = Signature::Arrow(Box::new(Signature::Int), Box::new(Signature::Int));
        assert_eq!(arrow.to_string(), "int -> int");
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "{value} ({children})")]
    struct StrictTree<T> {
        value: T,
        #[chumsky(with = StrictList)]
        children: Vec<StrictTree<T>>,
    }

    #[test]
    fn strict_lists_can_hold_generic_recursive_values() {
        let tree = parse_ast::<StrictTree<i64>>("1 (2 (), 3 ())").unwrap();
        assert_eq!(tree.children[1].value, 3);
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "{items} {next}")]
    struct StrictPrefix {
        #[chumsky(with = StrictList::<1>)]
        items: Vec<i64>,
        next: Vec<Self>,
    }

    #[test]
    fn non_empty_strict_list_prefix_allows_recursion() {
        let value = parse_ast::<StrictPrefix>("1, 2 3").unwrap();
        assert_eq!(value.items, [1, 2]);
        assert_eq!(value.next[0].items, [3]);
        assert!(value.next[0].next.is_empty());
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "item {id} ({children}) <{named}>[then {next}]")]
    struct Item {
        id: i64,
        children: Vec<Item>,
        named: BTreeMap<String, Item>,
        next: Option<Box<Item>>,
    }

    #[test]
    fn collections_and_optional_sections_may_hold_the_value() {
        let item = parse_ast::<Item>(
            "item 1 (item 2 () <>, item 3 () <>) <\"a\": item 4 () <>> then item 5 () <>",
        )
        .unwrap();
        assert_eq!(
            item.children.iter().map(|c| c.id).collect::<Vec<_>>(),
            [2, 3]
        );
        assert_eq!(item.named["a"].id, 4);
        assert_eq!(item.next.as_ref().unwrap().id, 5);
    }
}

/// Names that the parser prelude or the generated code could shadow.
mod shadowed_names {
    use kirin::parsers::HasParser;

    pub type Input = i64;
    pub type Token = i64;

    #[derive(Clone, Debug, PartialEq, HasParser)]
    #[chumsky(value, format = "{input}, {token}")]
    pub struct Fields {
        pub input: Input,
        pub token: Token,
    }

    #[derive(Clone, Debug, PartialEq, HasParser)]
    pub enum Parser {
        #[chumsky(format = "a")]
        A,
    }
}

#[test]
fn user_types_may_share_names_with_the_parser_prelude() {
    let fields = parse_ast::<shadowed_names::Fields>("1, 2").unwrap();
    assert_eq!((fields.input, fields.token), (1, 2));
    let parsed = parse_ast::<shadowed_names::Parser>("a").unwrap();
    assert_eq!(parsed.into_root(), shadowed_names::Parser::A);
}
