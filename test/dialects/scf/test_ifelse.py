from pytest import mark, raises

from kirin import ir, types
from kirin.passes import Fold
from kirin.prelude import python_basic
from kirin.dialects import py, scf, func, lowering
from kirin.lowering import BuildError

# TODO:
# test_cons
# cond = py.Constant(True)
# then_body = ir.Region(ir.Block())
# else_body = ir.Region(ir.Block())

# ifelse = scf.IfElse(cond.result, ir.Block([scf.Yield(cond.result)]), ir.Block([scf.Yield(cond.result)]))
# ifelse.print()

# ir.Block([ifelse]).print()


@ir.dialect_group(python_basic.union([func, scf, lowering.func]))
def kernel(self):
    def run_pass(method):
        pass

    return run_pass


@mark.xfail(reason="if with early return not supported in scf lowering")
def test_basic_if_else():
    @kernel
    def main(x):
        if x > 0:
            y = x + 1
            z = y + 1
            return z
        else:
            y = x + 2
            z = y + 2

        if x < 0:
            y = y + 3
            z = y + 3
        else:
            y = x + 4
            z = y + 4
        return y, z

    main.print()
    print(main(1))


def test_if_else_defs():

    @kernel
    def main(n: int):
        x = 0

        if x == n:
            x = 1
        else:
            y = 2  # noqa: F841

        return x

    main.print()

    # make sure fold doesn't remove the nested def
    main2 = main.similar(kernel)
    Fold(main2.dialects)(main2)

    assert main(0) == 1 == main2(0)
    assert main(10) == 0 == main2(4)

    main2.print()

    @kernel
    def main_elif(n: int):
        x = 0

        if x == n:
            x = 3
        elif x == n + 1:
            x = 4

        return x

    main_elif.print()

    main_elif2 = main_elif.similar(kernel)
    Fold(main_elif2.dialects)(main_elif2)

    main_elif2.print()

    assert main_elif(0) == 3 == main_elif2(0)
    assert main_elif(-1) == 4 == main_elif2(-1)
    assert main_elif(5) == 0 == main_elif2(7)

    @kernel
    def main_nested_if(n: int):
        x = 0

        if n > 0:
            if n > 1:
                if n == 3:
                    x = 4

        return x

    main_nested_if.print()

    main_nested_if2 = main_nested_if.similar(kernel)
    Fold(main_nested_if2.dialects)(main_nested_if2)

    assert main_nested_if(3) == 4 == main_nested_if2(3)
    assert main_nested_if(10) == 0 == main_nested_if2(8)


@mark.xfail(reason="if with early return not supported in scf lowering")
def test_def_only_else():
    @kernel
    def main(n: int):
        c = 1.0
        if n <= 0:
            return 0.0
        else:
            c = 2.0
        return c

    main.print()
    assert main(1) == 2.0
    assert main(0) == 0.0


@mark.xfail(reason="if with early return not supported in scf lowering")
def test_def_only_else_nested():
    @kernel
    def main(n: int):
        c = 1.0
        if n <= 0:
            return 0.0
        else:
            if n <= 2:
                return 1.0
            else:
                c = 4.0
        return c

    main.print()
    assert main(3) == 4.0
    assert main(2) == 1.0
    assert main(1) == 1.0
    assert main(0) == 0.0


def test_manual_construct_ifelse_from_blocks():
    scf.IfElse(
        cond=ir.TestValue(),
        then_body=ir.Block(
            stmts=[
                py.Constant(5),
            ],
        ),
        else_body=ir.Block(
            stmts=[
                py.Constant(11),
            ],
        ),
    )


def test_statement_after_return_in_then_body():
    with raises(BuildError):

        @kernel
        def main(x: int):
            if x > 0:
                return x
                y = 5  # noqa: F841
            return x + 1


def test_statement_after_return_in_else_body():
    with raises(BuildError):

        @kernel
        def main(x: int):
            if x > 0:
                y = 5  # noqa: F841
            else:
                return x
                y = 6  # noqa: F841
            return x + 1


def test_verify_terminator_before_end_of_block():
    then_block = ir.Block()
    cond = then_block.args.append_from(types.Bool)
    then_block.stmts.append(func.Return(cond))
    then_block.stmts.append(scf.Yield())
    else_block = ir.Block()
    else_block.args.append_from(types.Bool)
    else_block.stmts.append(scf.Yield())
    stmt = scf.IfElse(ir.TestValue(), then_block, else_block)

    with raises(ir.ValidationError):
        stmt.verify()
