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

Minimal scaffold: lexer → parser → tree-walking interpreter. Supports `print`/`range`/`len`/`str`/`int`/`float`/`type`/`read`/`input`/`eval`/`all`/`race`, `async`/`await` (promises; concurrent `fetch.*_async` / `time.sleep_async`), strings (including methods like `split` / `replace`), ints, floats, bools, arrays (including methods like `contains` / `append` / `sort`), maps (`map[K, V]` with dynamic keys), tuples, objects, `interface` / `interface free`, `blueprint` classes, `enum`, `func`, closures, `var`/`const`, `for`, `while`, `import`/`export` modules, and the native `random` / `math` / `time` / `json` / `test` / `graph` / `os` / `path` / `regex` / `csv` / `base64` / `hash` / `uuid` / `color` / `crypto` / `compress` / `image` / `audio` stdlibs.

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

After `import math from "math"` (or `random` / `time` / `json` / `test` / `graph` / `os` / `path` / `regex` / `csv` / `base64` / `hash` / `uuid` / `color` / `crypto` / `compress` / `image` / `audio`), typing `math.` / `random.` / `time.` / `json.` / `test.` / `graph.` / `os.` / `path.` / `regex.` / `csv.` / `base64.` / `hash.` / `uuid.` / `color.` / `crypto.` / `compress.` / `image.` / `audio.` suggests members. Import paths also suggest those module names.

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

# inside functions: declare or update module globals
func setup() {
    global var ready = True
    global modify msg = "hi"
}
```

## Destructuring

Unpack tuples/arrays and objects in `var` / `const`, `for`, and `match`:

```vnt
var point = (10, 20)
var (x, y) = point
const [a, b] = [1, 2]          # [] or () — same exact-length rule

var person = { name: "Ada", age: 36 }
var { name, age } = person
var { name: n, age } = person  # rename

var nested = { point: (1, 2) }
var { point: (px, py) } = nested

for (x, y) in [(1, 2), (3, 4)] {
  print(x, y)
}
for { name, age } in people {
  print(name)
}

match person {
  case { name: "Ada", age: ?a } { print(a) }
  case { name, age } { print(name, age) }   # shorthand captures
  default { }
}
```

Positional patterns require a tuple or array of the exact length. Object patterns require an object (or blueprint instance); missing fields error on declare / fail to match in `case`. Existing `for i, item in xs` (comma = index + item) is unchanged. See [`examples/destructure_demo.vnt`](examples/destructure_demo.vnt).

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
| `map[K, V]` | maps with key type `K` (`string` or `int`) and value type `V` |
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

`type Name = …` declares a type alias (`type()` the builtin still works). Export with `export type` and import with `import t:Name from "…"`. See [`examples/types_demo.vnt`](examples/types_demo.vnt) and [`examples/types_import_demo.vnt`](examples/types_import_demo.vnt).

### `like` conversions

`expr like Type` converts at runtime (same rules as `str` / `int` / `float` for those targets):

```vnt
print(10 like string)    # "10"
print("10" like int)     # 10
print(0 like bool)       # False
```

Other targets fall back to normal type coercion/checking. See [`examples/like_demo.vnt`](examples/like_demo.vnt).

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
| `map` | `[1, 2].map((x) => x * 2)` → `[2, 4]` |
| `filter` | `[1, 2, 3].filter((x) => x > 1)` → `[2, 3]` |
| `reduce` | `[1, 2, 3].reduce((a, x) => a + x, 0)` → `6` |
| `find` | `[1, 2, 3].find((x) => x > 1)` → `2`; miss → `null` |
| `any` / `all` | `[1, 2].any((x) => x == 2)` → `True` |

```vnt
var xs = [1, 2, 3]
print(xs.contains(2))   # True
xs = xs.append(4)
print(xs.join(","))     # 1,2,3,4

print(xs.map((x) => x * 2))
print(xs.filter((x) => x % 2 == 0))
print(xs.reduce((acc, x) => acc + x, 0))
```

`index` / `remove` error if the value is missing. `first` / `last` error on an empty array. `sort` accepts homogeneous int, float, or string arrays (or mixed int/float); other mixes are errors. Indexes are non-negative ints.

`map` / `filter` / `reduce` / `find` / `any` / `all` take a function or lambda. Predicate callbacks (`filter` / `find` / `any` / `all`) must return `bool`. `reduce` requires an initial accumulator. Empty `any` → `False`; empty `all` → `True`. See [`examples/array_fp_demo.vnt`](examples/array_fp_demo.vnt).

## Maps

Maps hold dynamic `string` or `int` keys (not mixed in one map). Literals use contextual `map { … }` (objects stay identifier-keyed `{ x: 1 }`).

```vnt
var scores: map[string, int] = map {
  "alice": 10,
  "bob": 20
}
var empty: map[string, int] = map {}
var by_id: map[int, string] = map { 1: "a", 2: "b" }

