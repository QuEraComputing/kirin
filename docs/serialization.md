# IR serialization format

This spec defines codec v2 for readers and writers of Kirin IR payloads. Codec v2 shipped in Kirin `0.23.0`. See the [reference implementation at `9461ae3`](https://github.com/QuEraComputing/kirin/commit/9461ae32910bba4f5d89dbaddb32b86543f1d029).

## 1. Encoding and decoding

An `ir.Method` is serialized as a `SerializationModule` and stored as JSON or gzip-compressed BSON.

| Task | API (`group` is a `DialectGroup`) |
| --- | --- |
| Method ↔ module | `group.encode(method, version="")` · `group.decode(module)` |
| Module ↔ JSON text | `JSONSerializer().encode(module)` · `JSONSerializer().decode(text)` |
| Module ↔ gzip BSON bytes | `CompressedBSONSerializer().encode(module)` · `CompressedBSONSerializer().decode(blob)` |
| Method ↔ JSON text | `group.encode_json(method, version="")` · `group.decode_json(text, expect_version=None)` |

## 2. Envelope and versioning

```text
{"__serialization_module__": true, "codec_version": 2, "version": "0.1.0", "body": {"$u": ["method", {...}]}}
```

| Key | Value |
| --- | --- |
| `__serialization_module__` | Raw `true` (envelope marker) |
| `codec_version` | Raw integer `2`, written by Kirin |
| `version` | Raw string supplied by the caller, default `""` |
| `body` | Root `method` unit |

Readers require integer `codec_version: 2` and read a missing `version` as `""`. `decode_json` raises `ValueError` if `version` differs from `expect_version`. `expect_version=None` skips the check. Decoding keeps `version` on the `SerializationModule`; the rebuilt `Method` does not carry it.

### 2.1 Versioning

`codec_version` identifies the wire format. Different Kirin package releases can share the same codec version.

| Field | Who sets it | When it changes |
| --- | --- | --- |
| `codec_version` | Kirin writes it automatically. | Kirin bumps it when a wire-format change would make an older reader reject or misread a payload. |
| `version` | The language supplies it to `encode` or `encode_json`. | The language bumps it when an incompatible change affects a dialect in its group. |

A language can use its package version if it identifies the dialect definitions, including any Kirin-provided dialects in the group.

For releases, pass a plain `MAJOR.MINOR.PATCH` string such as `"1.2.0"`. Kirin stores it verbatim, so development builds can supply a string such as `"1.3.0.dev0"`.

A service may accept a language label in the job request metadata alongside the serialized program. One optional convention uses `<language>.v<version>`, for example `mylang.v0.1.0` for language `mylang` at version `0.1.0`. The Kirin envelope carries `"version": "0.1.0"`, as shown in §8.1.

Inspect the envelope before resolving classes. Reading these fields needs no Kirin import.

```python
import gzip
import json

import bson  # from pymongo, as used by Kirin

envelope = json.loads(text)                      # JSON transport
# envelope = bson.decode(gzip.decompress(blob))  # gzip BSON transport
codec_version = envelope["codec_version"]        # 2
version = envelope.get("version", "")            # "1.2.0"
```

## 3. Units

A unit is written in one of two forms:

```text
{"$u": [kind, data]}
{"$u": [kind, module_name, class_name, data]}
```

Writers emit the short form when the Python module and class exactly match the kind’s table entry and the long form otherwise. Readers accept either valid form, including a long form whose descriptor matches the table. Readers reject short forms with unlisted kinds. The kind and descriptor components are strings, and `data` must decode to a map.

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

**Control keys.** A map with only `$u` or `$m` is a control record. Escape a literal map with either single key as `{"$m": [[key, value]]}`. Readers require string keys and reject duplicates in those pairs. Reserve `__serialization_module__` and `__serialization_unit__` for control records. Python dictionaries use `dict` units.

Readers also accept verbose units with `__serialization_unit__: true` and separate `kind`, `module_name`, `class_name`, and `data` fields. Readers leave compact tags inside verbose unit data as maps.

## 4. IR records

The tables list fields in reader order. Map key order is irrelevant. Decode definitions before references that depend on them (§6). “Raw” means a plain JSON or BSON value.

| Kind | Data fields |
| --- | --- |
| `method` | `id` raw string · `sym_name` raw string · `arg_names` raw array of strings or `null` · `nargs` `int` unit, self included · `dialects` `dialect_group` unit · `code` `statement` unit · `fields` `tuple` unit of closure-captured values |
| `statement` | `id` raw string · `dialect` `dialect` unit · `name` `str` unit · `_args` `tuple` unit of operands · `_results` `list` unit of `result-value` units · `_name_args_slice` `dict` unit mapping operand field names to an `int` (one operand) or `slice` (a run) over `_args` · `attributes` `dict` unit mapping property names to attribute units · `successors` `list` unit of blocks · `_regions` `list` unit of regions. The descriptor names the statement class. |
| `region` | `id` raw string · `blocks` raw array of block units, in order |
| `block` | `id` raw string · `_args` raw array of `block-arg` units · `stmts` raw array of statement units, in order |
| `block-arg` | `kind` raw `"block-arg"` · `id` raw SSA id · `blk_id` raw id of the owning block · `index` raw integer from 0 · `type` attribute unit · `name` raw string or `null` |
| `result-value` | `kind` raw `"result-value"` · `id` raw SSA id · `owner` `str` unit holding the defining statement's id · `index` raw integer from 0 · `type` attribute unit · `name` raw string or `null` |
| `dialect_group` | `data` `frozenset` unit of `dialect` units, sorted by name |
| `dialect` | `name` raw string, e.g. `"py.binop"` |
| `type` | Empty. The descriptor names an importable Python class. |

Write the root method in full. Emit every field listed above. Kirin's reader accepts these omissions in IR records.

| Record | Missing field | Default |
| --- | --- | --- |
| `method` | `arg_names` | `[]` |
| `region` | `id`, `blocks` | Unregistered region, empty block list |
| `block` | `_args` | `[]` |
| `block-arg`, `result-value` | `name` | `null` |

A block requires `stmts`, even when empty. See §6 for references.

## 5. Values and attributes

### 5.1 Python values

| Kind | Data fields |
| --- | --- |
| `bool` | `value`: writers emit `"True"` for true and `""` for false. Readers decode any non-empty string, including `"False"`, as true. |
| `int` | `value`: decimal string |
| `float` | `value`: Python `str(x)`, e.g. `"1.5"`, `"-0.0"`, `"inf"`, `"nan"`, `"1e+100"` |
| `str` | `value`: the string |
| `bytes`, `bytearray` | `value`: lowercase hex, two digits per byte |
| `none` | empty |
| `list`, `tuple`, `set`, `frozenset` | `value`: raw array of units (sets are unordered) |
| `dict` | `keys`, `values`: parallel raw arrays of units. Decode all keys before values, then pair by index. Decoded keys must be hashable. |
| `range` | `start`, `stop`, `step`: `int` units |
| `slice` | `start`, `stop`, `step`: units, `none` for an unset part |

### 5.2 Attributes

An `attribute` unit’s `data` holds an inner unit and a raw `id` for shared type attributes (§6). The inner descriptor selects the decoder.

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
| `type-attribute` | `FunctionType` | `params_type` `tuple` of attributes · `return_type` attribute or `none` |

Type classes live in `kirin.ir.attrs.types` and `PyAttr` in `kirin.ir.attrs.py`.

## 6. Identity and references

IDs are opaque strings, scoped by envelope and namespace. One SSA namespace covers all block arguments and results. Reference data is `{"id": <id>}`; `region_ref` data also has `"kind": "region_ref"`.

| Reference | Namespace and ids | Resolution |
| --- | --- | --- |
| `method_ref` | methods: `m0`, `m1`, ... | Refers to a repeated `ir.Method` object. Register the method before its body to support recursion. |
| `ssa_ref` | SSA values: `%<name>`, `%<name>_<n>`, or `%<n>` | Use a reference for an operand already written. Otherwise write the full definition; if it appears again at its owner, reuse the decoded object. A result requires a registered owner statement. |
| `block_ref` | blocks: `%<n>` | Register each block before its contents. If first defined in `successors`, the region uses a `block_ref`. A `blk_id` naming an unknown block registers a placeholder, which later definitions and `block_ref`s reuse. |
| `region_ref` | regions: `%<n>` | Register each region before its blocks. |
| `attr_ref` | type attributes: `t0`, `t1`, ... | On the first repeat of a `TypeAttribute` object, add its ID to the original unit. Equal but distinct objects and non-type attributes are written in full. |
| `owner` field | statements: `%<name>`, `%<name>_<n>`, or `%<n>` | `result-value.owner` names the defining statement. |

Resolve references during traversal. Register statements before operands and results. Reject dangling references, duplicate type-attribute IDs, and SSA IDs reused across value kinds.

## 7. Reconstruction

- **Dialects.** The rebuilt method uses the receiving `DialectGroup`, which must contain all dialects listed in the method.
- **Classes.** Statement, block-argument, `type`, attribute, and dialect-group descriptors resolve via `importlib.import_module(module_name)` and a `class_name` lookup. An inner attribute descriptor may instead name a registered dialect and attribute class.
- **Extensions.** A generic reader can preserve an unfamiliar unit’s kind, descriptor, and data. Reconstructing a custom value requires its dialect’s decoding rules.
- **Trust.** Reconstruct only trusted payloads. Class resolution imports payload-named modules and runs deserializers. Inspect untrusted payloads as plain data.

| Preserved | Rebuilt | Not serialized |
| --- | --- | --- |
| Statements, operands, results, properties, types, blocks, regions, successor edges; method name, arity, argument names, closure fields; SSA value names; method and type-attribute sharing | Parent links, SSA use lists, method backedges | Source locations ([#900](https://github.com/QuEraComputing/kirin/issues/900)), method file and line, Python source, the Python function and module, pass callbacks, SSA hints; identity of other shared Python objects |

## 8. Example

```python
from kirin.prelude import basic_no_opt
from kirin.serialization.bsonserializer import CompressedBSONSerializer

@basic_no_opt
def add1(x: int) -> int:
    return x + 1

text = basic_no_opt.encode_json(add1, version="0.1.0")
assert basic_no_opt.decode_json(text, expect_version="0.1.0")(2) == 3

bson = CompressedBSONSerializer()
blob = bson.encode(basic_no_opt.encode(add1, version="0.1.0"))
assert basic_no_opt.decode(bson.decode(blob))(2) == 3
```

### 8.1 Complete JSON payload

Here a language `mylang`, built from the `func` and `ssacfg` dialects, encodes a one-argument function, `identity(x)`, at version `0.1.0`. A service using the optional convention in §2.1 could receive `mylang.v0.1.0` in the job request metadata alongside this payload. The `Return` operand references block argument `%x`. Its type reference `t1` resolves to the same type object as the signature input. An `ssa_ref` to an unknown ID must fail.

```json
{
  "__serialization_module__": true,
  "codec_version": 2,
  "version": "0.1.0",
  "body": {"$u": ["method", {
    "sym_name": "identity",
    "arg_names": ["#self#", "x"],
    "dialects": {"$u": ["dialect_group", {
      "data": {"$u": ["frozenset", {
        "value": [{"$u": ["dialect", {"name": "func"}]}, {"$u": ["dialect", {"name": "ssacfg"}]}]
      }]}
    }]},
    "code": {"$u": ["statement", "kirin.dialects.func.stmts", "Function", {
      "id": "%func",
      "dialect": {"$u": ["dialect", {"name": "func"}]},
      "name": {"$u": ["str", {"value": "func"}]},
      "_args": {"$u": ["tuple", {"value": []}]},
      "_results": {"$u": ["list", {
        "value": [
          {"$u": ["result-value", {
            "kind": "result-value",
            "id": "%0",
            "owner": {"$u": ["str", {"value": "%func"}]},
            "index": 0,
            "type": {"$u": ["attribute", "kirin.ir.attrs.types", "TypeofMethodType", {
              "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "TypeofMethodType", {}]}
            }]},
            "name": null
          }]}
        ]
      }]},
      "_name_args_slice": {"$u": ["dict", {"keys": [], "values": []}]},
      "attributes": {"$u": ["dict", {
        "keys": [
          {"$u": ["str", {"value": "sym_name"}]},
          {"$u": ["str", {"value": "slots"}]},
          {"$u": ["str", {"value": "signature"}]}
        ],
        "values": [
          {"$u": ["attribute", "kirin.ir.attrs.py", "PyAttr", {
            "data": {"$u": ["pyattr", "kirin.ir.attrs.py", "PyAttr", {
              "data": {"$u": ["str", {"value": "identity"}]},
              "pytype": {"$u": ["attribute", "kirin.ir.attrs.types", "PyClass", {
                "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "PyClass", {
                  "typ": {"$u": ["type", "builtins", "str", {}]},
                  "display_name": {"$u": ["str", {"value": "str"}]},
                  "prefix": {"$u": ["str", {"value": "py"}]}
                }]},
                "id": "t0"
              }]}
            }]}
          }]},
          {"$u": ["attribute", "kirin.ir.attrs.py", "PyAttr", {
            "data": {"$u": ["pyattr", "kirin.ir.attrs.py", "PyAttr", {
              "data": {"$u": ["tuple", {"value": [{"$u": ["str", {"value": "x"}]}]}]},
              "pytype": {"$u": ["attribute", "kirin.ir.attrs.types", "Generic", {
                "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "Generic", {
                  "body": {"$u": ["attribute", "kirin.ir.attrs.types", "PyClass", {
                    "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "PyClass", {
                      "typ": {"$u": ["type", "builtins", "tuple", {}]},
                      "display_name": {"$u": ["str", {"value": "tuple"}]},
                      "prefix": {"$u": ["str", {"value": "py"}]}
                    }]}
                  }]},
                  "vars": {"$u": ["tuple", {"value": []}]},
                  "vararg": {"$u": ["attribute", "kirin.ir.attrs.types", "Vararg", {
                    "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "Vararg", {
                      "typ": {"$u": ["attr_ref", {"id": "t0"}]}
                    }]}
                  }]}
                }]}
              }]}
            }]}
          }]},
          {"$u": ["attribute", "kirin.dialects.func.attrs", "Signature", {
            "data": {"$u": ["signature", "kirin.dialects.func.attrs", "Signature", {
              "inputs": {"$u": ["tuple", {
                "value": [
                  {"$u": ["attribute", "kirin.ir.attrs.types", "AnyType", {
                    "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "AnyType", {}]},
                    "id": "t1"
                  }]}
                ]
              }]},
              "output": {"$u": ["attr_ref", {"id": "t1"}]}
            }]}
          }]}
        ]
      }]},
      "successors": {"$u": ["list", {"value": []}]},
      "_regions": {"$u": ["list", {
        "value": [
          {"$u": ["region", {
            "id": "%0",
            "blocks": [
              {"$u": ["block", {
                "id": "%0",
                "stmts": [
                  {"$u": ["statement", "kirin.dialects.func.stmts", "Return", {
                    "id": "%return",
                    "dialect": {"$u": ["dialect", {"name": "func"}]},
                    "name": {"$u": ["str", {"value": "return"}]},
                    "_args": {"$u": ["tuple", {"value": [{"$u": ["ssa_ref", {"id": "%x"}]}]}]},
                    "_results": {"$u": ["list", {"value": []}]},
                    "_name_args_slice": {"$u": ["dict", {
                      "keys": [{"$u": ["str", {"value": "value"}]}],
                      "values": [{"$u": ["int", {"value": "0"}]}]
                    }]},
                    "attributes": {"$u": ["dict", {"keys": [], "values": []}]},
                    "successors": {"$u": ["list", {"value": []}]},
                    "_regions": {"$u": ["list", {"value": []}]}
                  }]}
                ],
                "_args": [
                  {"$u": ["block-arg", {
                    "kind": "block-arg",
                    "id": "%identity_self",
                    "blk_id": "%0",
                    "index": 0,
                    "type": {"$u": ["attribute", "kirin.ir.attrs.types", "FunctionType", {
                      "data": {"$u": ["type-attribute", "kirin.ir.attrs.types", "FunctionType", {
                        "params_type": {"$u": ["tuple", {"value": [{"$u": ["attr_ref", {"id": "t1"}]}]}]},
                        "return_type": {"$u": ["attr_ref", {"id": "t1"}]}
                      }]}
                    }]},
                    "name": "identity_self"
                  }]},
                  {"$u": ["block-arg", {
                    "kind": "block-arg",
                    "id": "%x",
                    "blk_id": "%0",
                    "index": 1,
                    "type": {"$u": ["attr_ref", {"id": "t1"}]},
                    "name": "x"
                  }]}
                ]
              }]}
            ]
          }]}
        ]
      }]}
    }]},
    "nargs": {"$u": ["int", {"value": "2"}]},
    "fields": {"$u": ["tuple", {"value": []}]},
    "id": "m0"
  }]}
}
```

## Sources

- [`serializationmodule.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/core/serializationmodule.py): envelope and codec versions
- [`jsonserializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/jsonserializer.py) and [`bsonserializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/bsonserializer.py): transports, unit forms, control keys
- [`serializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/base/serializer.py) and [`deserializer.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/base/deserializer.py): IR writer and reader
- [`context.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/serialization/base/context.py): id tables and class resolution
- [`types.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/ir/attrs/types.py) and [`py.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/ir/attrs/py.py): attribute records
- [`group.py`](https://github.com/QuEraComputing/kirin/blob/9461ae32910bba4f5d89dbaddb32b86543f1d029/src/kirin/ir/group.py#L353-L379): `DialectGroup` API
- [Tests](https://github.com/QuEraComputing/kirin/tree/9461ae32910bba4f5d89dbaddb32b86543f1d029/test/serialization): compact codec, SSA, method and type-attribute references, use-def, determinism, versions
