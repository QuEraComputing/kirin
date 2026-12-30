import pytest

from kirin import ir, types, lowering
from kirin.prelude import basic, basic_no_opt, python_no_opt
from kirin.dialects import cf, func

lower = lowering.Python(python_no_opt)


def test_basic_func():
    def single(n):
        return n + 1

    code = lower.python_function(single)
    assert isinstance(code, func.Function)
    assert len(code.body.blocks) == 1
    assert isinstance(code.body.blocks[0].last_stmt, func.Return)

    def single_2(n):
        return n + 1, n + 2

    code = lower.python_function(single_2)
    assert isinstance(code, func.Function)
    assert len(code.body.blocks) == 1
    assert isinstance(code.body.blocks[0].last_stmt, func.Return)
    assert code.body.blocks[0].last_stmt.args[0].type.is_subseteq(types.Tuple)


def test_recursive_func():
    def recursive(n):
        if n == 0:
            return 0
        return recursive(n - 1)

    code = lower.python_function(recursive)
    assert isinstance(code, func.Function)
    assert len(code.body.blocks) == 3
    assert isinstance(code.body.blocks[0].last_stmt, cf.ConditionalBranch)
    assert isinstance(code.body.blocks[2].stmts.at(2), func.Call)
    stmt: func.Call = code.body.blocks[2].stmts.at(2)  # type: ignore
    assert isinstance(stmt.callee, ir.BlockArgument)
    assert stmt.callee.type.is_subseteq(types.MethodType)


def test_invalid_func_call():

    def undefined(n):
        return foo(n - 1)  # type: ignore # noqa: F821

    with pytest.raises(lowering.BuildError):
        lower.python_function(undefined)

    def calling_python(n):
        return print(n)

    with pytest.raises(
        lowering.BuildError,
    ):
        lower.python_function(calling_python)


def test_func_call():
    def callee(n):
        return n + 1

    def caller(n):
        return callee(n)

    code = lower.python_function(callee)
    callee = ir.Method(
        dialects=lower.dialects, code=code, py_func=callee, sym_name="callee"
    )
    code = lower.python_function(caller, globals={"callee": callee})
    assert isinstance(code, func.Function)
    assert len(code.body.blocks) == 1
    stmt = code.body.blocks[0].stmts.at(0)
    assert isinstance(stmt, func.Invoke)
    assert isinstance(stmt.callee, ir.Method)


def test_func_kw_call():
    def callee(n, m):
        return n + m

    def caller(n, m):  # type: ignore
        return callee(n=n, m=m)

    code = lower.python_function(callee)
    callee = ir.Method(
        dialects=lower.dialects,
        code=code,
        py_func=callee,
        sym_name="callee",
        arg_names=["n", "m"],
    )
    code = lower.python_function(caller, globals={"callee": callee})
    assert isinstance(code, func.Function)
    assert len(code.body.blocks) == 1
    stmt = code.body.blocks[0].stmts.at(0)
    assert isinstance(stmt, func.Invoke)

    def caller(n, m):
        return callee(m=m, n=n)

    code = lower.python_function(caller, globals={"callee": callee})
    assert isinstance(code, func.Function)
    assert len(code.body.blocks) == 1
    stmt = code.body.blocks[0].stmts.at(0)
    assert isinstance(stmt, func.Invoke)
    assert len(stmt.inputs) == 2
    assert stmt.inputs[0] is code.body.blocks[0].args[1]
    assert stmt.inputs[1] is code.body.blocks[0].args[2]


def test_unexpected_method_keyword():
    @basic
    def twice(n: int):
        return n * 2

    with pytest.raises(
        lowering.BuildError, match="twice got an unexpected keyword argument 'extra'"
    ):

        @basic
        def caller():
            return twice(5, extra=1)


@pytest.mark.parametrize("group", [basic, basic_no_opt])
def test_closure_keyword_order(group):
    @group
    def factory():
        def inner(a: int, inner_self: int):
            return a - inner_self

        return inner

    subtract = factory()

    @group
    def caller():
        return (
            subtract(a=8, inner_self=3),
            subtract(inner_self=3, a=8),
            subtract(8, inner_self=3),
        )

    assert caller() == (5, 5, 5)


def test_closure_receiver_is_not_a_keyword():
    @basic
    def factory():
        def inner(v: int):
            return v

        return inner

    identity = factory()
    with pytest.raises(
        lowering.BuildError, match="unexpected keyword argument 'inner_self'"
    ):

        @basic
        def caller():
            return identity(inner_self=7)


def test_method_keyword_already_bound():
    @basic
    def subtract(a: int, b: int):
        return a - b

    with pytest.raises(lowering.BuildError, match="multiple values for argument 'a'"):

        @basic
        def caller():
            return subtract(8, a=3)


@pytest.mark.parametrize("names", [["value"], ["self", "value"]])
def test_explicit_keyword_names(names):
    @basic_no_opt
    def identity(v: int):
        return v

    alias = ir.Method(basic_no_opt, identity.code, arg_names=names)

    @basic_no_opt
    def caller():
        return alias(value=3)

    assert caller() == 3


@pytest.mark.parametrize("group", [basic, basic_no_opt])
def test_closure_keyword_survives_chained_assignment(group):
    @group
    def factory():
        def inner(inner_self: int, b: int):
            x = y = inner_self
            return x + y - b

        return inner

    combine = factory()

    @group
    def caller():
        return combine(b=3, inner_self=8)

    assert caller() == 13