print(scores["alice"])     # 10
scores["carol"] = 15       # in-place update
print("bob" in scores)     # True
print(len(scores))

for name, score in scores {
  print(name, score)
}
for name in scores {
  print(name)              # keys only
}
```

Index read `m[k]` errors if the key is missing — use `get` for a soft miss. Methods return a new map (like arrays); reassign to keep the result:

| Method | Example |
|--------|---------|
| `get` | `m.get("x")` → value or `null`; `m.get("x", 0)` with default |
| `set` | `m = m.set("x", 1)` |
| `has` / `contains` | `m.has("x")` → `True` |
| `remove` | `m = m.remove("x")` |
| `keys` / `values` / `entries` | `m.keys()` → `string[]` / `int[]`; `entries` → `(K, V)[]` |
| `is_empty` / `clear` | `m.is_empty()`; `m = m.clear()` |

See [`examples/map_demo.vnt`](examples/map_demo.vnt).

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

# Spread arrays or tuples into a new array:
var xs = [1, 2, 3]
print([...xs, 4])        # [1, 2, 3, 4]
print([0, ...xs])        # [0, 1, 2, 3]
print([...(1, 2), 3])    # [1, 2, 3]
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

## Nullish coalescing

```vnt
print(null ?? 10)     # 10
print(0 ?? 10)        # 0
print(False ?? True)  # False
print("hi" ?? "bye")  # hi
```

`a ?? b` evaluates to `a` unless `a` is `null`, in which case it evaluates `b` (right side is skipped when left is non-null). Only `null` triggers the fallback — `False`, `0`, and `""` are kept. Precedence is between ternary `?:` and `or` / `||`.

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

Parameters can be typed, optional (`?`), defaulted (`=`), or variadic (`*`):

```vnt
func greet(name: string, title?: string) -> string {
  if title == null {
    return name
  }
  return title
}

func hello(title = "Hi", name: string = "world") {
  return title + ", " + name
}

func show(args*) {
  print(args[0])
}
```

Missing `name?` args become `null`. Missing `name = expr` args use the default (evaluated at call time, so later defaults may reference earlier params). Do not combine `?` with `=`. Required params cannot follow optional/defaulted ones. Variadic args are collected into an array. Return types use `-> type` and are checked at runtime.

Use `return` (with or without a value) to leave a function early:

```vnt
func greet(name) {
  if name == "" {
    return "anonymous"
  }
  return name
}
```

### Closures

Lambdas and nested `func`s capture enclosing locals by shared binding (mutations stay visible after the outer call returns):

```vnt
func make_counter() {
  var n = 0
  return () => {
    n += 1
    return n
  }
}

var c = make_counter()
print(c())   # 1
print(c())   # 2

func make_adder(n) {
  return (x) => x + n
}
print(make_adder(5)(3))   # 8
```

See [`examples/closures_demo.vnt`](examples/closures_demo.vnt).

### Async / await

`async func` / `async (...) =>` return a `promise`. `await` unwraps (top-level or inside `async`). Concurrent HTTP:

```vnt
import fetch from "fetch"

async func fetch_many(urls) {
  var ps = urls.map((u) => fetch.get_async(u))
  return await all(ps)
}

var results = await fetch_many(["https://example.com", "https://example.org"])
```

Also: `race(promises)`, `time.sleep_async(seconds)`. Sync `fetch.get` / `time.sleep` remain blocking. See [`examples/async_fetch_demo.vnt`](examples/async_fetch_demo.vnt).

`await` cooperatively pumps open GUI windows and lets `rest.listen` accept more work, so:

- **REST:** async handlers that `await` sleep/fetch do not block other requests (see [`examples/rest_async_demo.vnt`](examples/rest_async_demo.vnt)).
- **GUI / games:** use `gui.sleep(win, secs)`, `gui.wait(win, promise)`, or `await time.sleep_async(...)` instead of `time.sleep` so the window stays responsive.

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
export *              # every top-level func, global var, interface, and type alias
export *:func         # every top-level func
export *:var          # every top-level global var
export *:interface    # every interface
export *:type         # every type alias

export func add(a, b) {
  return a + b
}

export var PI: int = 3

export interface Point {
  x: int
  y: int
}

export type Id = string | int

func helper() { }
export helper         # export after defining

interface Local { n: int }
export Local          # re-export by name when no func/var shares the name
```

