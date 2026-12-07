import pytest

from kirin.prelude import basic_no_opt
from kirin.analysis import const
from kirin.dialects import func, ilist
from kirin.passes.fold import Fold


@basic_no_opt
def checked_double(x: float):
    assert x > 0.0, "x must be positive"
    return x * 2.0


@basic_no_opt
def calls_checked_double():
    return checked_double(1.5)


def test_assert_known_true_keeps_frame_pure():
    frame, result = const.Propagate(basic_no_opt).run(checked_double, const.Value(1.5))

    assert result == const.Value(3.0)
    assert not frame.frame_is_not_pure


def test_assert_unknown_condition_is_impure():
    frame, _ = const.Propagate(basic_no_opt).run(checked_double, const.Unknown())

    assert frame.frame_is_not_pure


def test_assert_known_false_is_impure():
    frame, _ = const.Propagate(basic_no_opt).run(checked_double, const.Value(-1.0))

    assert frame.frame_is_not_pure


def test_call_with_passing_assert_is_pure():
    frame, result = const.Propagate(basic_no_opt).run(calls_checked_double)

    assert result == const.Value(3.0)
    assert not frame.frame_is_not_pure


def test_fold_preserves_loop_carried_assertion_invoke():
    @basic_no_opt
    def check(x: int):
        assert x == 0, "x must be zero"

    @basic_no_opt
    def run(n: int):
        x = 0
        for _ in range(n):
            check(x)
            x = 1
        return 42

    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)

    Fold(basic_no_opt).fixpoint(run)

    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)


def test_fold_preserves_loop_carried_assertion_call():
    @basic_no_opt
    def check(x: int):
        assert x == 0, "x must be zero"

    @basic_no_opt
    def run(n: int):
        check_fn = check
        x = 0
        for _ in range(n):
            check_fn(x)
            x = 1
        return 42

    assert any(isinstance(stmt, func.Call) for stmt in run.code.walk())
    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)

    Fold(basic_no_opt).fixpoint(run)

    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)


def test_fold_preserves_loop_carried_assertion_closure():
    @basic_no_opt
    def run(n: int):
        x = 0
        for _ in range(n):

            def check():
                assert x == 0, "x must be zero"

            check()
            x = 1
        return 42

    assert any(isinstance(stmt, func.Call) for stmt in run.code.walk())
    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)

    Fold(basic_no_opt).fixpoint(run)

    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)


def test_fold_preserves_loop_carried_assertion_for_each():
    @basic_no_opt
    def check(x: int):
        assert x == 0, "x must be zero"

    @basic_no_opt
    def run(n: int):
        x = 0
        for _ in range(n):
            ilist.for_each(lambda _: check(x), [0])
            x = 1
        return 42

    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)

    Fold(basic_no_opt).fixpoint(run)

    assert run(1) == 42
    with pytest.raises(AssertionError, match="x must be zero"):
        run(2)
