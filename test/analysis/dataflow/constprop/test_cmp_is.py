import pytest

from kirin.prelude import basic, basic_no_opt
from kirin.analysis import const
from kirin.dialects.py import cmp


@basic
def scale_by(k: float):
    def scaled(y: float):
        return y * k

    return scaled


@basic
def shared_k_is():
    k = 2.0
    f = scale_by(k)
    g = scale_by(k)
    return f is g


@basic
def shared_k_is_not():
    k = 2.0
    f = scale_by(k)
    g = scale_by(k)
    return f is not g


@basic
def literal_k_is():
    f = scale_by(2.0)
    g = scale_by(2.0)
    return f is g


@basic
def literal_k_is_not():
    f = scale_by(2.0)
    g = scale_by(2.0)
    return f is not g


@basic_no_opt
def scale_by_no_opt(k: float):
    def scaled(y: float):
        return y * k

    return scaled


@basic_no_opt
def two_closures_is(k: float):
    f = scale_by_no_opt(k)
    g = scale_by_no_opt(k)
    return f is g


@basic_no_opt
def two_closures_is_not(k: float):
    f = scale_by_no_opt(k)
    g = scale_by_no_opt(k)
    return f is not g


@basic_no_opt
def two_literal_closures_is():
    f = scale_by_no_opt(2.0)
    g = scale_by_no_opt(2.0)
    return f is g


@basic_no_opt
def two_literal_closures_is_not():
    f = scale_by_no_opt(2.0)
    g = scale_by_no_opt(2.0)
    return f is not g


@basic_no_opt
def self_is(x):
    return x is x


@basic_no_opt
def self_is_not(x):
    return x is not x


@basic_no_opt
def pair_is(x, y):
    return x is y


@basic_no_opt
def pair_is_not(x, y):
    return x is not y


@basic
def same_is(x: float, y: float):
    return x is y


@basic
def same_is_not(x: float, y: float):
    return x is not y


@basic
def probe_is():
    a = 2.5
    b = 2.5
    return (same_is(a, a), same_is(a, b), a is b)


@basic
def probe_is_not():
    a = 2.5
    b = 2.5
    return (same_is_not(a, a), same_is_not(a, b), a is not b)


@basic_no_opt
def probe_pair_is(x, y):
    return (pair_is(x, x), pair_is(x, y), x is y)


@basic_no_opt
def probe_pair_is_not(x, y):
    return (pair_is_not(x, x), pair_is_not(x, y), x is not y)


def test_closure_factory_identity_not_folded_to_true():
    assert any(isinstance(stmt, cmp.Is) for stmt in shared_k_is.code.walk())
    assert any(isinstance(stmt, cmp.IsNot) for stmt in shared_k_is_not.code.walk())
    assert any(isinstance(stmt, cmp.Is) for stmt in literal_k_is.code.walk())
    assert any(isinstance(stmt, cmp.IsNot) for stmt in literal_k_is_not.code.walk())
    assert shared_k_is() is False
    assert shared_k_is_not() is True
    assert literal_k_is() is False
    assert literal_k_is_not() is True

    _, res_is = const.Propagate(basic_no_opt, cache_calls=True).run(
        two_closures_is, const.Value(2.0)
    )
    _, res_is_not = const.Propagate(basic_no_opt, cache_calls=True).run(
        two_closures_is_not, const.Value(2.0)
    )
    assert res_is == const.Unknown()
    assert res_is_not == const.Unknown()

    _, lit_is = const.Propagate(basic_no_opt, cache_calls=True).run(
        two_literal_closures_is
    )
    _, lit_is_not = const.Propagate(basic_no_opt, cache_calls=True).run(
        two_literal_closures_is_not
    )
    assert lit_is == const.Unknown()
    assert lit_is_not == const.Unknown()


@pytest.mark.parametrize(
    "fact",
    [
        const.Unknown(),
        const.Value(2.5),
        const.Value(None),
        const.Value(object()),
    ],
)
def test_same_ssa_value_folds(fact):
    _, res_is = const.Propagate(basic_no_opt).run(self_is, fact)
    _, res_is_not = const.Propagate(basic_no_opt).run(self_is_not, fact)
    assert res_is == const.Value(True)
    assert res_is_not == const.Value(False)


@pytest.mark.parametrize(
    "lhs, rhs, expected",
    [
        (float("2.5"), float("2.5"), None),
        (0.0, -0.0, False),
        (1, 1.0, False),
        (True, 1, False),
        (None, None, True),
        (0j, complex(0.0, -0.0), False),
        (complex(1.0, 2.0), complex(1.0, 2.0), None),
        (str(12345), str(12345), None),
        (object(), None, False),
    ],
)
def test_scalar_and_distinct_type_folding(lhs, rhs, expected):
    _, res_is = const.Propagate(basic_no_opt).run(
        pair_is, const.Value(lhs), const.Value(rhs)
    )
    _, res_is_not = const.Propagate(basic_no_opt).run(
        pair_is_not, const.Value(lhs), const.Value(rhs)
    )
    if expected is None:
        assert res_is == const.Unknown()
        assert res_is_not == const.Unknown()
    else:
        assert res_is == const.Value(expected)
        assert res_is_not == const.Value(not expected)


def test_non_scalar_same_type_stays_unknown():
    obj = object()
    _, res_is = const.Propagate(basic_no_opt).run(
        pair_is, const.Value(obj), const.Value(obj)
    )
    _, res_is_not = const.Propagate(basic_no_opt).run(
        pair_is_not, const.Value(obj), const.Value(obj)
    )
    assert res_is == const.Unknown()
    assert res_is_not == const.Unknown()


def test_cached_call_and_direct_fold_agree():
    assert probe_is() == (True, False, False)
    assert probe_is_not() == (False, True, True)

    a, b = const.Value(float("2.5")), const.Value(float("2.5"))
    assert a.data is not b.data
    _, res_is = const.Propagate(basic_no_opt, cache_calls=True).run(probe_pair_is, a, b)
    _, res_is_not = const.Propagate(basic_no_opt, cache_calls=True).run(
        probe_pair_is_not, a, b
    )
    assert res_is == const.PartialTuple((const.Unknown(),) * 3)
    assert res_is_not == const.PartialTuple((const.Unknown(),) * 3)


distinct_a = float("2.5")
distinct_b = float("2.5")


@basic
def distinct_scalar_identity():
    return (distinct_a is distinct_b, distinct_a is not distinct_b)


def test_equal_but_distinct_scalar_objects():
    assert distinct_a is not distinct_b
    assert distinct_scalar_identity() == (False, True)
