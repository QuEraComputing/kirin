import pytest

from kirin.prelude import basic_no_opt


def test_basic():
    @basic_no_opt
    def single(n):
        if n == 0:
            return 1
        else:
            return n

    assert single(0) == 1
    assert single(1) == 1
    assert single(2) == 2

    @basic_no_opt
    def single_2(n):
        if n == 0:
            n + 1  # type: ignore
        else:
            return n

    assert single_2(0) is None
    assert single_2(1) == 1
    assert single_2(2) == 2

    @basic_no_opt
    def single_3(n):
        if n == 0:
            n = n + 1
        else:
            n = n + 2

    assert single_3(0) is None
    assert single_3(1) is None

    @basic_no_opt
    def single_4(n):
        if n == 0:
            n = n + 1

    assert single_4(0) is None
    assert single_4(1) is None


def test_assert():

    @basic_no_opt
    def multi(n):
        if n == 0:
            return 1
        else:
            if n < 5:
                assert n < 2, "n must be less than 2"
            else:
                return n

    assert multi(0) == 1
    assert multi(1) is None

    with pytest.raises(AssertionError):
        multi(2)


def test_recursive():
    @basic_no_opt
    def factorial(n):
        if n == 0:
            return 1
        else:
            return n * factorial(n - 1)

    assert factorial(0) == 1
    assert factorial(1) == 1
    assert factorial(2) == 2
    assert factorial(3) == 6


def test_kw_call():
    @basic_no_opt
    def callee(n, m):
        return n, m

    @basic_no_opt
    def caller(n, m):
        return callee(m=m, n=n)

    assert caller(1, 2) == (1, 2)


def test_python_keyword_binding():
    @basic_no_opt
    def combine(a: int, b: int, c: int):
        return a, b, c

    assert combine(1, c=3, b=2) == (1, 2, 3)
    with pytest.raises(ValueError, match="unexpected keyword argument 'cc'"):
        combine(1, b=2, cc=3)


def test_python_duplicate_argument():
    @basic_no_opt
    def subtract(a: int, b: int):
        return a - b

    with pytest.raises(ValueError, match="multiple values for argument 'a'"):
        subtract(8, a=3)


def test_python_keyword_names_can_match_interpreter_parameters():
    @basic_no_opt
    def combine(self: int, method: int, node: int):
        return self + method - node

    assert combine(node=2, method=3, self=4) == 5


def test_keyword_alias_on_custom_function():
    from kirin import ir, types
    from kirin.dialects import func

    class Alias(func.FuncOpCallableInterface):
        @classmethod
        def align_input_args(cls, stmt, *args, **kwargs):
            if "value" in kwargs:
                kwargs["internal"] = kwargs.pop("value")
            return super().align_input_args(stmt, *args, **kwargs)

    class AliasFunction(func.Function):
        traits = frozenset(
            t
            for t in func.Function.traits
            if not isinstance(t, ir.CallableStmtInterface)
        ) | {Alias()}

    block = ir.Block()
    block.args.append_from(types.MethodType, "self")
    arg = block.args.append_from(types.Int, "internal")
    block.stmts.append(func.Return(arg))
    fn = AliasFunction(
        sym_name="identity",
        slots=("internal",),
        signature=func.Signature(inputs=(types.Int,), output=types.Int),
        body=ir.Region(block),
    )
    method = ir.Method(basic_no_opt, fn)
    fn.verify()
    assert method(value=3) == method(3) == 3
