# VantaScript

Vanta (VantaScript) is an interpreted language aiming to mix **Python's ease of writing** with **optional TypeScript-style types and typesafety**.

Source files use the **`.vnt`** extension.

## Documentation

Full language docs live in [`docs/`](docs/index.html). Open `docs/index.html` in a browser, or serve the folder locally:

```bash
python3 -m http.server 8080 --directory docs
```

Then visit `http://localhost:8080`.

## Status

Minimal scaffold: lexer → parser → tree-walking interpreter. Supports `print`/`range`/`len`/`str`/`int`/`float`/`type`/`read`/`input`/`eval`, strings (including methods like `split` / `replace`), ints, floats, bools, arrays (including methods like `contains` / `append` / `sort`), tuples, objects, `interface` / `interface free`, `blueprint` classes, `func`, `var`/`const`, `for`, `while`, `import`/`export` modules, and the native `random` / `math` / `time` / `json` / `test` / `graph` / `os` / `path` / `regex` / `csv` / `base64` / `hash` stdlibs.

## Build & run

Requires [Rust](https://rustup.rs/) (edition 2021).

Easiest from the repo root:

```bash
./vnt examples/hello.vnt
```

Or via Cargo alias:

```bash
cargo vnt examples/hello.vnt
```

Expected output:

```
Hello, World!
```

After a release build (or `cargo install --path .`), you can run the binary directly:

```bash
cargo build --release
./target/release/vantac examples/hello.vnt
```

## Editor highlighting & icons (VS Code / Cursor)

A TextMate grammar, IntelliSense for `math` / `random`, file icons, and a **Run** play button live in [`editors/vscode`](editors/vscode). After installing, reload the window for `.vnt` highlighting, member suggestions, the Vanta “V” icon, and the editor title Run control (same play button as Python).

```bash
# Cursor (folder name must match package.json version)
EXT="$HOME/.cursor/extensions/vantascript.vantascript-0.6.2"
ln -sfn "$(pwd)/editors/vscode" "$EXT"
# If colors/completions vanish after a version bump, clear a stale obsolete flag:
python3 -c "import json,os; p=os.path.expanduser('~/.cursor/extensions/.obsolete'); d=json.load(open(p));
[d.pop(k,None) for k in list(d) if k.startswith('vantascript.vantascript')];
json.dump(d, open(p,'w'), separators=(',',':'))"

# VS Code
ln -sfn "$(pwd)/editors/vscode" "$HOME/.vscode/extensions/vantascript.vantascript-0.6.2"
```

Then run **Developer: Reload Window**. In the status bar, language mode should say **VantaScript** (not Plain Text / TypeScript).

With `vantac` on your `PATH` (or a workspace `target/debug/vantac` build), the extension shows **type warnings** and parse errors as squiggles — for example `var x: string = "a"` followed by `x = 1`. Toggle via `vantascript.diagnostics.enable`; set `vantascript.vantacPath` if the binary is not on `PATH`. Click the play button (or use **VantaScript: Run File** / Cmd/Ctrl+F5) to run the current `.vnt` file in a “VantaScript” terminal via `vantac`.

After `import math from "math"` (or `random` / `time` / `json` / `test` / `graph` / `os` / `path` / `regex` / `csv` / `base64` / `hash`), typing `math.` / `random.` / `time.` / `json.` / `test.` / `graph.` / `os.` / `path.` / `regex.` / `csv.` / `base64.` / `hash.` suggests members. Import paths also suggest those module names.

`.vnt` files use a teal Material Icon Theme clone (TypeScript-style badge). A custom **VS** badge SVG also lives in `editors/vscode/icons/` for a future dedicated icon theme.

## Project layout

| Path | Role |
|------|------|
| `src/token.rs` / `lexer.rs` | Source → tokens |
| `src/ast.rs` / `parser.rs` | Tokens → AST |
| `src/checker.rs` | Static type warnings for the editor / `vantac check` |
| `src/interpreter.rs` | Tree-walking evaluation |
| `src/main.rs` | `vantac` CLI |
| `examples/` | Sample `.vnt` programs |
| `stdlib/` | Builtin signature catalog |
| `editors/vscode/` | Syntax highlighting + diagnostics extension |

## Variables

```vnt
var msg: string = "hello"
print(msg)

# type annotation is optional
var name = "Vanta"

# const cannot be reassigned
const title: string = "Test"
```

## Types

Annotations are checked at runtime on declare, assign, args, and returns.

| Type | Matches |
|------|---------|
| `string` | strings |
| `int` | integers |
| `float` | floats |
| `number` | int or float |
| `bool` | `True` / `False` |
| `null` | `null` |
| `void` | empty/`return` with no value (same runtime value as `null`) |
| `any` | everything (unwraps `unknown`) |
| `unknown` | everything on write; value may only flow into `unknown` / `any` |
| `function` | functions |
| `T[]` | arrays of `T` |
| `(T, U)` | tuples |
| `A \| B` | union (first matching arm wins) |

```vnt
type Id = string | int | null
var x: Id = "a"
var y: unknown = 1
var z: any = y          # escape hatch from unknown
print(z + 1)            # 2

func noop() -> void {
  return
}
```

`type Name = …` declares a file-local alias (`type()` the builtin still works). See [`examples/types_demo.vnt`](examples/types_demo.vnt).

## String methods

Intrinsic methods on string values (return a new value; the receiver is not mutated):

| Method | Example |
|--------|---------|
| `split` | `"a,b,c".split(",")` → `[a, b, c]` |
| `replace` | `"hi there".replace("hi", "hello")` → `"hello there"` |
| `upper` / `lower` | `"Hi".lower()` → `"hi"` |
| `trim` | `"  x  ".trim()` → `"x"` |
| `contains` | `"hello".contains("ell")` → `True` |
| `starts_with` / `ends_with` | `"hello".starts_with("he")` → `True` |
| `list` | `"hi".list()` → `[h, i]` |

```vnt
var parts = "a,b,c".split(",")
print(parts[0])                 # a
print("  x  ".trim().upper())   # X
```

An empty `split` separator is a runtime error. Character counting for `len` / indexing uses Unicode scalars (same as these methods).

## Array methods

Intrinsic methods on array values (return a new value; the receiver is not mutated — reassign if you want to keep the result: `xs = xs.append(4)`):

| Method | Example |
|--------|---------|
| `contains` | `[1, 2].contains(2)` → `True` |
| `index` / `count` | `[1, 2, 2].index(2)` → `1`; `.count(2)` → `2` |
| `first` / `last` | `[1, 2, 3].first()` → `1` |
| `is_empty` | `[].is_empty()` → `True` |
| `append` / `prepend` | `[1].append(2)` → `[1, 2]` |
| `concat` | `[1].concat([2, 3])` → `[1, 2, 3]` |
| `slice` | `[1, 2, 3].slice(1)` → `[2, 3]`; `.slice(0, 2)` → `[1, 2]` |
| `insert` | `[1, 3].insert(1, 2)` → `[1, 2, 3]` |
| `remove` / `remove_at` | `[1, 2, 3].remove(2)` → `[1, 3]` |
| `reverse` / `sort` | `[3, 1, 2].sort()` → `[1, 2, 3]` |
| `join` | `["a", "b"].join("-")` → `"a-b"` |

```vnt
var xs = [1, 2, 3]
print(xs.contains(2))   # True
xs = xs.append(4)
print(xs.join(","))     # 1,2,3,4
```

`index` / `remove` error if the value is missing. `first` / `last` error on an empty array. `sort` accepts homogeneous int, float, or string arrays (or mixed int/float); other mixes are errors. Indexes are non-negative ints.

## Arrays, tuples, and loops

```vnt
var list: int[] = [1, 2, 3]

for index, item in list {
  print(index, item)
}

# single binder (no index)
for item in list {
  print(item)
}

var t = (10, 20, 30)
# or: var t: (int, int, int) = (10, 20, 30)

for i, value in t {
  print(i, value)
}
```

## Booleans and while

```vnt
var x: bool = True

while x {
  print("once")
  x = False
}

while x iterate i {
  print(i)   # 0, 1, 2, ...
  x = False
}
```

## If / elif / else

```vnt
if ready {
  print("ready")
} elif fallback {
  print("fallback")
} else {
  print("neither")
}
```

## Comparisons

```vnt
1 == 1    # equal
1 != 2    # not equal
3 > 2     # greater
2 < 3     # less
3 >= 3    # greater or equal
2 <= 3    # less or equal

while n < 3 {
  print(n)
}
```

`==` / `!=` work on values of the same kind (ints and floats may compare across kinds). `<` `>` `<=` `>=` require numeric operands.

## Logical operators

```vnt
if x and y { }     # also: x && y
if x or y { }      # also: x || y
if not x { }       # also: !x
```

Operands must be booleans (same rule as `if` / `while`). `and` / `or` short-circuit. Precedence (low → high): `or` / `||`, then `and` / `&&`, then comparisons; `not` / `!` bind with unary `-`.

## Ternary

```vnt
var text = (age < 18) ? "Minor" : "Adult"
var text = age < 18 ? "Minor" : age < 65 ? "Adult" : "Senior"
```

Condition must be a boolean. Only the taken branch is evaluated. Right-associative (nested `else` without extra parens).

## Arithmetic

```vnt
2 + 3      # add (also string concat)
5 - 2      # subtract
3 * 4      # multiply
7 / 2      # divide (int truncate toward zero)
7 // 2     # floor divide (ints only)
7 % 2      # modulo (ints only)
2 ** 8     # power
1.5 + 2    # mixed int/float → float
2 ** 0.5   # float power

x = 10
x += 1
x -= 1
x *= 2
x /= 2
```

## Functions

```vnt
func test() {
  print("hi")
}

test()
```

Parameters can be typed, optional (`?`), or variadic (`*`):

```vnt
func greet(name: string, title?: string) -> string {
  if title == null {
    return name
  }
  return title
}

func show(args*) {
  print(args[0])
}
```

Missing optional args become `null`. Variadic args are collected into an array. Return types use `-> type` and are checked at runtime.

Use `return` (with or without a value) to leave a function early:

```vnt
func greet(name) {
  if name == "" {
    return "anonymous"
  }
  return name
}
```

## Break / continue

Inside `for` / `while` loops:

```vnt
for i, item in list {
  if item == 2 { continue }
  if item == 4 { break }
  print(item)
}
```

## Built-in functions

Always available (cannot be redefined):

| Builtin | Example |
|---------|---------|
| `print` | `print("hi", 1)` |
| `range` | `range(3)` → `[0, 1, 2]`; `range(2, 5)` → `[2, 3, 4]` |
| `len` | `len([1, 2])`, `len("hi")` |
| `str` | `str(42)` → `"42"` |
| `int` | `int("7")`, `int(3.9)` → `3` |
| `float` | `float(3)` → `3.0`, `float("2.5")` |
| `type` | `type(1)` → `"int"`, `type(1.5)` → `"float"` |
| `read` | `read("file.txt")` → file contents as a string |
| `input` | `input("age? ")` → reads a line from stdin (prompt optional) |

Paths for `read` are resolved relative to the current `.vnt` file (absolute paths work as-is). There is also a statement form that binds the contents:

```vnt
read "file.txt" as text
print(text)

var text: string = read("file.txt")
```

Signatures for docs/editor live in [`stdlib/builtins.vnt`](stdlib/builtins.vnt). You can declare the same form yourself:

```vnt
builtin range(n: int) -> int[]
builtin len(value) -> int
```

`builtin` lines are signatures only (no body); the runtime implements the real behavior.

## Modules (import / export)

Names are private unless exported. Paths are resolved relative to the importing file; omit `.vnt` and it is added automatically.

**Export**

```vnt
export *              # every top-level func and global var
export *:func         # every top-level func
export *:var          # every top-level global var

export func add(a, b) {
  return a + b
}

export var PI: int = 3

func helper() { }
export helper         # export after defining
```

`export *` / `export *:func` / `export *:var` are whole-file markers — position in the file does not matter.

**Import**

```vnt
import add from "math_lib" as sum
print(sum(1, 2))

import * from "math_lib" as math
print(math.PI)
print(math.add(2, 3))

# no `as` → import the whole module under that name
import random from "random"
print(random.int(1, 10))
```

See `examples/math_demo.vnt`, `examples/time_demo.vnt`, `examples/import_demo.vnt`, and `examples/random_demo.vnt`.

## Random stdlib

Built-in module (no local file required):

```vnt
import random from "random"

random.seed(42)
print(random.int(1, 10))
print(random.bool())
print(random.choice([1, 2, 3]))
print(random.shuffle([1, 2, 3]))
print(random.sample([1, 2, 3, 4], 2))
print(random.bytes(4))
print(random.chance(50))
print(random.sign())
print(random.fill(5, 0, 9))
```

Signatures live in [`stdlib/random.vnt`](stdlib/random.vnt).

## Math stdlib

Built-in module with constants and essential math functions:

```vnt
import math from "math"

print(math.PI)
print(math.sin(math.PI / 2))
print(math.sqrt(2))
print(math.pow(2, 10))
print(math.gcd(48, 18))
print(math.factorial(6))
print(math.clamp(15, 0, 10))
```

Constants: `PI`/`pi`, `E`/`e`, `TAU`/`tau`, `INF`/`inf`, `NAN`/`nan`, `PHI`/`phi`, `SQRT2`, `SQRT1_2`, `LN2`, `LN10`, `LOG2E`, `LOG10E`, `FRAC_PI_2`, `FRAC_PI_3`, `FRAC_PI_4`, `FRAC_1_PI`. Signatures live in [`stdlib/math.vnt`](stdlib/math.vnt).

## Time stdlib

Built-in module for the local wall clock and date parts (no timezones):

```vnt
import time from "time"

print(time.now())
print(time.format())
print(time.year(), time.month(), time.day())
time.sleep(0.1)
print(time.monotonic())
var parts = time.local()
print(parts.hour, parts.minute)
```

Signatures live in [`stdlib/time.vnt`](stdlib/time.vnt).

## Os stdlib

Built-in module for process environment and platform info. Working directory APIs use the **process** cwd (not script-relative like `fs`):

```vnt
import os from "os"

print(os.platform(), os.arch())
print(os.cwd())
print(os.home())
print(os.temp_dir())
print(os.sep())
print(os.env("PATH"))
print(os.env("MISSING", "fallback"))
print(os.args())
# os.chdir("/tmp")
# os.exit(0)
```

Trailing CLI args after the script path are available via `os.args()` (`vantac run app.vnt a b` → `["a", "b"]`). Signatures live in [`stdlib/os.vnt`](stdlib/os.vnt). See [`examples/os_demo.vnt`](examples/os_demo.vnt).

## Path stdlib

Built-in module for pure path-string helpers (complements `fs` I/O and `os` process APIs):

```vnt
import path from "path"

print(path.join("a", "b", "c.txt"))
print(path.basename("/tmp/c.txt"))
print(path.dirname("/tmp/c.txt"))
print(path.ext("c.txt"), path.stem("c.txt"))
print(path.normalize("a/./b/../c"))
print(path.is_abs("/tmp"))
print(path.abs("."))
print(path.relative("a/b", "a/b/c/d"))
print(path.split("/tmp/c.txt"))
print(path.splitext("/tmp/c.txt"))
print(path.sep())
```

`path.abs` uses the process cwd (same as `os.cwd`). Signatures live in [`stdlib/path.vnt`](stdlib/path.vnt). See [`examples/path_demo.vnt`](examples/path_demo.vnt).

## Regex stdlib

Built-in module for regular expressions (Rust regex syntax):

```vnt
import regex from "regex"

print(regex.test("\\d+", "abc123"))
var m = regex.find("(\\w+)@(\\w+)", "hi a@b there")
print(m.matched, m.start, m.end, m.groups)
print(regex.findall("\\w+", "one two three"))
print(regex.replace("\\s+", "a  b  c", "_", 1))
print(regex.split(",", "a,b,c"))
print(regex.escape("a+b?"))
```

`find` / `finditer` return objects `{ matched, start, end, groups }` (`groups` are capture groups 1..; unmatched optionals are `null`). Signatures live in [`stdlib/regex.vnt`](stdlib/regex.vnt). See [`examples/regex_demo.vnt`](examples/regex_demo.vnt).

## Csv stdlib

Built-in module for comma-delimited CSV text (pair with `fs` for files):

```vnt
import csv from "csv"

var rows = csv.parse("a,b\n1,2")
print(csv.stringify(rows))

var people = csv.parse("name,age\nAda,36", True)
print(people[0].name)
print(csv.stringify(people))
print(csv.valid("a,b\n1,2"))
```

`parse(..., True)` uses the first row as object keys (empty headers become `col_0`, …). `stringify` accepts `string[][]` or `object[]` (object keys sorted for a stable header). Signatures live in [`stdlib/csv.vnt`](stdlib/csv.vnt). See [`examples/csv_demo.vnt`](examples/csv_demo.vnt).

## Base64 stdlib

Built-in module for Base64 encode/decode (standard and URL-safe):

```vnt
import base64 from "base64"

print(base64.encode("hello"))
print(base64.decode("aGVsbG8="))
print(base64.url_encode("hello?"))
print(base64.url_decode(base64.url_encode("hello?")))
```

`encode` / `decode` use standard Base64 with padding. `url_encode` / `url_decode` use the URL-safe alphabet without padding. Decode errors on invalid Base64 or non-UTF-8 output. Signatures live in [`stdlib/base64.vnt`](stdlib/base64.vnt). See [`examples/base64_demo.vnt`](examples/base64_demo.vnt).

## Hash stdlib

Built-in module for checksum digests (SHA-256 and MD5), not a full crypto suite:

```vnt
import hash from "hash"
import fs from "fs"

print(hash.sha256("hello"))
print(hash.md5("hello"))
fs.write("note.txt", "hello")
print(hash.file_hash("note.txt"))
print(hash.file_hash("note.txt", "md5"))
```

`sha256` / `md5` hash UTF-8 text. `file_hash` hashes raw file bytes (path relative to the script, same as `fs`); the optional second argument is `"sha256"` (default) or `"md5"`. Digests are lowercase hex. Signatures live in [`stdlib/hash.vnt`](stdlib/hash.vnt). See [`examples/hash_demo.vnt`](examples/hash_demo.vnt).

## JSON stdlib

Built-in module for parsing and working with JSON:

```vnt
import json from "json"

read "sample.json" as text
var payload = json.parse(text)
print(payload.name)
print(json.stringify(data, 2))
print(json.keys(data))
print(json.get(data, "missing", "fallback"))
```

Also: `json.valid`, `json.values`, `json.entries`, `json.has`, `json.set`, `json.clone`, and type predicates (`json.is_object`, `json.is_array`, …). Signatures live in [`stdlib/json.vnt`](stdlib/json.vnt).

## Test stdlib

Built-in module for unit-test assertions. Soft checks return `{ ok, message }`; wrap them in `test.assert(...)` for fail-fast hard checks:

```vnt
import test from "test"

test.assert(test.eq(1 + 1, 2))
test.assert(test.near(0.1 + 0.2, 0.3, 0.0001))

var r = test.contains([1, 2, 3], 9)
if r.ok == False {
  print(r.message)
}
```

Also: `neq`, `is_true`, `is_false`, `is_null`, `type_is`, and `fail(message)`. Signatures live in [`stdlib/test.vnt`](stdlib/test.vnt). See [`examples/test_demo.vnt`](examples/test_demo.vnt).

## Graph stdlib

Built-in matplotlib-style plotting module. Series accumulate on a stateful current figure; render with `show()` (interactive window) or `savefig("out.png")`:

```vnt
import graph from "graph"
import math from "math"

var xs = []
var ys = []
for i in range(100) {
  xs.append(i / 10.0)
  ys.append(math.sin(i / 10.0))
}

graph.plot(xs, ys, { label: "sin", color: "b" })
graph.title("Sine")
graph.xlabel("x")
graph.ylabel("y")
graph.grid(True)
graph.legend(True)
graph.savefig("sine.png")
# graph.show()
```

Also: `figure`, `clf`, `subplot`, `scatter`, `bar`, `hist`, `pie`, `xlim`/`ylim`, `close`. Colors accept `0xRRGGBB`, `"#RRGGBB"`, or letter codes (`r`/`g`/`b`/…). Signatures live in [`stdlib/graph.vnt`](stdlib/graph.vnt). See [`examples/graph_demo.vnt`](examples/graph_demo.vnt).

## Objects and interfaces

Object literals use identifier keys (trailing commas allowed). Interfaces describe shapes; `interface free` allows extra fields.

```vnt
interface free Test {
  x: string
  y: int[]
  t: any
}

var x: Test = {
  x: "test",
  y: [1, 2, 3],
  t: 10
}

x.h = 10   # OK — Test is free
print(x.h)
```

Without `free`, the interface is sealed: extra fields on create or `obj.extra = …` are errors. Field separators in interfaces are newlines; semicolons are optional. Interfaces are file-local (not importable yet). See `examples/objects.vnt`.

## Blueprints

`blueprint` declares a class with `public` / `private` fields and methods. Methods take an explicit first parameter named `this`. Instantiate with `Name(args…)`, which runs `constructor`. Inherit with `blueprint Child(Parent)` or `blueprint Child(Parent:*)` (`:*` lets the child access the parent’s private members). Use `super(this, …)` / `super.method(this, …)` for parent calls.

```vnt
blueprint ParentCounter {
  private var value: int = 0
  public func constructor(this, start: int) { this.value = start }
  public func get(this) -> int { return this.value }
}

blueprint Counter(ParentCounter:*) {
  public func constructor(this, start: int) { super(this, start) }
  public func inc(this) { this.value += 1 }
}

var c = Counter(10)
c.inc()
print(c.get())   # 11
```

See `examples/blueprint_demo.vnt`.

### Data blueprints

Field-only shorthand with an auto-generated constructor. `Type*` is public; `name?` is an optional ctor arg (must follow required fields; omitted → `null`). Inherit with `[Parent]` / `[Parent:*]` from another data blueprint only.

```vnt
data blueprint Point(x: int*, y: int*)
data blueprint NamedPoint(z: int*, label?: string*)[Point:*]

var p = NamedPoint(1, 2, 3, "hi")
print(p.x)
```

See `examples/data_blueprint_demo.vnt`.

## Roadmap (later)

- Fuller typechecking and richer collection APIs
