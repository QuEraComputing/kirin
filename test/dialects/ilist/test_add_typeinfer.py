from kirin import types
from kirin.prelude import structural
from kirin.rewrite import Walk
from kirin.dialects import ilist


def test_concat_with_branch_dependent_length():
    @structural(typeinfer=True)
    def double(x: int):
        return 2 * x

    @structural(typeinfer=True)
    def concat(x: int, longer: bool):
        xs = ilist.IList([x])
        if longer:
            xs = ilist.IList([x, x])
        ys = ilist.IList([1])
        return ilist.map(double, xs + ys), ilist.map(double, ys + xs)

    Walk(ilist.rewrite.Unroll()).rewrite(concat.code)
    assert concat(3, False) == (ilist.IList([6, 2]), ilist.IList([2, 6]))
    assert concat(3, True) == (ilist.IList([6, 6, 2]), ilist.IList([2, 6, 6]))


def test_concat_with_two_variable_lengths():
    @structural(typeinfer=True)
    def concat(x: int, left: bool, right: bool):
        xs = ilist.IList([x])
        ys = ilist.IList([x])
        if left:
            xs = ilist.IList([x, x])
        if right:
            ys = ilist.IList([x, x, x])
        return xs + ys

    assert concat.return_type == types.Union(
        ilist.IListType[types.Int, types.Literal(n)] for n in (2, 3, 4, 5)
    )