`export *` / `export *:func` / `export *:var` / `export *:interface` / `export *:type` are whole-file markers — position in the file does not matter.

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

# type-level imports (interfaces / type aliases)
import i:Point from "geo"
import t:Id from "geo" as Ident
var p: Point = { x: 1, y: 2 }
var id: Ident = "ada"
```

See `examples/math_demo.vnt`, `examples/time_demo.vnt`, `examples/types_import_demo.vnt`, and `examples/random_demo.vnt`.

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

## Crypto stdlib

Built-in module for AES-256-GCM, HMAC-SHA256, and cryptographically secure random bytes:

```vnt
import crypto from "crypto"

var key = crypto.key()
var sealed = crypto.encrypt(key, "hello")
print(crypto.decrypt(key, sealed))
print(crypto.hmac_sha256("secret", "payload"))
print(crypto.random(16))
```

`key` returns a 32-byte AES-256 key as 64 hex characters. `encrypt` / `decrypt` use AES-256-GCM with a random 12-byte nonce prepended; the sealed blob is standard Base64. `hmac_sha256` digests UTF-8 key/message as lowercase hex. `random(n)` returns `n` CSPRNG bytes as lowercase hex. Signatures live in [`stdlib/crypto.vnt`](stdlib/crypto.vnt). See [`examples/crypto_demo.vnt`](examples/crypto_demo.vnt).

## Compress stdlib

Built-in module for gzip / zlib text compression (Base64 round-trips):

```vnt
import compress from "compress"

var blob = compress.gzip("hello hello hello")
print(compress.gunzip(blob))
print(compress.ratio("hello hello hello"))
print(compress.unzlib(compress.zlib("payload")))
```

`gzip` / `gunzip` use the gzip format. `zlib` / `unzlib` use zlib (DEFLATE with header and Adler-32). Compressed output is standard Base64. `ratio(text)` is `gzip_byte_len / utf8_byte_len` (empty text → `0.0`). Signatures live in [`stdlib/compress.vnt`](stdlib/compress.vnt). See [`examples/compress_demo.vnt`](examples/compress_demo.vnt).

## Image stdlib

Built-in module for RGB images (`0xRRGGBB`, no alpha) — create/open/save, pixels, transforms, and drawing into `gui`:

```vnt
import image from "image"

var img = image.create(64, 32, 0x1e293b)
image.set(img, 0, 0, 0x22c55e)
var cropped = image.crop(img, 0, 0, 8, 8)
var flipped = image.flip(cropped, "h")
image.save(img, "out.png")

# with gui:
# image.draw(win, img, x, y)
```

Handles are `{ id: int }` objects. `open` / `save` resolve paths relative to the script directory; save paths must end with `.png`, `.jpg`, or `.jpeg`. Transforms (`resize`, `crop`, `flip`, `rotate`, `copy`) return new images. `rotate` accepts multiples of 90°. `blit` pastes one image onto another; `draw` blits into a `gui` window. Signatures live in [`stdlib/image.vnt`](stdlib/image.vnt). See [`examples/image_demo.vnt`](examples/image_demo.vnt).

## Audio stdlib

Built-in module for sound-file playback and sine tones (desktop audio output via rodio):

```vnt
import audio from "audio"
import time from "time"

audio.beep(440, 0.15)
var t = audio.tone(880, 0.4, { volume: 0.15 })
time.sleep(0.2)
audio.stop(t)

# var s = audio.play("sfx.wav", { loop: True, volume: 0.5 })
# audio.pause(s)
# audio.resume(s)
# audio.stop(s)
```

`play` / `tone` return `{ id: int }` handles. Paths for `play` are relative to the script (same as `fs`). `beep` blocks until the tone finishes; `tone` is non-blocking. Volume levels are `0..1` (`volume` per sound, `set_volume` master). Formats follow rodio defaults (WAV, MP3, OGG, FLAC, …). Signatures live in [`stdlib/audio.vnt`](stdlib/audio.vnt). See [`examples/audio_demo.vnt`](examples/audio_demo.vnt).

## Uuid stdlib

Built-in module for UUID helpers (scripting RNG, not a CSPRNG):

```vnt
import uuid from "uuid"
import random from "random"

