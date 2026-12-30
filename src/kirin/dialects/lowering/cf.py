"""Lowering Python AST to cf dialect."""

import ast

from kirin import ir, types, lowering
from kirin.dialects import cf, py

dialect = ir.Dialect("lowering.cf")


@dialect.register
class CfLowering(lowering.FromPythonAST):

    def lower_IfExp(self, state: lowering.State, node: ast.IfExp) -> lowering.Result:
        cond = py.boolop.lower_condition(state, node.test)
        frame = state.current_frame
        merge = ir.Block()
        branches: list[ir.Block] = []
        values: list[ir.SSAValue] = []
        for expression in (node.body, node.orelse):
            with state.frame(
                [], region=frame.curr_region, finalize_next=False
            ) as branch_frame:
                value = state.lower(expression).expect_one()
                if branch_frame.defs:
                    raise lowering.BuildError(
                        "Assignment expressions in conditional branches are not supported"
                    )
                branch_frame.push(cf.Branch(arguments=(value,), successor=merge))
                branches.append(branch_frame.entr_block)
                values.append(value)

        frame.push(
            cf.ConditionalBranch(
                cond,
                then_arguments=(),
                else_arguments=(),
                then_successor=branches[0],
                else_successor=branches[1],
            )
        )
        result = merge.args.append_from(values[0].type.join(values[1].type))
        # Continue the enclosing expression without consuming the statement stream.
        frame.push(merge)
        return result

    def lower_Pass(self, state: lowering.State, node: ast.Pass):
        state.current_frame.push(
            cf.Branch(arguments=(), successor=state.current_frame.next_block)
        )

    def lower_For(self, state: lowering.State, node: ast.For) -> lowering.Result:
        def new_block_arg_if_inside_loop(frame: lowering.Frame, capture: ir.SSAValue):
            # get_local records the binding before calling us. Chained assignments
            # can give several bindings a single SSA value with only one name.
            name = next(reversed(frame.captures))
            return frame.entr_block.args.append_from(capture.type, name)

        frame = state.current_frame
        iterable = state.lower(node.iter).expect_one()
        iter_stmt = frame.push(py.iterable.Iter(iterable))
        none_stmt = frame.push(py.Constant(None))

        with state.frame(
            node.body,
            region=state.current_frame.curr_region,
            capture_callback=new_block_arg_if_inside_loop,
        ) as body_frame:
            next_value = body_frame.entr_block.args.append_from(types.Any, "next_value")
            py.unpack.unpacking(state, node.target, next_value)
            body_frame.exhaust()
            # A capture may come from beyond the enclosing frame. Keep the
            # resolved value for loop entry, then add write-only outer locals.
            initializers = body_frame.captures.copy()
            for name in body_frame.defs:
                if name in initializers:
                    continue
                outer = frame.get_local(name)
                if outer is None:
                    continue
                initializers[name] = outer
                body_frame.entr_block.args.append_from(outer.type, name)
            self.branch_next_if_not_terminated(body_frame)
            yield_args = tuple(body_frame[name] for name in initializers)
            next_stmt = py.iterable.Next(iter_stmt.iter)
            cond_stmt = py.cmp.Is(next_stmt.value, none_stmt.result)
            body_frame.next_block.stmts.append(next_stmt)
            body_frame.next_block.stmts.append(cond_stmt)
            body_frame.next_block.stmts.append(
                cf.ConditionalBranch(
                    cond_stmt.result,
                    then_arguments=yield_args,
                    else_arguments=(next_stmt.value,) + yield_args,
                    then_successor=frame.next_block,
                    else_successor=body_frame.entr_block,
                )
            )

        # insert the branch to the entrance of the loop (the code block before loop)
        next_stmt = frame.push(py.iterable.Next(iter_stmt.iter))
        cond_stmt = frame.push(py.cmp.Is(next_stmt.value, none_stmt.result))
        yield_args = tuple(initializers.values())
        frame.push(
            cf.ConditionalBranch(
                cond_stmt.result,
                yield_args,
                (next_stmt.value,) + yield_args,
                then_successor=frame.next_block,  # empty iterator
                else_successor=body_frame.entr_block,
            )
        )

        frame.jump_next_block()
        for name, arg in initializers.items():
            input = frame.curr_block.args.append_from(arg.type, name)
            frame.defs[name] = input

    def lower_If(self, state: lowering.State, node: ast.If) -> lowering.Result:
        cond = py.boolop.lower_condition(state, node.test)
        # After x = y = flag, the shared SSA value can be named y even in "if x".
        cond_name = cond.name
        if cond_name and isinstance(node.test, ast.Name):
            cond_name = node.test.id
        frame = state.current_frame
        before_block = frame.curr_block

        with state.frame(node.body, region=frame.curr_region) as if_frame:
            true_cond = if_frame.entr_block.args.append_from(types.Bool, cond_name)
            if cond_name:
                if_frame.defs[cond_name] = true_cond

            if_frame.exhaust()
            self.branch_next_if_not_terminated(if_frame)

        with state.frame(node.orelse, region=frame.curr_region) as else_frame:
            true_cond = else_frame.entr_block.args.append_from(types.Bool, cond_name)
            if cond_name:
                else_frame.defs[cond_name] = true_cond
            else_frame.exhaust()
            self.branch_next_if_not_terminated(else_frame)

        with state.frame(frame.stream.split(), region=frame.curr_region) as after_frame:
            after_frame.defs.update(frame.defs)
            # a dict rather than a set: set order depends on the hash seed
            phi: dict[str, None] = {}
            for name in if_frame.defs.keys():
                if frame.get(name):
                    phi[name] = None
                elif name in else_frame.defs:
                    phi[name] = None

            for name in else_frame.defs.keys():
                if frame.get(name):  # not defined in if_frame
                    phi[name] = None

            for name in phi:
                after_frame.defs[name] = after_frame.entr_block.args.append_from(
                    types.Any, name
                )

            after_frame.exhaust()
            self.branch_next_if_not_terminated(after_frame)
            after_frame.next_block.stmts.append(
                cf.Branch(arguments=(), successor=frame.next_block)
            )

        if_args = []
        for name in phi:
            if value := if_frame.get(name):
                if_args.append(value)
            else:
                raise lowering.BuildError(f"undefined variable {name} in if branch")

        else_args = []
        for name in phi:
            if value := else_frame.get(name):
                else_args.append(value)
            else:
                raise lowering.BuildError(f"undefined variable {name} in else branch")

        if_frame.next_block.stmts.append(
            cf.Branch(
                arguments=tuple(if_args),
                successor=after_frame.entr_block,
            )
        )
        else_frame.next_block.stmts.append(
            cf.Branch(
                arguments=tuple(else_args),
                successor=after_frame.entr_block,
            )
        )
        before_block.stmts.append(
            cf.ConditionalBranch(
                cond=cond,
                then_arguments=(cond,),
                then_successor=if_frame.entr_block,
                else_arguments=(cond,),
                else_successor=else_frame.entr_block,
            )
        )
        frame.defs.update(after_frame.defs)
        frame.jump_next_block()

    def branch_next_if_not_terminated(self, frame: lowering.Frame):
        """Branch to the next block if the current block is not terminated.

        This must be used after exhausting the current frame and before popping the frame.
        """
        if not frame.curr_block.last_stmt or not frame.curr_block.last_stmt.has_trait(
            ir.IsTerminator
        ):
            frame.curr_block.stmts.append(
                cf.Branch(arguments=(), successor=frame.next_block)
            )

    def current_block_terminated(self, frame: lowering.Frame):
        return frame.curr_block.last_stmt and frame.curr_block.last_stmt.has_trait(
            ir.IsTerminator
        )
