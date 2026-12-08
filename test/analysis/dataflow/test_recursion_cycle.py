import pytest

from kirin import types, interp
from kirin.prelude import basic, basic_no_opt
from kirin.analysis import TypeInference, const
from kirin.dialects import func
from kirin.passes.fold import Fold
from kirin.passes.aggressive.fold import Fold as AggressiveFold


@basic_no_opt
def count_down(n: int) -> int:
    total = 0
    if n > 0:
        total = count_down(n - 1) + 1
    return total


# The self call lowers to `func.call`, whose type comes from the method type.
# An invoke of a method that is not inferred yet runs the callee body instead.
_call = next(s for s in count_down.callable_region.walk() if isinstance(s, func.Call))
_call.replace_by(func.Invoke(_call.args[1:], callee=count_down))


class Deepest:
    """A mixin that records the deepest frame stack an interpreter reaches."""

    deepest = 0

    def new_frame(self, node, *, has_parent_access=False):
        self.deepest = max(self.deepest, self.state.depth + 1)
        return super().new_frame(node, has_parent_access=has_parent_access)


class CountingInference(Deepest, TypeInference):
    pass


class CountingPropagate(Deepest, const.Propagate):
    pass


def test_a_recursive_call_with_the_same_types_runs_once():
    inference = CountingInference(basic_no_opt)
    _, result = inference.run(count_down, types.Int)
    assert result == types.Int
    assert inference.deepest < 10


def test_a_recursive_call_with_unknown_constants_runs_once():
    propagate = CountingPropagate(basic_no_opt)
    _, result = propagate.run(count_down, const.Unknown())
    assert isinstance(result, const.Unknown)
    assert propagate.deepest < 10


def test_a_recursive_call_with_constants_unfolds():
    propagate = const.Propagate(basic_no_opt)
    _, result = propagate.run(count_down, const.Value(4))
    assert result == const.Value(4)


@basic_no_opt
def pong(n: int) -> int:
    return n


@basic_no_opt
def ping(n: int) -> int:
    total = 0
    if n > 0:
        total = pong(n - 1) + 1
    return total


_pong_call = next(s for s in pong.callable_region.walk() if isinstance(s, func.Return))
_ping_again = func.Invoke((_pong_call.args[0],), callee=ping)
_ping_again.insert_before(_pong_call)
_pong_call.replace_by(func.Return(_ping_again.result))


def test_a_mutual_recursion_settles():
    inference = CountingInference(basic_no_opt)
    _, result = inference.run(ping, types.Int)
    assert result == types.Int
    assert inference.deepest < 10


@basic_no_opt
def nesting(n: int):
    if n > 0:
        return (nesting(n - 1), 1)
    return 1


_nest_call = next(s for s in nesting.callable_region.walk() if isinstance(s, func.Call))
_nest_call.replace_by(func.Invoke(_nest_call.args[1:], callee=nesting))


def test_a_result_that_grows_every_round_settles_to_top():
    inference = CountingInference(basic_no_opt)
    _, result = inference.run(nesting, types.Int)
    assert result == types.Any
    assert inference.deepest < 10


@basic_no_opt
def inside_a_loop(n: int) -> int:
    total = 0
    for i in range(3):
        total = total + count_down(n)
    return total


def test_a_recursion_inside_a_loop_settles():
    inference = CountingInference(basic_no_opt)
    _, result = inference.run(inside_a_loop, types.Int)
    assert result == types.Int
    assert inference.deepest < 10
    propagate = CountingPropagate(basic_no_opt)
    _, result = propagate.run(inside_a_loop, const.Unknown())
    assert isinstance(result, const.Unknown)
    assert propagate.deepest < 10


@basic
def fill(n: int, values: list):
    values[n] = n
    if n > 0:
        fill(n - 1, values)
    return 0


def test_a_recursive_call_with_side_effects_and_an_unused_result_stays():
    values = [-1, -1, -1, -1]
    fill(3, values)
    assert values == [0, 1, 2, 3]


@basic
def total(n: int) -> int:
    if n > 0:
        return total(n - 1) + n
    return 0


@basic
def drop_total(n: int) -> int:
    total(n)
    return 1


def test_a_pure_recursive_call_with_an_unused_result_goes():
    assert not any(
        isinstance(stmt, (func.Call, func.Invoke))
        for stmt in drop_total.callable_region.walk()
    )
    assert drop_total(3) == 1


def test_only_abstract_interpreters_lower_the_depth_limit():
    assert interp.Interpreter(basic_no_opt).max_depth == 800
    assert TypeInference(basic_no_opt).max_depth == 128
    assert const.Propagate(basic_no_opt)._interp.max_depth == 800


@basic
def nest_pairs(n: int):
    if n > 0:
        return (1, nest_pairs(n - 1))
    return (1, 2)


@basic
def second_of_nest_pairs(n: int):
    return nest_pairs(n)[1]


def test_a_cached_recursive_call_still_reaches_the_fixpoint():
    assert second_of_nest_pairs(3) == (1, (1, (1, 2)))


@pytest.mark.parametrize("cache_calls", [False, True])
@pytest.mark.parametrize("max_depth", [1, 2])
def test_a_depth_cutoff_cannot_prove_purity(cache_calls, max_depth):
    @basic_no_opt
    def check():
        assert False, "skipped assertion"

    @basic_no_opt
    def run():
        check()
        return 42

    propagate = const.Propagate(
        basic_no_opt, cache_calls=cache_calls, max_depth=max_depth
    )
    frame, _ = propagate.run(run)

    assert frame.frame_is_not_pure
    call = next(stmt for stmt in run.code.walk() if isinstance(stmt, func.Invoke))
    assert call not in frame.should_be_pure


@pytest.mark.parametrize("fold", [Fold, AggressiveFold], ids=["fold", "aggressive"])
def test_folding_preserves_assertion_beyond_analysis_depth_limit(fold):
    @basic_no_opt
    def descend(n: int):
        if n == 0:
            assert False, "deep failure"
        else:
            descend(n - 1)
        return 0

    depth = const.Propagate(basic_no_opt).max_depth + 2

    @basic_no_opt
    def run():
        descend(depth)
        return 42

    with pytest.raises(AssertionError, match="deep failure"):
        run()

    fold(basic_no_opt, no_raise=False).fixpoint(run)

    with pytest.raises(AssertionError, match="deep failure"):
        run()
