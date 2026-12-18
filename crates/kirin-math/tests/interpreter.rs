use kirin::prelude::*;
use kirin_interpreter::{ConcreteInterpreter, InterpreterError};
use kirin_math::MathValue;
use kirin_test_languages::MathLanguage;

fn run<V: MathValue<Bool = bool> + Copy + From<bool>>(
    ty: &str,
    result: &str,
    expr: &str,
    args: &[V],
) -> Result<V, InterpreterError> {
    let (params, inputs) = match args.len() {
        1 => (ty.to_owned(), format!("%x: {ty}")),
        2 => (format!("{ty}, {ty}"), format!("%x: {ty}, %y: {ty}")),
        _ => panic!("expected unary or binary operation"),
    };
    let mut program = Program::<StageInfo<MathLanguage>>::new();
    program
        .parse(&format!(
            r#"
stage @test fn @main({params}) -> {result};
specialize @test fn @main({params}) -> {result} cfg {{
    ^entry({inputs}) {{
        %out = {expr} -> {result};
        ret %out;
    }}
}}
"#
        ))
        .unwrap();
    let output: Result<Product<V>, InterpreterError> =
        ConcreteInterpreter::new(&program).call_by_name("test", "main", args.iter().copied());
    let output = output?;
    let [value] = output.as_slice() else {
        panic!("expected a single result")
    };
    Ok(*value)
}

#[test]
fn numeric_operations() {
    let unary = [
        ("sin %x", 0.375, 0.36627252908604757),
        ("cos %x", 0.375, 0.9305076219123143),
        ("tan %x", 0.375, 0.39362657592563277),
        ("asin %x", 0.375, 0.3843967744956391),
        ("acos %x", 0.375, 1.1863995522992574),
        ("atan %x", 0.375, 0.35877067027057225),
        ("sinh %x", 0.375, 0.38385106791361456),
        ("cosh %x", 0.375, 1.0711403467045868),
        ("tanh %x", 0.375, 0.35835739835078595),
        ("asinh %x", 0.375, 0.36672460423013675),
        ("atanh %x", 0.375, 0.3942286801821351),
        ("exp %x", 0.375, 1.4549914146182013),
        ("expm1 %x", 1e-10, 1.00000000005e-10),
        ("log10 %x", 0.375, -0.42596873227228116),
        ("log2 %x", 0.375, -1.415037499278844),
        ("log1p %x", 1e-10, 9.999999999500001e-11),
        ("sqrt %x", 0.375, 0.6123724356957945),
        ("ceil %x", 1.75, 2.0),
        ("floor %x", -1.75, -2.0),
        ("trunc %x", -1.75, -1.0),
        ("fabs %x", -2.5, 2.5),
        ("erf %x", 0.375, 0.40411690943482226),
        ("erfc %x", 0.375, 0.5958830905651777),
        ("gamma %x", 0.375, 2.370436184416601),
        ("lgamma %x", -0.5, 1.265512123484645),
        ("degrees %x", 0.375, 21.48591731740587),
        ("radians %x", 0.375, 0.006544984694978736),
    ];
    let binary = [
        ("atan2 %x, %y", 1.0, -1.0, 3.0 * std::f64::consts::FRAC_PI_4),
        ("log %x, %y", 8.0, 2.0, 3.0),
        ("pow %x, %y", 2.0, 3.0, 8.0),
        ("copysign %x, %y", 2.0, -0.0, -2.0),
        ("fmod %x, %y", 7.0, 2.0, 1.0),
        ("remainder %x, %y", 7.0, 2.0, -1.0),
    ];
    let check = |expr: &str, args: &[f64], expected: f64| {
        let single = args.iter().map(|&x| x as f32).collect::<Vec<_>>();
        let a = run("f32", "f32", expr, &single).unwrap();
        let b = run("f64", "f64", expr, args).unwrap();
        for (value, tol) in [(f64::from(a), 1e-6), (b, 1e-13)] {
            assert!(
                (value - expected).abs() <= tol * expected.abs(),
                "{expr}: {value} vs {expected}"
            );
        }
    };
    for (expr, x, expected) in unary {
        check(expr, &[x], expected);
    }
    for (expr, x, y, expected) in binary {
        check(expr, &[x, y], expected);
    }
    assert_eq!(run("f32", "f32", "ulp %x", &[1.0_f32]), Ok(f32::EPSILON));
    assert_eq!(run("f64", "f64", "ulp %x", &[1.0_f64]), Ok(f64::EPSILON));
}

#[test]
fn predicates() {
    for (expr, x, expected) in [
        ("isfinite %x", 1.0, true),
        ("isfinite %x", f64::INFINITY, false),
        ("isinf %x", f64::NEG_INFINITY, true),
        ("isinf %x", f64::NAN, false),
        ("isnan %x", f64::NAN, true),
        ("isnan %x", 1.0, false),
    ] {
        assert_eq!(
            run("f32", "bool", expr, &[x as f32]),
            Ok(f32::from(expected))
        );
        assert_eq!(run("f64", "bool", expr, &[x]), Ok(f64::from(expected)));
    }
}

#[test]
fn predicate_reads_float_result() {
    let mut program = Program::<StageInfo<MathLanguage>>::new();
    program
        .parse(
            r#"
stage @test fn @main(f64) -> bool;
specialize @test fn @main(f64) -> bool cfg {
    ^entry(%x: f64) {
        %root = sqrt %x -> f64;
        %invalid = isnan %root -> bool;
        ret %invalid;
    }
}
"#,
        )
        .unwrap();
    let mut interp = ConcreteInterpreter::new(&program);
    for (input, expected) in [(-1.0, true), (1.0, false)] {
        let result: Result<Product<f64>, InterpreterError> =
            interp.call_by_name("test", "main", [input]);
        assert_eq!(result.unwrap().as_slice(), &[f64::from(expected)]);
    }
}
