from typing import Any, Literal

from kirin import types
from kirin.prelude import basic, structural
from kirin.rewrite import Walk
from kirin.dialects import ilist


@structural(typeinfer=True)
def double(x: int):
    return 2 * x


def test_unused_branch_does_not_fix_operand_length():
    @structural(typeinfer=True)
    def run(xs, flag: bool):
        n = 0
        if flag:
            n = len(xs + ilist.IList([1, 2, 3]))
        return ilist.map(double, xs), n

    assert run.arg_types[0] == ilist.IListType[types.Int, types.Any]
    Walk(ilist.rewrite.Unroll()).rewrite(run.code)
    xs = ilist.IList([1, 2, 3, 4])
    assert run(xs, False) == (ilist.IList([2, 4, 6, 8]), 0)


def test_map_does_not_impose_callback_length_on_nested_lists():
    @basic(typeinfer=True)
    def first(row: ilist.IList[int, Literal[3]]):
        return row[0]

    @basic(typeinfer=True)
    def run(rows: ilist.IList[ilist.IList[int, Any], Any], flag: bool):
        heads = ilist.IList([0])
        if flag:
            heads = ilist.map(first, rows)
        return ilist.map(double, rows[0]), heads

    rows = ilist.IList([ilist.IList([1, 2, 3, 4])])
    Walk(ilist.rewrite.Unroll()).rewrite(run.code)
    assert run(rows, False) == (ilist.IList([2, 4, 6, 8]), ilist.IList([0]))


def test_incompatible_element_type_does_not_erase_a_branch():
    @basic(typeinfer=True)
    def half(x: float):
        return x / 2

    @basic(typeinfer=True)
    def run(angles: ilist.IList[float, Literal[3]], flag: bool):
        xs = ilist.IList([0, 1])
        first = ilist.map(half, xs)
        if flag:
            xs = angles
        return first, ilist.map(half, xs)

    Walk(ilist.rewrite.Unroll()).rewrite(run.code)
    angles = ilist.IList([0.1, 0.2, 0.3])
    assert run(angles, False) == (ilist.IList([0.0, 0.5]), ilist.IList([0.0, 0.5]))
