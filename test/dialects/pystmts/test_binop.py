from kirin import types
from kirin.prelude import basic


@basic(typeinfer=True)
def int_plus_bool(a: int, flag: bool):
    return a + flag


@basic(typeinfer=True)
def bool_plus_bool(flag: bool, other: bool):
    return flag + other


@basic(typeinfer=True)
def quotient_plus_bool(a: int, b: int, flag: bool):
    quotient = a // b
    return quotient + flag


@basic(typeinfer=True)
def float_times_int(x: float, n: int):
    return x * n


@basic(typeinfer=True)
def bool_and_bool(flag: bool, other: bool):
    return flag & other


@basic(typeinfer=True)
def int_and_bool(a: int, flag: bool):
    return a & flag


def test_arithmetic_on_a_bool_gives_an_int():
    assert int_plus_bool.return_type == types.Int
    assert bool_plus_bool.return_type == types.Int
    assert quotient_plus_bool.return_type == types.Int
    stmts = list(quotient_plus_bool.callable_region.walk())
    quotient = next(s for s in stmts if s.name == "floordiv")
    assert quotient.results[0].type == types.Int


def test_arithmetic_with_a_float_gives_a_float():
    assert float_times_int.return_type == types.Float


def test_bitwise_keeps_two_bools_and_widens_a_mix():
    assert bool_and_bool.return_type == types.Bool
    assert int_and_bool.return_type == types.Int


def test_integer_power_with_unknown_exponent():
    @basic(typeinfer=True)
    def power(base: int, exponent: int):
        return base**exponent

    assert power.return_type == (types.Int | types.Float)
    assert power(2, 3) == 8
    assert power(2, -3) == 0.125


def test_integer_power_with_constant_exponent():
    @basic(typeinfer=True)
    def reciprocal_square(base: int):
        return base**-2

    @basic(typeinfer=True)
    def zeroth_power(base: int):
        return base**0

    @basic(typeinfer=True)
    def square(base: int):
        return base**2

    assert reciprocal_square.return_type == types.Float
    assert zeroth_power.return_type == types.Int
    assert square.return_type == types.Int


def test_integer_power_with_boolean_exponent():
    @basic(typeinfer=True)
    def power(base: int, exponent: bool):
        return base**exponent

    assert power.return_type == types.Int
