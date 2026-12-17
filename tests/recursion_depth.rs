//! Deep and wide dialect composition must stay within rustc's default
//! recursion limit, and deep nesting must cost heap rather than stack.
use kirin::parsers::ParseModuleText;
use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Base {
    #[chumsky(format = "$leaf {body}")]
    Leaf { body: DiGraph },
    #[chumsky(format = "$wait {ticks}")]
    Wait { ticks: u32 },
}

// Each level wraps the previous one under a namespace and adds a statement
// with its own body, so every nested body parses the outermost language.
macro_rules! chain {
    ($inner:ident $(, $name:ident $kw:literal)*) => { chain!(@ $inner $(, $name $kw)*); };
    (@ $inner:ident) => {};
    (@ $inner:ident, $name:ident $kw:literal $(, $rest:ident $rkw:literal)*) => {
        #[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
        #[kirin(type = ArithType)]
        enum $name {
            #[wraps]
            #[chumsky(format = "n")]
            Inner($inner),
            #[chumsky(format = $kw)]
            Own { body: DiGraph },
        }
        chain!(@ $name $(, $rest $rkw)*);
    };
}

chain!(
    Base,
    L1 "$l1 {body}",
    L2 "$l2 {body}",
    L3 "$l3 {body}",
    L4 "$l4 {body}",
    L5 "$l5 {body}",
    L6 "$l6 {body}",
    L7 "$l7 {body}",
    L8 "$l8 {body}",
    L9 "$l9 {body}",
    L10 "$l10 {body}",
    L11 "$l11 {body}",
    L12 "$l12 {body}",
    L13 "$l13 {body}",
    L14 "$l14 {body}",
    L15 "$l15 {body}",
    L16 "$l16 {body}",
    L17 "$l17 {body}",
    L18 "$l18 {body}",
    L19 "$l19 {body}",
    L20 "$l20 {body}",
    L21 "$l21 {body}",
    L22 "$l22 {body}",
    L23 "$l23 {body}",
    L24 "$l24 {body}"
);

#[test]
fn deep_wrapper_chain_reaches_the_host_from_every_level() {
    let n = "n.".repeat(24);
    let text = format!(
        "{n}leaf digraph ^a {{\n  l24 digraph ^b {{\n    n.l23 digraph ^c {{\n      {n}wait 1;\n    }};\n  }};\n}}"
    );
    let (stage, stmt) = roundtrip::emit_statement::<L24>(&text, &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), text);
}

// A generic host stacks projections inside a single type.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum G<L: Dialect<Type = ArithType>> {
    #[wraps]
    #[chumsky(format = "g")]
    Inner(L),
    #[chumsky(format = "$own {body}")]
    Own { body: DiGraph },
}

type G12 = G<G<G<G<G<G<G<G<G<G<G<G<Base>>>>>>>>>>>>;

#[test]
fn deep_generic_host_chain() {
    let g = "g.".repeat(12);
    let text = format!("{g}leaf digraph ^a {{\n  own digraph ^b {{\n    {g}wait 2;\n  }};\n}}");
    let (stage, stmt) = roundtrip::emit_statement::<G12>(&text, &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), text);
}

