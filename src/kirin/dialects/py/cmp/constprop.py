from kirin import interp
from kirin.analysis import const
from kirin.analysis.const.prop import scalar_key

from . import stmts
from ._dialect import dialect


def _eval_is(frame: const.Frame, stmt: stmts.Cmp) -> bool | None:
    if stmt.lhs is stmt.rhs:
        return True
    lhs, rhs = frame.get(stmt.lhs), frame.get(stmt.rhs)
    if not (isinstance(lhs, const.Value) and isinstance(rhs, const.Value)):
        return None
    if type(lhs.data) is not type(rhs.data):
        return False
    if lhs.data is None or type(lhs.data) is bool:
        return lhs.data is rhs.data
    lhs_key = scalar_key(lhs.data)
    if lhs_key is None:
        return None
    # Equal scalar facts do not preserve object identity across joins or calls.
    return False if lhs_key != scalar_key(rhs.data) else None


@dialect.register(key="constprop")
class ConstProp(interp.MethodTable):

    @interp.impl(stmts.Is)
    def is_(
        self, _: const.Propagate, frame: const.Frame, stmt: stmts.Is
    ) -> interp.StatementResult[const.Result]:
        res = _eval_is(frame, stmt)
        if res is None:
            return (const.Unknown(),)
        return (const.Value(res),)

    @interp.impl(stmts.IsNot)
    def is_not(
        self, _: const.Propagate, frame: const.Frame, stmt: stmts.IsNot
    ) -> interp.StatementResult[const.Result]:
        res = _eval_is(frame, stmt)
        if res is None:
            return (const.Unknown(),)
        return (const.Value(not res),)
