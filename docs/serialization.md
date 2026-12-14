# IR serialization format

Codec v2 first shipped in Kirin `0.23.0`. This reference describes `kirin.serialization` at [`9461ae3`](https://github.com/QuEraComputing/kirin/commit/9461ae32910bba4f5d89dbaddb32b86543f1d029).

## 1. Encoding and decoding

The IR writer converts an `ir.Method` to a `SerializationModule`. The transport encodes that module as JSON text or gzip-compressed BSON. Decoding reads the module, then reconstructs the method.

| Task | API (`group` is a `DialectGroup`) |
| --- | --- |
| Method ↔ module | `group.encode(method, version="")` · `group.decode(module)` |
| Module ↔ JSON text | `JSONSerializer().encode(module)` · `JSONSerializer().decode(text)` |
| Module ↔ gzip BSON bytes | `CompressedBSONSerializer().encode(module)` · `CompressedBSONSerializer().decode(blob)` |
| Method ↔ JSON text | `group.encode_json(method, version="")` · `group.decode_json(text, expect_version=None)` |

## 2. Envelope

```text
{"__serialization_module__": true, "codec_version": 2, "version": "", "body": {"$u": ["method", {...}]}}
```

| Key | Value |
| --- | --- |
| `__serialization_module__` | Raw `true`. Marks the envelope. |
| `codec_version` | Raw integer `2`. Identifies the wire format. The envelope has no Kirin package version. |
| `version` | Raw string chosen by the caller of `encode`; `""` by default. Kirin stores it verbatim. |
| `body` | `method` unit for the root method. |

The transport checks the codec version before interpreting the body. It requires integer `2` and rejects unversioned payloads. A missing `version` decodes as `""`. `decode_json(..., expect_version=v)` raises `ValueError` unless `version` equals `v` exactly; the default `None` skips the check.

## 3. Units

A unit contains a kind, a Python module and class descriptor, and a data map. The writer uses one of these forms.

```text
{"$u": [kind, data]}
{"$u": [kind, module_name, class_name, data]}
```

The writer uses the short form only when the descriptor matches the kind's entry below exactly; any other descriptor, including a custom one for a listed kind, uses the long form. The reader fills a short form's descriptor from the table and rejects a short form whose kind is not listed. `data` must decode to a map.

| Kind | Static descriptor |
| --- | --- |
| `bool`, `bytes`, `bytearray`, `dict`, `float`, `frozenset`, `int`, `list`, `range`, `set`, `slice`, `str`, `tuple` | `builtins`, same name as the kind |
| `none` | `builtins`, `NoneType` |
| `method` | `kirin.ir.method`, `Method` |
| `dialect` | `kirin.ir.dialect`, `Dialect` |
| `dialect_group` | `kirin.ir.group`, `DialectGroup` |
| `block`, `block_ref` | `kirin.ir.nodes.block`, `Block` |
| `region`, `region_ref` | `kirin.ir.nodes.region`, `Region` |
| `result-value` | `kirin.ir.ssa`, `ResultValue` |
| `block-arg` | `kirin.ir.ssa`, `BlockArgument` |
| `ssa_ref`, `attr_ref`, `method_ref` | empty strings |

All other kinds always use the long form: `statement`, `attribute`, `type`, the inner attribute kinds in §5, and kinds added by new classes.

**Control keys.** A map whose only key is `$u` or `$m` is a control record. To carry an ordinary map with that single key, the writer emits `{"$m": [[key, value]]}`; the reader decodes the pairs and rejects duplicate keys. A truthy `__serialization_module__` or `__serialization_unit__` key also changes how the reader treats a map, so extension data should not use these names. Python `dict` values are unaffected, because they are encoded as `dict` units.

Within a v2 envelope the reader also accepts verbose units with `__serialization_unit__: true` and separate `kind`, `module_name`, `class_name`, and `data` fields. Compact tag handling is disabled inside verbose unit data.

## 4. IR records

Fields are listed in reader order. Map key order has no effect. A field labeled “raw” is a transport value carried directly.

| Kind | Data fields |
| --- | --- |
| `method` | `id` raw string · `sym_name` raw string · `arg_names` raw array of strings or `null` · `nargs` `int` unit, self included · `dialects` `dialect_group` unit · `code` `statement` unit · `fields` `tuple` unit of closure-captured values |
| `statement` | `id` raw string · `dialect` `dialect` unit · `name` `str` unit · `_args` `tuple` unit of operands · `_results` `list` unit of `result-value` units · `_name_args_slice` `dict` unit mapping operand field names to an `int` (one operand) or `slice` (a run) over `_args` · `attributes` `dict` unit mapping property names to attribute units · `successors` `list` unit of blocks · `_regions` `list` unit of regions. Long form; the descriptor names the statement class. |
| `region` | `id` raw string · `blocks` raw array of block units, in region order |
| `block` | `id` raw string · `_args` raw array of `block-arg` units · `stmts` raw array of statement units in block order |
| `block-arg` | `kind` raw `"block-arg"` · `id` raw SSA id · `blk_id` raw id of the owning block · `index` raw integer from 0 · `type` attribute unit · `name` raw string or `null` |
| `result-value` | `kind` raw `"result-value"` · `id` raw SSA id · `owner` `str` unit holding the defining statement's id · `index` raw integer from 0 · `type` attribute unit · `name` raw string or `null` |
| `dialect_group` | `data` `frozenset` unit of `dialect` units, sorted by name |
| `dialect` | `name` raw string, e.g. `"py.binop"` |
| `type` | empty; the long-form descriptor names an importable Python class |

Repeated methods, blocks, regions, SSA operands, and type attributes can use the references in §6. The root method is a full definition.

## 5. Values and attributes

### Python values

Integers and floats use strings to preserve Python integer precision and encode special float values.

| Kind | Data fields |
| --- | --- |
| `bool` | `value`: `"True"` for true, `""` for false |
| `int` | `value`: decimal string |
| `float` | `value`: Python `str(x)`, e.g. `"1.5"`, `"-0.0"`, `"inf"`, `"nan"`, `"1e+100"` |
| `str` | `value`: the string |
| `bytes`, `bytearray` | `value`: lowercase hex, two digits per byte |
| `none` | empty |
| `list`, `tuple`, `set`, `frozenset` | `value`: raw array of units; set order carries no meaning |
| `dict` | `keys`, `values`: raw arrays of units, paired by index; decoded keys must be hashable |
| `range` | `start`, `stop`, `step`: `int` units |
| `slice` | `start`, `stop`, `step`: units, `none` for an unset part |

### Attributes

Each `ir.Attribute` is an `attribute` unit whose `data` holds an inner unit, and, for a shared type attribute, a raw `id` (§6). The inner descriptor selects the attribute decoder. Kirin’s core attributes use these inner records.

| Inner kind | Class | Data fields |
| --- | --- | --- |
| `pyattr` | `PyAttr` | `data` value unit (or `method`/`method_ref`) · `pytype` attribute |
| `type-attribute` | `AnyType`, `BottomType`, `TypeofMethodType` | empty |
| `type-attribute` | `PyClass` | `typ` `type` unit · `display_name`, `prefix` `str` units |
| `type-attribute` | `Literal` | `value` value unit · `type` attribute |
| `type-attribute` | `Union` | `types` `frozenset` of attributes |
| `type-attribute` | `TypeVar` | `varname` `str` unit · `bound` attribute |
| `type-attribute` | `Vararg` | `typ` attribute |
| `type-attribute` | `Generic` | `body` attribute · `vars` `tuple` of attributes · `vararg` attribute or `none` |
| `type-attribute` | `FunctionType` | `params_type` `tuple` of attributes · `return_type` attribute |

Type classes live in `kirin.ir.attrs.types`, `PyAttr` in `kirin.ir.attrs.py`.

## 6. Identity and references

IDs are opaque strings scoped to one envelope. Each namespace below is separate. Block arguments and result values share one SSA namespace across all methods in the envelope.

| Reference | Namespace and id the writer emits | Resolution |
| --- | --- | --- |
| `method_ref` | methods, `m0`, `m1`, ... | Applies to repeats of the same `ir.Method` object. The reader registers a method before decoding its body, so recursive calls resolve. |
| `ssa_ref` | SSA values, `%<name>`, `%<name>_<n>` or `%<n>` | An operand whose value is known is a reference. Otherwise the operand holds the full definition, and the later definition at its owner resolves to the same object. A result's owner statement must already be registered. |
| `block_ref` | blocks, `%<n>` | A block is registered before its contents. It may first appear in a branch's `successors`, in which case the region lists a `block_ref`. `block-arg.blk_id` may name a block not yet defined. |
| `region_ref` | regions, `%<n>` | Data also carries `kind`: `"region_ref"`. A region is registered before its blocks. |
| `attr_ref` | type attributes, `t0`, `t1`, ... | Applies to repeats of the same `TypeAttribute` object. On the first repeat the writer adds the id to the original `attribute` unit. Equal but distinct objects are written in full; other attributes are never shared. |
| `owner` field | statements, `%<name>`, `%<name>_<n>` or `%<n>` | `result-value.owner` names the defining statement. |

The reader resolves references during traversal. It registers a statement before reading its operands and results. Forward block ownership via `blk_id` is the exception described above. Dangling references, duplicate type-attribute IDs, and SSA IDs reused for a different kind of value raise decode errors.

## 7. Reconstruction

The IR reader takes the decoded module and a receiving `DialectGroup`.

- **Dialects.** Every dialect named in a method's `dialect_group` must be in the receiving group, or decoding fails. The rebuilt method uses the receiving group.
- **Classes.** Statement, block-argument, `type`, attribute and dialect-group descriptors are resolved with `importlib.import_module(module_name)` and a lookup of `class_name`. An inner attribute descriptor can also name a registered dialect and attribute class.
- **Trust.** Resolving a descriptor imports a module named by the payload and runs class-specific deserializers. Only reconstruct trusted payloads. To inspect an untrusted one, parse the JSON or decompressed BSON as plain data.

| Preserved | Rebuilt | Not serialized |
| --- | --- | --- |
| Statements, operands, results, properties, types, blocks, regions, successor edges; method name, arity, argument names, closure fields; SSA value names; the `version` string; method and type-attribute sharing | Parent links, SSA use lists, method backedges | Source locations ([#900](https://github.com/QuEraComputing/kirin/issues/900)), method file and line, Python source, the Python function and module, pass callbacks, SSA hints; identity of other shared Python objects |

## 8. Example

```python
from kirin.prelude import basic_no_opt
from kirin.serialization.bsonserializer import CompressedBSONSerializer

@basic_no_opt
def add1(x: int) -> int:
    return x + 1

text = basic_no_opt.encode_json(add1, version="demo")
assert basic_no_opt.decode_json(text, expect_version="demo")(2) == 3

bson = CompressedBSONSerializer()
blob = bson.encode(basic_no_opt.encode(add1, version="demo"))
assert basic_no_opt.decode(bson.decode(blob))(2) == 3
```

## Sources

All links point at commit `9461ae3`.

- [`serializationmodule.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/core/serializationmodule.py): envelope and codec versions
- [`jsonserializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/jsonserializer.py) and [`bsonserializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/bsonserializer.py): transports, unit forms, control keys
- [`serializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/base/serializer.py) and [`deserializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/base/deserializer.py): IR writer and reader
- [`context.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/base/context.py): id tables and class resolution
- [`types.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/ir/attrs/types.py) and [`py.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/ir/attrs/py.py): attribute records
- [`group.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/ir/group.py#L353-L379): `DialectGroup` API
- [Tests](https://github.com/QuEraComputing/kirin/tree/9461ae32910bba4f5d89dbaddb32b86543f1d029/test/serialization): compact codec, SSA, method and type-attribute references, use-def, determinism, versions
