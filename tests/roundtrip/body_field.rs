//! Program round trips for a `Body` field that holds each of the four kinds.

use kirin_test_languages::BodyFieldLanguage;
use kirin_test_utils::roundtrip;

/// One callable `Body` field and one nested `Body` field per body kind.
const BODY_FIELD_PROGRAM: &str = r#"
stage @test fn @by_block(i64, i64) -> i64;
stage @test fn @by_cfg(i64, i64) -> i64;
stage @test fn @by_digraph(i64, i64) -> i64;
stage @test fn @by_ungraph(i64, i64) -> i64;
stage @test fn @main(i64) -> i64;

specialize @test fn @by_block(i64, i64) -> i64 {
  block ^body(%x: i64, %y: i64) {
    %s = sub %x, %y -> i64;
    ret %s;
  }
}

specialize @test fn @by_cfg(i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %s = add %x, %y -> i64;
    ret %s;
  }
  ^unused(%z: i64) {
    ret %z;
  }
}

specialize @test fn @by_digraph(i64, i64) -> i64 {
  digraph ^g0(%x: i64) capture(%y: i64) {
    %s = mul %x, %y -> i64;
    yield %s;
  }
}

specialize @test fn @by_ungraph(i64, i64) -> i64 {
  ungraph ^u0(%x: i64, %y: i64) {
    %s = add %x, %y -> i64;
  }
}

specialize @test fn @main(i64) -> i64 {
  ^entry(%x: i64) {
    region block ^inner(%a: i64) {
      ret %a;
    };
    region cfg {
      ^only(%c: i64) {
        ret %c;
      }
    };
    region digraph ^g1(%p: i64) {
      %q = neg %p -> i64;
      yield %q;
    };
    region ungraph ^u1(%r: i64) {
      %t = neg %r -> i64;
    };
    ret %x;
  }
}
"#;

/// Parse, print, reparse and print again, then compare both prints. A body
/// kind that the parser or the printer mixes up breaks the reparse.
#[test]
fn test_body_field_program_roundtrip() {
    roundtrip::assert_program_roundtrip::<BodyFieldLanguage>(BODY_FIELD_PROGRAM);
    roundtrip::assert_program_roundtrip::<BodyFieldLanguage>(
        &BODY_FIELD_PROGRAM.replace('\n', " "),
    );
}

/// A callable `Body` field also accepts the tagged form without the outer
/// braces, as a callable `Block` or `DiGraph` field does.
#[test]
fn test_body_field_accepts_bare_tagged_callable_body() {
    roundtrip::assert_program_roundtrip::<BodyFieldLanguage>(
        r#"
stage @test fn @g(i64) -> i64;
specialize @test fn @g(i64) -> i64 digraph ^g0(%x: i64) {
  %s = add %x, %x -> i64;
  yield %s;
}
"#,
    );
}