random.seed(1)
print(uuid.v4())
print(uuid.nil())
print(uuid.valid(uuid.v4()))
```

`v4` generates a lowercase version-4 UUID using the same RNG as `random` / `stats` (so `random.seed` makes it deterministic). `nil` returns the all-zero UUID. `valid` checks hyphenated hex form (case-insensitive). Signatures live in [`stdlib/uuid.vnt`](stdlib/uuid.vnt). See [`examples/uuid_demo.vnt`](examples/uuid_demo.vnt).

## Color stdlib

Built-in module for packing and converting 24-bit `0xRRGGBB` colors used by `gui` / `graph`:

```vnt
import color from "color"

var green = color.rgb(34, 197, 94)
print(color.to_hex(green))
print(color.channels(green))
print(color.lerp(0x000000, 0xffffff, 0.5))
print(color.letter("b"))
print(color.cycle(0))
```

`rgb` packs channels `0..=255`. `hex` / `to_hex` convert `"#RRGGBB"` strings. `channels` returns `{ r, g, b }`. `lerp` blends per channel. `letter` and `cycle` match the matplotlib letters and tab10 palette used by `graph`. Signatures live in [`stdlib/color.vnt`](stdlib/color.vnt). See [`examples/color_demo.vnt`](examples/color_demo.vnt).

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

Object literals use identifier keys (trailing commas allowed). Interfaces describe shapes; `interface free` allows extra fields. Spread copies fields from another object; later fields override earlier ones.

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

var obj = { a: 1, b: 2 }
print({ ...obj, x: 1 })   # { a: 1, b: 2, x: 1 }
print({ ...obj, a: 9 })   # { a: 9, b: 2 }
```

Without `free`, the interface is sealed: extra fields on create or `obj.extra = …` are errors. Field separators in interfaces are newlines; semicolons are optional. Export with `export interface` and import with `import i:Name from "…"`. See `examples/objects.vnt`, `examples/types_import_demo.vnt`, and `examples/spread_demo.vnt`.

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

### Magic methods

Public blueprint methods with these names hook into operators and builtins:

| Method | Trigger |
|--------|---------|
| `__str__` | `str(obj)`, `print(obj)` |
| `__repr__` | used when `__str__` is missing for `str` / `print` |
| `__eq__` | `==` (and `!=` as the negation) |
| `__add__` | `+` (and `+=`) |
| `__len__` | `len(obj)` |
| `__lt__` | `<` |
| `__contains__` | membership `item in obj` |
| `__call__` | `obj(...)` |

```vnt
blueprint Box {
  public var items: any[] = []
  public func constructor(this, items: any[]) { this.items = items }
  public func __str__(this) -> string { return "Box(" + str(len(this.items)) + ")" }
  public func __len__(this) -> int { return len(this.items) }
  public func __contains__(this, item) -> bool { return this.items.contains(item) }
  public func __call__(this, item) { this.items = this.items.append(item) }
}

var b = Box([1, 2])
print(b)          # Box(2)
print(2 in b)     # True
b(3)
print(len(b))     # 3
```

See `examples/magic_methods_demo.vnt`.

### Data blueprints

Field-only shorthand with an auto-generated constructor. `Type*` is public; `name?` is an optional ctor arg (must follow required fields; omitted → `null`). Inherit with `[Parent]` / `[Parent:*]` from another data blueprint only.

```vnt
data blueprint Point(x: int*, y: int*)
data blueprint NamedPoint(z: int*, label?: string*)[Point:*]

var p = NamedPoint(1, 2, 3, "hi")
print(p.x)
```

See `examples/data_blueprint_demo.vnt`.

## Enums

String-backed enums. Bare members use the member name as their value. Access members with `Color.Red`. The enum name is a type annotation; only declared member values are accepted.

```vnt
enum Color = {
  Red = "Red",
  Blue,
  Green,
}

var c: Color = Color.Blue
print(c)              # Blue
print(c == "Blue")    # True

match c {
  case Color.Red { print("red") }
  case Color.Blue { print("blue") }
  default { print("other") }
}
```

Explicit values may be string, number, bool, or `null` literals. Enums are file-local as types; the enum object can be imported/exported like any other value. See `examples/enum_demo.vnt`.

## Roadmap (later)

- Fuller typechecking and richer collection APIs