// Width and recursion together: every alternative of a wide choice owns a
// body that re-enters the whole language.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum WideRecursive {
    #[chumsky(format = "$w0 {body}")]
    W0 { body: DiGraph },
    #[chumsky(format = "$w1 {body}")]
    W1 { body: DiGraph },
    #[chumsky(format = "$w2 {body}")]
    W2 { body: DiGraph },
    #[chumsky(format = "$w3 {body}")]
    W3 { body: DiGraph },
    #[chumsky(format = "$w4 {body}")]
    W4 { body: DiGraph },
    #[chumsky(format = "$w5 {body}")]
    W5 { body: DiGraph },
    #[chumsky(format = "$w6 {body}")]
    W6 { body: DiGraph },
    #[chumsky(format = "$w7 {body}")]
    W7 { body: DiGraph },
    #[chumsky(format = "$w8 {body}")]
    W8 { body: DiGraph },
    #[chumsky(format = "$w9 {body}")]
    W9 { body: DiGraph },
    #[chumsky(format = "$w10 {body}")]
    W10 { body: DiGraph },
    #[chumsky(format = "$w11 {body}")]
    W11 { body: DiGraph },
    #[chumsky(format = "$w12 {body}")]
    W12 { body: DiGraph },
    #[chumsky(format = "$w13 {body}")]
    W13 { body: DiGraph },
    #[chumsky(format = "$w14 {body}")]
    W14 { body: DiGraph },
    #[chumsky(format = "$w15 {body}")]
    W15 { body: DiGraph },
    #[chumsky(format = "$w16 {body}")]
    W16 { body: DiGraph },
    #[chumsky(format = "$w17 {body}")]
    W17 { body: DiGraph },
    #[chumsky(format = "$w18 {body}")]
    W18 { body: DiGraph },
    #[chumsky(format = "$w19 {body}")]
    W19 { body: DiGraph },
    #[chumsky(format = "$w20 {body}")]
    W20 { body: DiGraph },
    #[chumsky(format = "$w21 {body}")]
    W21 { body: DiGraph },
    #[chumsky(format = "$w22 {body}")]
    W22 { body: DiGraph },
    #[chumsky(format = "$w23 {body}")]
    W23 { body: DiGraph },
    #[chumsky(format = "$w24 {body}")]
    W24 { body: DiGraph },
    #[chumsky(format = "$w25 {body}")]
    W25 { body: DiGraph },
    #[chumsky(format = "$w26 {body}")]
    W26 { body: DiGraph },
    #[chumsky(format = "$w27 {body}")]
    W27 { body: DiGraph },
    #[chumsky(format = "$w28 {body}")]
    W28 { body: DiGraph },
    #[chumsky(format = "$w29 {body}")]
    W29 { body: DiGraph },
    #[chumsky(format = "$w30 {body}")]
    W30 { body: DiGraph },
    #[chumsky(format = "$w31 {body}")]
    W31 { body: DiGraph },
    #[chumsky(format = "$w32 {body}")]
    W32 { body: DiGraph },
    #[chumsky(format = "$w33 {body}")]
    W33 { body: DiGraph },
    #[chumsky(format = "$w34 {body}")]
    W34 { body: DiGraph },
    #[chumsky(format = "$w35 {body}")]
    W35 { body: DiGraph },
    #[chumsky(format = "$w36 {body}")]
    W36 { body: DiGraph },
    #[chumsky(format = "$w37 {body}")]
    W37 { body: DiGraph },
    #[chumsky(format = "$w38 {body}")]
    W38 { body: DiGraph },
    #[chumsky(format = "$w39 {body}")]
    W39 { body: DiGraph },
    #[chumsky(format = "$w40 {body}")]
    W40 { body: DiGraph },
    #[chumsky(format = "$w41 {body}")]
    W41 { body: DiGraph },
    #[chumsky(format = "$w42 {body}")]
    W42 { body: DiGraph },
    #[chumsky(format = "$w43 {body}")]
    W43 { body: DiGraph },
    #[chumsky(format = "$w44 {body}")]
    W44 { body: DiGraph },
    #[chumsky(format = "$w45 {body}")]
    W45 { body: DiGraph },
    #[chumsky(format = "$w46 {body}")]
    W46 { body: DiGraph },
    #[chumsky(format = "$w47 {body}")]
    W47 { body: DiGraph },
    #[chumsky(format = "$w48 {body}")]
    W48 { body: DiGraph },
    #[chumsky(format = "$w49 {body}")]
    W49 { body: DiGraph },
    #[chumsky(format = "$w50 {body}")]
    W50 { body: DiGraph },
    #[chumsky(format = "$w51 {body}")]
    W51 { body: DiGraph },
    #[chumsky(format = "$w52 {body}")]
    W52 { body: DiGraph },
    #[chumsky(format = "$w53 {body}")]
    W53 { body: DiGraph },
    #[chumsky(format = "$w54 {body}")]
    W54 { body: DiGraph },
    #[chumsky(format = "$w55 {body}")]
    W55 { body: DiGraph },
    #[chumsky(format = "$w56 {body}")]
    W56 { body: DiGraph },
    #[chumsky(format = "$w57 {body}")]
    W57 { body: DiGraph },
    #[chumsky(format = "$w58 {body}")]
    W58 { body: DiGraph },
    #[chumsky(format = "$w59 {body}")]
    W59 { body: DiGraph },
    #[chumsky(format = "$w60 {body}")]
    W60 { body: DiGraph },
    #[chumsky(format = "$w61 {body}")]
    W61 { body: DiGraph },
    #[chumsky(format = "$w62 {body}")]
    W62 { body: DiGraph },
    #[chumsky(format = "$w63 {body}")]
    W63 { body: DiGraph },
    #[chumsky(format = "$w64 {body}")]
    W64 { body: DiGraph },
    #[chumsky(format = "$w65 {body}")]
    W65 { body: DiGraph },
    #[chumsky(format = "$w66 {body}")]
    W66 { body: DiGraph },
    #[chumsky(format = "$w67 {body}")]
    W67 { body: DiGraph },
    #[chumsky(format = "$w68 {body}")]
    W68 { body: DiGraph },
    #[chumsky(format = "$w69 {body}")]
    W69 { body: DiGraph },
}

