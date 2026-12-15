# Reverse-use layout benchmark

Times the operations that the `dense-uses` feature changes, on one block
holding a chain of `size` additions, `r[i] = r[i - 1] + x`:

| Case | Work |
| --- | --- |
| `create_values` | `size` × (`new_result` + `create` of one addition of `r[0]` and `y`) |
| `create_block_arguments` | `size` detached one-argument blocks (`new_block`) |
| `edit_and_undo` | point each first operand at `r[i - 2]`, then restore `r[i - 1]` |
| `read_uses` | read the use lists of the arguments and every result |

Each repetition starts from a fresh clone of the finalized stage; the median
is reported. Value creation is included because the dense layout appends to
two arrays per new value.

## Run

From the repository root, once per layout:

```sh
cargo run --release --example reverse_uses -- --size 100000 --repeats 15
cargo run --release --example reverse_uses --features dense-uses -- --size 100000 --repeats 15
```
