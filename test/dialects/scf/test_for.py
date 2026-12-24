import pytest

from kirin import ir, types, rewrite
from kirin.prelude import python_basic, structural_no_opt
from kirin.dialects import py, scf, func, ilist, lowering
from kirin.lowering import BuildError


def test_cons():
    x0 = py.Constant(0)
    iter = py.Constant(range(5))
    body = ir.Region(ir.Block([]))
    idx = body.blocks[0].args.append_from(types.Any, "idx")
    body.blocks[0].args.append_from(types.Any, "acc")
    body.blocks[0].stmts.append(scf.Yield(idx))
    stmt = scf.For(iter.result, body, x0.result)
    assert len(stmt.results) == 1

    body = ir.Region(ir.Block([]))
    idx = body.blocks[0].args.append_from(types.Any, "idx")
    body.blocks[0].stmts.append(scf.Yield(idx))

    with pytest.raises(ir.ValidationError):
        stmt = scf.For(iter.result, body, x0.result)
        stmt.verify()

    body = ir.Region(ir.Block([]))
    idx = body.blocks[0].args.append_from(types.Any, "idx")
    with pytest.raises(ir.ValidationError):
        stmt = scf.For(iter.result, body, x0.result)
        stmt.verify()


def test_exec():
    xs = ilist.IList([(1, 2), (3, 4)])

    @python_basic.union(
        [func, scf, py.unpack, ilist, lowering.func, lowering.range.ilist]
    )
    def main(x):
        for a, b in xs:
            x = x + a
        return x

    main.print()
    assert main(0) == 4


def test_issue_213():

    @python_basic.union(
        [func, scf, py.unpack, ilist, lowering.func, lowering.range.ilist]
    )
    def main():
        j = 0.0
        i = 0
        for k in range(2):
            j = j + i + k

        for k in range(2):
            j = j + i

        return j

    assert main.py_func is not None
    assert main() == main.py_func()


def test_simple_assign():
    @python_basic.union(
        [func, scf, py.unpack, lowering.func, ilist, lowering.range.ilist]
    )
    def main(n: int):
        x = 0
        for i in range(n):
            x = i
        return x

    assert main(5) == 4


def test_unused_loop_vars():
    @python_basic.union(
        [func, scf, py.unpack, lowering.func, ilist, lowering.range.ilist]
    )
    def main(n: int):
        x = 0
        offset = 1
        for i in range(n):
            x = i + offset
        return x

    rewrite.Walk(scf.trim.UnusedYield()).rewrite(main.code)
    loop = main.callable_region.blocks[0].stmts.at(-2)
    assert isinstance(loop, scf.For)
    assert len(loop.initializers) == 1
    assert len(loop.body.blocks[0].args) == 2
    assert main(5) == 5


def test_unused_loop_vars_adding_ints():
    @python_basic.union(
        [func, scf, py.unpack, lowering.func, ilist, lowering.range.ilist]
    )
    def main(n: int):
        x = 0
        for i in range(n):
            x += i
        return x

    rule = scf.trim.UnusedYield()
    rewrite.Walk(rule).rewrite(main.code)
    loop = main.callable_region.blocks[0].stmts.at(-2)
    assert isinstance(loop, scf.For)
    assert len(loop.initializers) == 1
    assert len(loop.body.blocks[0].args) == 2
    assert main(4) == 6


def test_unused_loop_vars_sum_ilist():
    @python_basic.union(
        [func, scf, py.unpack, lowering.func, ilist, lowering.range.ilist]
    )
    def main():
        data = [1, 2, 3]
        total = 0
        for value in data:
            total += value
        return total

    rule = scf.trim.UnusedYield()
    rewrite.Walk(rule).rewrite(main.code)
    loop = main.callable_region.blocks[0].stmts.at(-2)
    assert isinstance(loop, scf.For)
    assert len(loop.initializers) == 1
    assert len(loop.body.blocks[0].args) == 2
    assert main() == 6


def test_unused_loop_vars_multiple_mutations():
    @python_basic.union(
        [func, scf, py.unpack, lowering.func, ilist, lowering.range.ilist]
    )
    def main(n: int):
        """Sum integers from 0 to n - 1"""
        total = 0
        total_2 = 0

        for value in range(n):
            total += value
            total_2 += 2 * total
        return total, total_2

    rule = scf.trim.UnusedYield()
    rewrite.Walk(rule).rewrite(main.code)

    loop = main.callable_region.blocks[0].stmts.at(-3)
    assert isinstance(loop, scf.For)
    assert len(loop.initializers) == 2
    assert len(loop.body.blocks[0].args) == 3
    assert main(4) == (6, 20)


def test_body_with_no_yield():

    @structural_no_opt
    def julia_like(x: int, y: int):
        for i in range(x):
            i == 0
        return x + y

    julia_like.print()

    for_stmt = next(
        stmt for stmt in julia_like.callable_region.stmts() if isinstance(stmt, scf.For)
    )
    for_body_stmts = list(for_stmt.body.stmts())
    assert isinstance(for_body_stmts[-1], scf.Yield)


def test_a_variable_that_the_body_reads_is_carried_once():
    @structural_no_opt
    def read_only(x: int, n: int):
        for _ in range(n):
            y = x + 1  # noqa: F841
        return x

    @structural_no_opt
    def read_and_write(x: int, n: int):
        for _ in range(n):
            x = x + 1
        return x

    for main, expected in ((read_only, 3), (read_and_write, 7)):
        (loop,) = [s for s in main.callable_region.walk() if isinstance(s, scf.For)]
        assert len(loop.initializers) == 1
        assert len(loop.body.blocks[0].args) == 2
        assert main(3, 4) == expected


def test_statement_after_return_in_body():
    with pytest.raises(BuildError):

        @structural_no_opt
        def main(x: int):
            for i in range(3):
                return i
                x = x + 1
            return x


def test_verify_terminator_before_end_of_body():
    iter = py.Constant(range(5))
    body = ir.Region(ir.Block([]))
    idx = body.blocks[0].args.append_from(types.Any, "idx")
    body.blocks[0].stmts.append(func.Return(idx))
    body.blocks[0].stmts.append(scf.Yield())
    stmt = scf.For(iter.result, body)

    with pytest.raises(ir.ValidationError):
        stmt.verify()