#[test]
fn wide_recursive_language_reaches_its_last_alternative() {
    let text = "w0 digraph ^a {\n  w69 digraph ^b {\n  };\n}";
    let (stage, stmt) = roundtrip::emit_statement::<WideRecursive>(text, &[]);
    let printed = roundtrip::render_statement(&stage, stmt);
    assert!(printed.contains("w69 digraph ^b"), "{printed}");
    let (stage, stmt) = roundtrip::emit_statement::<WideRecursive>(&printed, &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), printed);
}

// Printing visits nested statements innermost first, so nesting depth costs
// heap rather than stack.
#[test]
fn printing_deeply_nested_ir_uses_no_recursion() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let depth = 20_000;
            let mut builder = BuilderStageInfo::<Base>::default();
            let mut stmt = builder
                .statement()
                .definition(Base::Wait { ticks: 0 })
                .new();
            for _ in 0..depth {
                let body = builder.digraph().node(stmt).new();
                stmt = builder.statement().definition(Base::Leaf { body }).new();
            }
            let stage = builder.finalize().unwrap();
            let printed = roundtrip::render_statement(&stage, stmt);
            assert_eq!(printed.matches("leaf").count(), depth);
        })
        .unwrap()
        .join()
        .unwrap();
}

/// `depth` graphs nested in one another around a `wait`.
fn nested(depth: usize) -> String {
    let mut text = "wait 0;".to_owned();
    for _ in 0..depth {
        text = format!("leaf digraph ^g {{ {text} }};");
    }
    text.trim_end_matches(';').to_owned()
}

// Parsing, emission and printing walk the nesting with explicit stacks, so
// a deeply nested program costs heap, not stack: no stack growth anywhere.
#[test]
fn deeply_nested_text_round_trips_on_a_small_stack() {
    // Parsing is linear in the text, so this stays fast as it nests.
    let depth = 10_000;
    let text = nested(depth);
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let (stage, stmt) = roundtrip::emit_statement::<Base>(&text, &[]);
            let printed = roundtrip::render_statement(&stage, stmt);
            assert_eq!(printed.matches("leaf").count(), depth);
            let (stage, stmt) = roundtrip::emit_statement::<Base>(&printed, &[]);
            assert_eq!(roundtrip::render_statement(&stage, stmt), printed);
        })
        .unwrap()
        .join()
        .unwrap();
}

// A module's members are found by counting brackets, so a deeply nested
// member costs no stack either.
#[test]
fn deeply_nested_module_member_parses_on_a_small_stack() {
    let depth = 10_000;
    let text = format!("mod @m {{ {}; }}", nested(depth));
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let mut stage: StageInfo<Base> = StageInfo::default();
            ParseModuleText::parse_module(&mut stage, (), &text).unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}
