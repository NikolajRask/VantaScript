#!/usr/bin/env python3
"""Generate VantaScript docs HTML pages. Run from repo root: python3 docs/_gen.py"""

from pathlib import Path

ROOT = Path(__file__).resolve().parent

NAV = [
    ("Getting started", "getting-started.html", "top"),
    ("CLI", "cli.html", "top"),
    ("Overview", "guide/index.html", "guide"),
    ("Variables", "guide/variables.html", "guide"),
    ("Types & values", "guide/types-and-values.html", "guide"),
    ("Objects, interfaces & blueprints", "guide/objects.html", "guide"),
    ("Operators", "guide/operators.html", "guide"),
    ("Control flow", "guide/control-flow.html", "guide"),
    ("Functions", "guide/functions.html", "guide"),
    ("Modules", "guide/modules.html", "guide"),
    ("Builtins", "builtins.html", "ref"),
    ("Examples", "examples.html", "ref"),
]

# Flat order for prev/next
ORDER = [n[1] for n in NAV]


def rel(from_page: str, to: str) -> str:
    depth = from_page.count("/")
    prefix = "../" * depth
    return prefix + to


def asset(from_page: str, name: str) -> str:
    return rel(from_page, f"assets/{name}")


def header(from_page: str, landing: bool = False) -> str:
    home = rel(from_page, "index.html")
    gs = rel(from_page, "getting-started.html")
    guide = rel(from_page, "guide/index.html")
    builtins = rel(from_page, "builtins.html")
    examples = rel(from_page, "examples.html")
    toggle = "" if landing else '<button class="nav-toggle" type="button" aria-expanded="false" aria-controls="docs-sidebar">Menu</button>'
    return f"""  <header class="site-header">
    <a class="brand" href="{home}"><span class="brand-mark">V</span> VantaScript</a>
    <nav class="header-nav" aria-label="Primary">
      <a href="{gs}">Get started</a>
      <a href="{guide}">Language</a>
      <a href="{builtins}">Builtins</a>
      <a href="{examples}">Examples</a>
    </nav>
    {toggle}
  </header>"""


def sidebar(from_page: str) -> str:
    sections = [
        ("Start", "top"),
        ("Language guide", "guide"),
        ("Reference", "ref"),
    ]
    parts = ['    <aside class="sidebar" id="docs-sidebar" aria-label="Documentation">']
    for label, key in sections:
        parts.append(f'      <div class="sidebar-label">{label}</div>')
        for title, path, sec in NAV:
            if sec != key:
                continue
            href = rel(from_page, path)
            current = ' aria-current="page"' if path == from_page else ""
            parts.append(f'      <a href="{href}"{current}>{title}</a>')
    parts.append("    </aside>")
    return "\n".join(parts)


def pager(from_page: str) -> str:
    if from_page not in ORDER:
        return ""
    i = ORDER.index(from_page)
    prev_html = ""
    next_html = ""
    if i > 0:
        p = ORDER[i - 1]
        title = next(t for t, path, _ in NAV if path == p)
        prev_html = f'''    <a class="prev" href="{rel(from_page, p)}">
      <span class="label">Previous</span>
      <span class="title">{title}</span>
    </a>'''
    if i < len(ORDER) - 1:
        n = ORDER[i + 1]
        title = next(t for t, path, _ in NAV if path == n)
        next_html = f'''    <a class="next" href="{rel(from_page, n)}">
      <span class="label">Next</span>
      <span class="title">{title}</span>
    </a>'''
    return f"""  <nav class="doc-pager" aria-label="Page">
{prev_html}
{next_html}
  </nav>"""


def page(path: str, title: str, body: str, description: str) -> None:
    css = asset(path, "css/main.css")
    js = asset(path, "js/main.js")
    html = f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} — VantaScript</title>
  <meta name="description" content="{description}" />
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:ital,wght@0,400;0,500;1,400&family=IBM+Plex+Sans:wght@400;500;600;700&family=Syne:wght@600;700;800&display=swap" rel="stylesheet" />
  <link rel="stylesheet" href="{css}" />
</head>
<body>
{header(path)}
  <div class="docs-shell">
{sidebar(path)}
    <main class="doc-main">
      <article class="doc-article">
{body}
      </article>
{pager(path)}
    </main>
  </div>
  <script src="{js}"></script>
</body>
</html>
"""
    out = ROOT / path
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(html, encoding="utf-8")
    print(f"wrote {path}")


def landing() -> None:
    path = "index.html"
    css = asset(path, "css/main.css")
    js = asset(path, "js/main.js")
    html = f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>VantaScript — Docs</title>
  <meta name="description" content="VantaScript documentation: Python ease with optional TypeScript-style types." />
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:ital,wght@0,400;0,500;1,400&family=IBM+Plex+Sans:wght@400;500;600;700&family=Syne:wght@600;700;800&display=swap" rel="stylesheet" />
  <link rel="stylesheet" href="{css}" />
</head>
<body>
{header(path, landing=True)}
  <main class="landing">
    <div class="landing-inner">
      <h1 class="landing-brand hero-rise">Vanta<span>Script</span></h1>
      <p class="landing-headline hero-rise">Python ease. Optional types. One <code>.vnt</code> file.</p>
      <p class="landing-lead hero-rise">An interpreted language with a tree-walking runtime — variables, loops, functions, and modules.</p>
      <div class="cta-row hero-rise">
        <a class="btn btn-primary" href="getting-started.html">Get started</a>
        <a class="btn btn-ghost" href="guide/index.html">Language guide</a>
      </div>
    </div>
  </main>
  <script src="{js}"></script>
</body>
</html>
"""
    (ROOT / path).write_text(html, encoding="utf-8")
    print("wrote index.html")


PAGES = {}

PAGES["getting-started.html"] = (
    "Getting started",
    "Install and run your first VantaScript program.",
    """
        <h1>Getting started</h1>
        <p class="lead">Build the interpreter, write a <code>.vnt</code> file, and run it from the repo root.</p>

        <h2>Requirements</h2>
        <p>You need <a href="https://rustup.rs/">Rust</a> (edition 2021). Clone the VantaScript repository, then work from the project root.</p>

        <h2>Run a program</h2>
        <p>The easiest wrapper is <code>./vnt</code>:</p>
        <pre class="shell"><code>./vnt examples/hello.vnt</code></pre>
        <p>Or use the Cargo alias:</p>
        <pre class="shell"><code>cargo vnt examples/hello.vnt</code></pre>
        <p>Expected output:</p>
        <pre class="shell"><code>Hello, World!</code></pre>

        <h2>Release binary</h2>
        <p>After a release build (or <code>cargo install --path .</code>), run <code>vantac</code> directly:</p>
        <pre class="shell"><code>cargo build --release
./target/release/vantac examples/hello.vnt</code></pre>

        <h2>Your first program</h2>
        <p>Create a file ending in <code>.vnt</code>:</p>
        <pre class="vnt"><code>var msg: string = "Hello, World!"
print(msg)</code></pre>
        <p>Type annotations are optional. This is equally valid:</p>
        <pre class="vnt"><code>var msg = "Hello, World!"
print(msg)</code></pre>

        <h2>Editor support</h2>
        <p>Syntax highlighting for VS Code / Cursor lives in <code>editors/vscode</code>. Symlink the extension, then reload the window:</p>
        <pre class="shell"><code># Cursor
ln -sfn "$(pwd)/editors/vscode" "$HOME/.cursor/extensions/vantascript.vantascript-0.5.0"

# VS Code
ln -sfn "$(pwd)/editors/vscode" "$HOME/.vscode/extensions/vantascript.vantascript-0.5.0"</code></pre>
        <div class="note">Next, skim the <a href="cli.html">CLI</a> or jump into the <a href="guide/index.html">language guide</a>.</div>
""",
)

PAGES["cli.html"] = (
    "CLI",
    "How to run VantaScript with vantac, ./vnt, and cargo vnt.",
    """
        <h1>CLI</h1>
        <p class="lead">The <code>vantac</code> binary runs <code>.vnt</code> files. Wrappers in the repo call the same entrypoint.</p>

        <h2>vantac</h2>
        <pre class="shell"><code>vantac &lt;file.vnt&gt;
vantac run &lt;file.vnt&gt;
vantac help
vantac -h
vantac --help</code></pre>
        <p>Any argument that looks like a <code>.vnt</code> path (or exists as a file) is executed. Runtime and parse errors print to stderr and exit with status <code>1</code>.</p>

        <h2>Repo wrappers</h2>
        <table>
          <thead><tr><th>Command</th><th>What it does</th></tr></thead>
          <tbody>
            <tr><td><code>./vnt file.vnt</code></td><td>Runs via <code>cargo run -q --</code></td></tr>
            <tr><td><code>cargo vnt file.vnt</code></td><td>Cargo alias from <code>.cargo/config.toml</code></td></tr>
            <tr><td><code>./target/release/vantac file.vnt</code></td><td>Release binary after <code>cargo build --release</code></td></tr>
          </tbody>
        </table>

        <h2>Library API</h2>
        <p>Rust crates can call into the interpreter via the <code>vanta</code> library: <code>run</code>, <code>run_file</code>, <code>run_with_path</code>, and writer variants for capturing output.</p>
""",
)

PAGES["guide/index.html"] = (
    "Language overview",
    "What VantaScript is, how it runs, and what is supported today.",
    """
        <h1>Language overview</h1>
        <p class="lead">Vanta (VantaScript) mixes Python’s ease of writing with optional TypeScript-style types. Source files use the <code>.vnt</code> extension.</p>

        <h2>How it runs</h2>
        <p>Programs go through a classic pipeline:</p>
        <ol>
          <li><strong>Lexer</strong> — source → tokens</li>
          <li><strong>Parser</strong> — tokens → AST</li>
          <li><strong>Interpreter</strong> — tree-walking evaluation</li>
        </ol>
        <p>There is no bytecode or JIT yet; execution is a direct walk of the AST.</p>

        <h2>Status</h2>
        <p>The language is a working scaffold. Supported today:</p>
        <ul>
          <li>Strings, ints, floats, bools (<code>True</code>/<code>False</code>), <code>null</code>, arrays, tuples, objects</li>
          <li><code>interface</code> / <code>interface free</code>, <code>blueprint</code> classes, <code>enum</code>, optional type annotations (<code>any</code>)</li>
          <li><code>var</code> / <code>const</code>, <code>func</code>, <code>for</code>, <code>while</code>, <code>if</code>/<code>elif</code>/<code>else</code>, <code>match</code>, <code>try</code>/<code>catch</code>/<code>throw</code></li>
          <li><code>import</code> / <code>export</code> modules</li>
          <li>Builtins: <code>print</code>, <code>range</code>, <code>len</code>, <code>str</code>, <code>int</code>, <code>float</code>, <code>type</code>, <code>read</code>, <code>input</code>, <code>all</code>, <code>race</code></li>
          <li><code>async</code> / <code>await</code>, promises, <code>fetch.*_async</code>, <code>time.sleep_async</code></li>
          <li>Native stdlibs: <code>random</code>, <code>math</code>, <code>time</code></li>
        </ul>

        <h2>Not yet</h2>
        <ul>
          <li>Exporting / importing interfaces and blueprints across modules</li>
        </ul>

        <h2>Comments</h2>
        <pre class="vnt"><code># line comments start with #</code></pre>
        <p>No semicolons. Newlines separate statements.</p>
""",
)

PAGES["guide/variables.html"] = (
    "Variables",
    "Declare var and const bindings, assign values, and understand scoping.",
    """
        <h1>Variables</h1>
        <p class="lead">Bindings use <code>var</code> (mutable) or <code>const</code> (immutable). Types are optional and checked at runtime when present.</p>

        <h2>Declaration</h2>
        <pre class="vnt"><code>var msg: string = "hello"
print(msg)

# type annotation is optional
var name = "Vanta"

# const cannot be reassigned
const title: string = "Test"</code></pre>

        <h2>Assignment</h2>
        <p>Mutable variables support <code>=</code> and compound forms:</p>
        <pre class="vnt"><code>var x: int = 10
x = 20
x += 1
x -= 1
x *= 2
x /= 2</code></pre>
        <p>There is no <code>%=</code> or <code>**=</code> yet.</p>

        <h2>Scoping</h2>
        <p>VantaScript has <strong>globals</strong> and <strong>function locals</strong> only — not block scope. Bindings inside <code>if</code> / <code>for</code> / <code>while</code> live in the current function (or global) scope.</p>
        <div class="note">Loop binders use the same declare rules: they can overwrite a <code>var</code>, but redeclaring a <code>const</code> is an error.</div>
""",
)

PAGES["guide/types-and-values.html"] = (
    "Types & values",
    "Runtime values, type annotations, string and array methods, arrays, tuples, objects, and indexing.",
    """
        <h1>Types &amp; values</h1>
        <p class="lead">Values are strings, ints, floats, bools, null, arrays, tuples, objects, or modules. Annotations are optional and checked when you provide them.</p>

        <h2>Named types</h2>
        <table>
          <thead><tr><th>Annotation</th><th>Runtime</th></tr></thead>
          <tbody>
            <tr><td><code>string</code></td><td>String</td></tr>
            <tr><td><code>int</code></td><td>64-bit integer</td></tr>
            <tr><td><code>float</code></td><td>64-bit floating point</td></tr>
            <tr><td><code>number</code></td><td>Int or float</td></tr>
            <tr><td><code>bool</code></td><td><code>True</code> or <code>False</code></td></tr>
            <tr><td><code>null</code></td><td><code>null</code></td></tr>
            <tr><td><code>any</code></td><td>Accepts any value</td></tr>
            <tr><td>interface name</td><td>Object matching that interface</td></tr>
          </tbody>
        </table>
        <p>Builtin names and declared interfaces are checked strictly. Unknown type names are errors. See <a href="objects.html">Objects &amp; interfaces</a>.</p>

        <h2>Literals</h2>
        <pre class="vnt"><code>var s = "line\\n"
var n = 42
var f = 3.14
var sci = 1.5e-2
var ok = True
var missing = null
var o = { a: 1, b: "hi" }</code></pre>
        <p>String escapes: <code>\\n</code> <code>\\t</code> <code>\\r</code> <code>\\"</code> <code>\\\\</code>. Floats need a digit after <code>.</code> (so <code>1.field</code> stays member access). No multiline string literals yet.</p>

        <h2>String methods</h2>
        <p>Intrinsic methods on string values. They return a new value; the receiver is never mutated. Character indexing and <code>len</code> use Unicode scalars.</p>
        <table>
          <thead><tr><th>Method</th><th>Signature</th><th>Behavior</th></tr></thead>
          <tbody>
            <tr>
              <td><code>split</code></td>
              <td><code>s.split(sep) -&gt; string[]</code></td>
              <td>Split on <code>sep</code>. An empty separator is a runtime error.</td>
            </tr>
            <tr>
              <td><code>replace</code></td>
              <td><code>s.replace(from, to) -&gt; string</code></td>
              <td>Replace all occurrences of <code>from</code> with <code>to</code>.</td>
            </tr>
            <tr>
              <td><code>upper</code> / <code>lower</code></td>
              <td><code>s.upper()</code> / <code>s.lower()</code></td>
              <td>Case fold.</td>
            </tr>
            <tr>
              <td><code>trim</code></td>
              <td><code>s.trim() -&gt; string</code></td>
              <td>Trim whitespace from both ends.</td>
            </tr>
            <tr>
              <td><code>contains</code></td>
              <td><code>s.contains(sub) -&gt; bool</code></td>
              <td>Substring check.</td>
            </tr>
            <tr>
              <td><code>starts_with</code> / <code>ends_with</code></td>
              <td><code>s.starts_with(p)</code> / <code>s.ends_with(p)</code></td>
              <td>Prefix / suffix check.</td>
            </tr>
            <tr>
              <td><code>list</code></td>
              <td><code>s.list() -&gt; string[]</code></td>
              <td>Split into one-character strings (Unicode scalars).</td>
            </tr>
          </tbody>
        </table>
        <pre class="vnt"><code>var parts = "a,b,c".split(",")
print(parts[0])                 # a
print("hi there".replace("hi", "hello"))
print("  x  ".trim().upper())   # X
print("hello".contains("ell"))  # True
print("hi".list())              # [h, i]</code></pre>

        <h2>Arrays</h2>
        <pre class="vnt"><code>var list: int[] = [1, 2, 3]
print(list[0])
print(len(list))</code></pre>
        <p>Trailing commas are allowed. Nested array types like <code>int[][]</code> are expressible in annotations.</p>

        <h2>Array methods</h2>
        <p>Intrinsic methods on array values. They return a new value; the receiver is never mutated (reassign to keep the result: <code>xs = xs.append(4)</code>). Membership uses the same equality as <code>==</code>.</p>
        <table>
          <thead><tr><th>Method</th><th>Signature</th><th>Behavior</th></tr></thead>
          <tbody>
            <tr>
              <td><code>contains</code></td>
              <td><code>a.contains(x) -&gt; bool</code></td>
              <td>Membership check.</td>
            </tr>
            <tr>
              <td><code>index</code> / <code>count</code></td>
              <td><code>a.index(x) -&gt; int</code> / <code>a.count(x) -&gt; int</code></td>
              <td>First index (error if missing) / occurrence count.</td>
            </tr>
            <tr>
              <td><code>first</code> / <code>last</code></td>
              <td><code>a.first()</code> / <code>a.last()</code></td>
              <td>Ends of the array; error if empty.</td>
            </tr>
            <tr>
              <td><code>is_empty</code></td>
              <td><code>a.is_empty() -&gt; bool</code></td>
              <td><code>True</code> when length is 0.</td>
            </tr>
            <tr>
              <td><code>append</code> / <code>prepend</code></td>
              <td><code>a.append(x)</code> / <code>a.prepend(x)</code></td>
              <td>Copy with item added at end / front.</td>
            </tr>
            <tr>
              <td><code>concat</code></td>
              <td><code>a.concat(other) -&gt; array</code></td>
              <td>Concatenate; <code>other</code> must be an array.</td>
            </tr>
            <tr>
              <td><code>slice</code></td>
              <td><code>a.slice(start)</code> / <code>a.slice(start, end)</code></td>
              <td>Half-open <code>[start, end)</code>; non-negative ints; end clamped to length.</td>
            </tr>
            <tr>
              <td><code>insert</code></td>
              <td><code>a.insert(i, x) -&gt; array</code></td>
              <td>Insert at index <code>i</code> (<code>0..=len</code>).</td>
            </tr>
            <tr>
              <td><code>remove</code> / <code>remove_at</code></td>
              <td><code>a.remove(x)</code> / <code>a.remove_at(i)</code></td>
              <td>Drop first match (error if missing) / drop by index.</td>
            </tr>
            <tr>
              <td><code>reverse</code> / <code>sort</code></td>
              <td><code>a.reverse()</code> / <code>a.sort()</code></td>
              <td>Reversed / ascending copy. <code>sort</code> allows int, float, string, or mixed int/float.</td>
            </tr>
            <tr>
              <td><code>join</code></td>
              <td><code>a.join(sep) -&gt; string</code></td>
              <td>Join element display strings with <code>sep</code>.</td>
            </tr>
          </tbody>
        </table>
        <pre class="vnt"><code>var xs = [1, 2, 3]
print(xs.contains(2))   # True
xs = xs.append(4)
print(xs.join(","))     # 1,2,3,4
print([3, 1, 2].sort()) # [1, 2, 3]</code></pre>

        <h2>Tuples</h2>
        <pre class="vnt"><code>var t = (10, 20, 30)
# or: var t: (int, int, int) = (10, 20, 30)

var one = (7,)   # one-element tuple needs a trailing comma
var group = (7)  # grouping, not a tuple</code></pre>

        <h2>Indexing</h2>
        <p>Arrays, tuples, and strings support <code>[index]</code> with an int index. String indexing returns a one-character string. Out-of-range indexes are runtime errors. Object fields use <code>.</code>, not <code>[]</code>.</p>

        <h2>Inspecting types</h2>
        <pre class="vnt"><code>print(type(1))        # "int"
print(type("hi"))     # "string"
print(type([1, 2]))   # "int[]" or "any[]"
print(type(null))     # "null"
print(type({ a: 1 })) # "{a}" when untyped</code></pre>
""",
)

PAGES["guide/objects.html"] = (
    "Objects, interfaces & blueprints",
    "Object literals, interfaces, and blueprint (class) declarations.",
    """
        <h1>Objects, interfaces &amp; blueprints</h1>
        <p class="lead">Objects are maps of named fields. Interfaces describe required shapes; <code>blueprint</code> declares classes with fields, methods, and <code>this</code>.</p>

        <h2>Object literals</h2>
        <pre class="vnt"><code>var o = {
  name: "Vanta",
  count: 3,
}

print(o.name)
o.count += 1</code></pre>
        <p>Keys are identifiers. Trailing commas are allowed. Untyped objects are free-form: any field can be added later.</p>

        <h2>Interfaces</h2>
        <pre class="vnt"><code>interface Point {
  x: int
  y: int
}

var p: Point = {
  x: 1,
  y: 2
}

p.x = 10</code></pre>
        <p>Fields are newline-separated; a trailing <code>;</code> after each field is optional. Every declared field must be present and match its type. Sealed interfaces (no <code>free</code>) reject unknown fields on create and on assignment.</p>

        <h2>Free interfaces</h2>
        <pre class="vnt"><code>interface free Test {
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
print(x.h)</code></pre>
        <p><code>any</code> accepts any value. Extra fields on a free interface are unrestricted. Declared field writes are still type-checked.</p>

        <h2>Errors</h2>
        <ul>
          <li>Missing required field → runtime error</li>
          <li>Wrong field type → runtime error</li>
          <li>Sealed + extra field (create or <code>obj.extra = …</code>) → runtime error</li>
        </ul>
        <div class="note">Export with <code>export interface</code> and import with <code>import i:Name from "…"</code>. See <code>examples/objects.vnt</code> and <code>examples/types_import_demo.vnt</code>.</div>

        <h2>Blueprints</h2>
        <p>A <code>blueprint</code> is a class. Fields and methods require <code>public</code> or <code>private</code>. Methods take an explicit first parameter named <code>this</code>. Call <code>Name(args…)</code> to construct; that runs <code>constructor</code>.</p>
        <pre class="vnt"><code>blueprint ParentCounter {
  private var value: int = 0

  public func constructor(this, start: int) {
    this.value = start
  }

  public func get(this) -> int {
    return this.value
  }
}

# Parent:* lets the child use the parent's private members
blueprint Counter(ParentCounter:*) {
  public func constructor(this, start: int) {
    super(this, start)
  }

  public func inc(this) {
    this.value += 1
  }
}

var c: ParentCounter = Counter(10)
c.inc()
print(c.get())   # 11
print(type(c))   # Counter</code></pre>
        <ul>
          <li>Single inheritance: <code>blueprint Child(Parent)</code> or <code>blueprint Child(Parent:*)</code></li>
          <li><code>:*</code> opens the parent’s private members to the child; without it, parent privates stay hidden</li>
          <li><code>super(this, …)</code> calls the parent constructor; <code>super.method(this, …)</code> calls the parent method</li>
          <li>Field defaults run ancestor → child before <code>constructor</code></li>
          <li>Call sites omit <code>this</code>: <code>c.inc()</code>, not <code>c.inc(c)</code></li>
          <li>Blueprints are file-local (not importable/exportable yet)</li>
        </ul>

        <h2>Data blueprints</h2>
        <p>Compact field-only blueprints with an auto-generated constructor. No method body. Trailing <code>*</code> on a type makes the field public; <code>name?</code> makes the constructor parameter optional (omitted → <code>null</code>). Optional fields must come after required ones. Inherit only from other data blueprints with <code>[Parent]</code> / <code>[Parent:*]</code>. A normal <code>blueprint</code> may inherit a data blueprint.</p>
        <pre class="vnt"><code>data blueprint Point(x: int*, y: int*)

data blueprint NamedPoint(z: int*, label?: string*)[Point:*]

var p = NamedPoint(1, 2, 3, "hi")
print(p.x)
var q = NamedPoint(10, 20, 30)
print(q.label)   # null</code></pre>
        <div class="note">See <code>examples/blueprint_demo.vnt</code> and <code>examples/data_blueprint_demo.vnt</code>.</div>

        <h2>Enums</h2>
        <p>String-backed enums. Bare members default to the member name as a string. Explicit values may be string, number, bool, or <code>null</code> literals. Access with <code>Color.Red</code>; use the enum name as a type annotation.</p>
        <pre class="vnt"><code>enum Color = {
  Red = "Red",
  Blue,
  Green,
}

var c: Color = Color.Blue
print(c)            # Blue
print(c == "Blue")  # True

match c {
  case Color.Red { print("red") }
  case Color.Blue { print("blue") }
  default { print("other") }
}</code></pre>
        <ul>
          <li>Members are immutable (<code>Color.Red = …</code> errors)</li>
          <li>Only declared member values satisfy a <code>Color</code> annotation</li>
          <li>Enum types are file-local; the enum object exports/imports like a normal value</li>
        </ul>
        <div class="note">See <code>examples/enum_demo.vnt</code>.</div>
""",
)

PAGES["guide/operators.html"] = (
    "Operators",
    "Arithmetic, comparison, logical operators, and precedence in VantaScript.",
    """
        <h1>Operators</h1>
        <p class="lead">Arithmetic and comparisons work on ints and floats; <code>+</code> also concatenates strings. Logical <code>and</code> / <code>or</code> / <code>not</code> (and <code>&amp;&amp;</code> / <code>||</code> / <code>!</code>) require boolean operands.</p>

        <h2>Arithmetic</h2>
        <pre class="vnt"><code>2 + 3      # add (also string concat)
5 - 2      # subtract
3 * 4      # multiply
7 / 2      # divide (int truncate toward zero)
7 // 2     # floor divide (ints only)
7 % 2      # modulo (ints only)
2 ** 8     # power
1.5 + 2    # mixed → float
2 ** 0.5   # float power
-n         # unary negation</code></pre>
        <p><code>"hi" + "!"</code> concatenates. Mixed int/float arithmetic promotes to float. <code>//</code> and <code>%</code> require ints. Division or modulo by zero is a runtime error.</p>

        <h2>Comparisons</h2>
        <pre class="vnt"><code>1 == 1
1 != 2
3 &gt; 2
2 &lt; 3
3 &gt;= 3
2 &lt;= 3
1 == 1.0</code></pre>
        <p><code>==</code> / <code>!=</code> compare structurally (ints and floats may compare across kinds). Ordered compares (<code>&lt;</code> <code>&gt;</code> <code>&lt;=</code> <code>&gt;=</code>) require numeric operands.</p>

        <h2>Logical</h2>
        <pre class="vnt"><code>if x and y { }     # also: x &amp;&amp; y
if x or y { }      # also: x || y
if not x { }       # also: !x</code></pre>
        <p>Operands must be booleans (same rule as <code>if</code> / <code>while</code>). <code>and</code> / <code>or</code> short-circuit.</p>

        <h2>Ternary</h2>
        <pre class="vnt"><code>var text = (age &lt; 18) ? "Minor" : "Adult"
var text = age &lt; 18 ? "Minor" : age &lt; 65 ? "Adult" : "Senior"</code></pre>
        <p>Condition must be a boolean. Only the taken branch is evaluated. Right-associative, so nested <code>else</code> chains work without extra parentheses.</p>

        <h2>Precedence</h2>
        <p>From high to low:</p>
        <ol>
          <li>Primary: index <code>[]</code>, call <code>()</code>, member <code>.</code></li>
          <li>Unary <code>-</code> / <code>not</code> / <code>!</code></li>
          <li><code>**</code> (right-associative)</li>
          <li><code>*</code> <code>/</code> <code>//</code> <code>%</code></li>
          <li><code>+</code> <code>-</code></li>
          <li>Comparisons</li>
          <li><code>and</code> / <code>&amp;&amp;</code></li>
          <li><code>or</code> / <code>||</code></li>
          <li>Ternary <code>? :</code> (right-associative)</li>
        </ol>
""",
)

PAGES["guide/control-flow.html"] = (
    "Control flow",
    "If/elif/else, match/case, try/catch/throw, for and while loops, break and continue.",
    """
        <h1>Control flow</h1>
        <p class="lead">Conditions must be booleans — there is no truthiness coercion. Loop with <code>for</code> or <code>while</code>; branch with <code>if</code> or <code>match</code>; handle runtime errors with <code>try</code> / <code>catch</code> / <code>throw</code>; exit early with <code>break</code> / <code>continue</code>.</p>

        <h2>If / elif / else</h2>
        <p>Conditions evaluate to <code>bool</code> — parentheses are optional (same as <code>while</code>).</p>
        <pre class="vnt"><code>if ready {
  print("ready")
} elif fallback {
  print("fallback")
} else {
  print("neither")
}</code></pre>

        <h2>Match / case</h2>
        <p>Match one or more values. Without <code>first</code>, every matching <code>case</code> body runs in order; <code>default</code> runs only when none matched. With <code>match first</code>, stop after the first hit. <code>return</code> / <code>break</code> / <code>continue</code> in a body also stop further arms.</p>
        <pre class="vnt"><code>match value {
  case value1 { print("one") }
  case value2 { print("two") }
  default { print("other") }
}

match first a, b {
  case (1, 2) { print("exact") }
  case (1, 2)? { print("soft: at least one positional hit") }
  case (1, ?) { print("wildcard") }
  case (?x, 1) { print(x) }   # capture with ?name
  case sum(10) { print("sum") }
  case multiply(10) { print("product") }
  default { }
}</code></pre>
        <ul>
          <li>Tuple patterns must match the number of scrutinees; <code>sum</code> / <code>multiply</code> apply to all values (ints/floats only, else the arm misses).</li>
          <li>Bare names and expressions are equality checks; <code>?</code> is a wildcard; <code>?name</code> binds the scrutinee for that arm.</li>
        </ul>
        <p>Enums work naturally with <code>match</code> via equality:</p>
        <pre class="vnt"><code>enum Color = { Red, Blue }
match Color.Blue {
  case Color.Red { print("red") }
  case Color.Blue { print("blue") }
  default { }
}</code></pre>
        <div class="note">See <code>examples/match_demo.vnt</code> and <code>examples/enum_demo.vnt</code>.</div>

        <h2>For</h2>
        <p>Iterate arrays or tuples (not strings directly — use indexing or convert first):</p>
        <pre class="vnt"><code>var list: int[] = [1, 2, 3]

for index, item in list {
  print(index, item)
}

for item in list {
  print(item)
}</code></pre>
        <p>Use <code>range</code> to build integer sequences:</p>
        <pre class="vnt"><code>for i in range(3) {
  print(i)   # 0, 1, 2
}</code></pre>

        <h2>While</h2>
        <p>Optional <code>iterate</code> binds a counter starting at <code>0</code>:</p>
        <pre class="vnt"><code>var x: bool = True

while x {
  print("once")
  x = False
}

while x iterate i {
  print(i)
  x = False
}</code></pre>

        <h2>Try / catch / throw</h2>
        <p>Catch runtime errors from the <code>try</code> body. <code>catch</code> is optional — without it, the error is ignored and execution continues. Bind the error with <code>catch(name)</code>, or use bare <code>catch</code> when you do not need the value. Raise your own errors with <code>throw</code>.</p>
        <pre class="vnt"><code>try {
  print(missing)
} catch(error) {
  print(error.message)
  print(error.code)   # "Error" for built-in failures
}

try {
  throw "boom"
} catch(error) {
  print(error.message)
}

try {
  throw { message: "nope", code: "Custom" }
} catch(error) {
  print(error.code)
}

try {
  print(missing)
} catch {
  print("failed")
}

try {
  print(missing)
}
print("still running")</code></pre>
        <ul>
          <li>The bound error is an object with <code>message</code> and <code>code</code>. Built-in failures use <code>code: "Error"</code>.</li>
          <li><code>throw</code> takes an expression: a string becomes the message; an object may supply <code>message</code> and/or <code>code</code>; other values are stringified as the message.</li>
          <li>The catch binding does not leak past the catch body.</li>
          <li><code>break</code> / <code>continue</code> / <code>return</code> inside <code>try</code> are not errors and are not caught.</li>
          <li>Errors raised inside a catch body propagate outward (a nested <code>try</code> can catch them).</li>
          <li>Lex and parse errors happen before run time and cannot be caught.</li>
        </ul>
        <div class="note">See <code>examples/try_demo.vnt</code>.</div>

        <h2>Break / continue</h2>
        <pre class="vnt"><code>for i, item in list {
  if item == 2 { continue }
  if item == 4 { break }
  print(item)
}</code></pre>
        <p><code>break</code>, <code>continue</code>, and <code>return</code> outside a valid context are runtime errors.</p>
""",
)

PAGES["guide/functions.html"] = (
    "Functions",
    "Define functions with typed, optional, and variadic parameters.",
    """
        <h1>Functions</h1>
        <p class="lead">Functions are named with <code>func</code>. They are not first-class values — call them by name (or as a module field).</p>

        <h2>Basics</h2>
        <pre class="vnt"><code>func test() {
  print("hi")
}

test()</code></pre>

        <h2>Parameters</h2>
        <p>Parameters may be typed, optional (<code>?</code>), or variadic (<code>*</code>):</p>
        <pre class="vnt"><code>func greet(name: string, title?: string) -&gt; string {
  if title == null {
    return name
  }
  return title
}

func show(args*) {
  print(args[0])
}</code></pre>
        <ul>
          <li>Missing optional args become <code>null</code>.</li>
          <li>Variadic args are collected into an array.</li>
          <li>Return types use <code>-&gt; type</code> and are checked at runtime.</li>
        </ul>

        <h2>Return</h2>
        <pre class="vnt"><code>func greet(name) {
  if name == "" {
    return "anonymous"
  }
  return name
}</code></pre>
        <p><code>return</code> with no value yields <code>null</code>. Top-level <code>return</code> is an error.</p>

        <h2>Closures</h2>
        <p>Lambdas and nested <code>func</code>s capture enclosing locals by shared binding. Mutations inside the closure are visible to other closures from the same scope, and after the outer function returns:</p>
        <pre class="vnt"><code>func make_counter() {
  var n = 0
  return () =&gt; {
    n += 1
    return n
  }
}

var c = make_counter()
print(c())   # 1
print(c())   # 2

func make_adder(n) {
  return (x) =&gt; x + n
}
print(make_adder(5)(3))   # 8</code></pre>
        <p>Globals are not captured; they are looked up normally. See <code>examples/closures_demo.vnt</code>.</p>

        <h2>Async / await</h2>
        <p>Mark functions with <code>async</code>. Calling an async function returns a <code>promise</code>. Use <code>await</code> (top-level or inside <code>async</code>) to unwrap. Concurrent I/O uses <code>fetch.*_async</code> / <code>time.sleep_async</code> plus <code>all</code> / <code>race</code>:</p>
        <pre class="vnt"><code>async func fetch_many(urls) {
  var ps = urls.map((u) =&gt; fetch.get_async(u))
  return await all(ps)
}

var results = await fetch_many(["https://a", "https://b"])</code></pre>
        <p>Sync <code>fetch.get</code> / <code>time.sleep</code> stay blocking. See <code>examples/async_fetch_demo.vnt</code>.</p>
        <p>While <code>await</code> waits, the runtime pumps open GUI windows and lets <code>rest.listen</code> accept more requests. Prefer <code>await time.sleep_async</code> / <code>fetch.*_async</code> in REST handlers, and <code>gui.sleep</code> / <code>gui.wait</code> (or async sleep) in game loops so one slow operation does not freeze the server or window. See <code>examples/rest_async_demo.vnt</code>.</p>

        <h2>Builtins</h2>
        <p>You cannot redefine or import under the names <code>print</code>, <code>range</code>, <code>len</code>, <code>str</code>, <code>int</code>, <code>float</code>, <code>type</code>, <code>read</code>, <code>input</code>, <code>all</code>, or <code>race</code>. See <a href="../builtins.html">Builtins</a>.</p>
""",
)

PAGES["guide/modules.html"] = (
    "Modules",
    "Import and export VantaScript modules across .vnt files.",
    """
        <h1>Modules</h1>
        <p class="lead">Names are private unless exported. Imports always use <code>as</code> to bind a local alias.</p>

        <h2>Export</h2>
        <pre class="vnt"><code>export *              # every top-level func, global var, interface, and type alias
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
export helper         # export after defining</code></pre>
        <p><code>export *</code> / <code>export *:func</code> / <code>export *:var</code> / <code>export *:interface</code> / <code>export *:type</code> are whole-file markers — position in the file does not matter. Only one star-export form is allowed per file.</p>

        <h2>Import</h2>
        <pre class="vnt"><code>import add from "math_lib" as sum
print(sum(1, 2))

import * from "math_lib" as math
print(math.PI)
print(math.add(2, 3))

# no `as` → whole module under that name (stdlib-friendly)
import random from "random"
print(random.int(1, 10))

# type-level imports
import i:Point from "geo"
import t:Id from "geo" as Ident
var p: Point = { x: 1, y: 2 }
var id: Ident = "ada"</code></pre>
        <ul>
          <li>Paths are resolved relative to the importing file; if missing, known stdlib names (e.g. <code>random</code>, <code>math</code>, <code>time</code>) are used.</li>
          <li>Omit <code>.vnt</code> and it is appended automatically for file modules.</li>
          <li><code>import name from "path" as alias</code> binds a function or var export.</li>
          <li><code>import name from "path"</code> (no <code>as</code>) binds the whole module as <code>name</code>.</li>
          <li><code>import * from "path" as alias</code> also binds a module (alias required).</li>
          <li><code>import i:Name from "path"</code> imports an exported interface; <code>import t:Name from "path"</code> imports an exported type alias. Optional <code>as</code> renames the local binding.</li>
          <li>Circular imports are detected and rejected.</li>
        </ul>
        <div class="note">See <code>examples/math_demo.vnt</code>, <code>examples/time_demo.vnt</code>, <code>examples/types_import_demo.vnt</code>, and the <a href="../builtins.html">Builtins</a> docs.</div>
""",
)

PAGES["builtins.html"] = (
    "Builtins",
    "Reference for print, range, len, str, int, float, type, read, input, string methods, and the random / math / time stdlibs.",
    """
        <h1>Builtins</h1>
        <p class="lead">Global builtins are always available and cannot be redefined. Signature catalog: <code>stdlib/builtins.vnt</code>. String and array methods are intrinsic on those values (see <a href="guide/types-and-values.html">Types &amp; values</a>).</p>

        <table>
          <thead><tr><th>Builtin</th><th>Signature</th><th>Behavior</th></tr></thead>
          <tbody>
            <tr>
              <td><code>print</code></td>
              <td><code>print(args*)</code></td>
              <td>Space-join values, print a newline; returns <code>null</code>.</td>
            </tr>
            <tr>
              <td><code>range</code></td>
              <td><code>range(n)</code> / <code>range(start, end)</code></td>
              <td><code>range(3)</code> → <code>[0, 1, 2]</code>; <code>range(2, 5)</code> → <code>[2, 3, 4]</code>.</td>
            </tr>
            <tr>
              <td><code>len</code></td>
              <td><code>len(value) -&gt; int</code></td>
              <td>Length of an array or tuple, or character count of a string.</td>
            </tr>
            <tr>
              <td><code>str</code></td>
              <td><code>str(value) -&gt; string</code></td>
              <td>Display string (<code>True</code>/<code>False</code>, arrays, tuples, …).</td>
            </tr>
            <tr>
              <td><code>int</code></td>
              <td><code>int(value) -&gt; int</code></td>
              <td>Int passthrough; truncates floats; <code>True</code>→1 / <code>False</code>→0; parse a string.</td>
            </tr>
            <tr>
              <td><code>float</code></td>
              <td><code>float(value) -&gt; float</code></td>
              <td>Float passthrough; coerce int/bool; parse a numeric string.</td>
            </tr>
            <tr>
              <td><code>type</code></td>
              <td><code>type(value) -&gt; string</code></td>
              <td>Type name such as <code>"int"</code>, <code>"float"</code>, <code>"string"</code>, <code>"int[]"</code>, <code>"module"</code>.</td>
            </tr>
            <tr>
              <td><code>read</code></td>
              <td><code>read(path) -&gt; string</code></td>
              <td>Read a file as text. Paths are relative to the current <code>.vnt</code> file.</td>
            </tr>
            <tr>
              <td><code>input</code></td>
              <td><code>input()</code> / <code>input(prompt)</code></td>
              <td>Write an optional string prompt (no newline), read one line from stdin, return it without the trailing newline.</td>
            </tr>
            <tr>
              <td><code>all</code></td>
              <td><code>all(promises) -&gt; any[]</code></td>
              <td>Await every item (promises or plain values) and return the results in order.</td>
            </tr>
            <tr>
              <td><code>race</code></td>
              <td><code>race(promises) -&gt; any</code></td>
              <td>Return the first settled promise result (or the first plain value).</td>
            </tr>
          </tbody>
        </table>

        <h2>Examples</h2>
        <pre class="vnt"><code>print("hi", 1)
print(range(3))
print(len([1, 2]), len("hi"))
print(str(42))
print(int("7"), int(3.9), int(True))
print(float(3), float("2.5"))
print(type(1.5))
var age: string = input("What is your age? ")
print(age)</code></pre>

        <h2>Signature declarations</h2>
        <p>For docs and editors you can write signature-only lines (no body). The runtime ignores them as definitions:</p>
        <pre class="vnt"><code>builtin range(n: int) -&gt; int[]
builtin len(value) -&gt; int
builtin float(value) -&gt; float</code></pre>

        <h2>Random stdlib</h2>
        <p>Native module — no local file needed. Catalog: <code>stdlib/random.vnt</code>.</p>
        <pre class="vnt"><code>import random from "random"

random.seed(42)
print(random.int(1, 10))    # inclusive
print(random.int(5))        # [0, 5)
print(random.bool())
print(random.choice([1, 2, 3]))
print(random.pick([1, 2, 3]))
print(random.shuffle([1, 2, 3]))
print(random.sample([1, 2, 3, 4], 2))
print(random.bytes(4))
print(random.index(10))
print(random.chance(50))
print(random.sign())
print(random.fill(5, 0, 9))</code></pre>

        <h2>Math stdlib</h2>
        <p>Native module — no local file needed. Catalog: <code>stdlib/math.vnt</code>.</p>
        <pre class="vnt"><code>import math from "math"

print(math.PI, math.E, math.TAU, math.PHI)
print(math.sin(math.PI / 2))
print(math.sqrt(2), math.SQRT2)
print(math.pow(2, 10))
print(math.gcd(48, 18))
print(math.factorial(6))
print(math.clamp(15, 0, 10))
print(math.isnan(math.NAN), math.isinf(math.INF))</code></pre>
        <p>Constants: <code>PI</code>/<code>pi</code>, <code>E</code>/<code>e</code>, <code>TAU</code>/<code>tau</code>, <code>INF</code>/<code>inf</code>, <code>NAN</code>/<code>nan</code>, <code>PHI</code>/<code>phi</code>, <code>SQRT2</code>, <code>SQRT1_2</code>, <code>LN2</code>, <code>LN10</code>, <code>LOG2E</code>, <code>LOG10E</code>, <code>FRAC_PI_2</code>, <code>FRAC_PI_3</code>, <code>FRAC_PI_4</code>, <code>FRAC_1_PI</code>. Functions cover trig, logs, roots, rounding, classification, and integer helpers (<code>gcd</code>, <code>lcm</code>, <code>factorial</code>, <code>isqrt</code>, <code>comb</code>, <code>perm</code>).</p>

        <h2>Time stdlib</h2>
        <p>Native module — local wall clock and date parts (no timezones). Catalog: <code>stdlib/time.vnt</code>.</p>
        <pre class="vnt"><code>import time from "time"

print(time.now())
print(time.format())
print(time.year(), time.month(), time.day())
time.sleep(0.1)
print(time.monotonic())
var parts = time.local()
print(parts.hour, parts.minute)</code></pre>
        <p>Also: <code>time.time</code> (alias of <code>now</code>), <code>perf_counter</code> (alias of <code>monotonic</code>), <code>format</code>/<code>parse</code>, and part helpers <code>hour</code>/<code>minute</code>/<code>second</code>/<code>weekday</code>/<code>yday</code>.</p>
""",
)

PAGES["examples.html"] = (
    "Examples",
    "Sample VantaScript programs from the examples/ folder.",
    """
        <h1>Examples</h1>
        <p class="lead">Runnable samples live in <code>examples/</code>. Run any of them with <code>./vnt examples/&lt;file&gt;.vnt</code>.</p>

        <h2>hello.vnt</h2>
        <pre class="vnt"><code>print("Hello, World!")</code></pre>

        <h2>app.vnt</h2>
        <p>Entry-point guard with <code>__name__</code>.</p>
        <pre class="vnt"><code>func main() {
  print("hello from main")
}

if __name__ == "__main__":
  main()</code></pre>

        <h2>match_demo.vnt</h2>
        <p>Exact / soft tuples, wildcards, captures, <code>sum</code> / <code>multiply</code>, and <code>match first</code>.</p>
        <pre class="vnt"><code>match x, y {
  case (1, 2) { print("exact") }
  case (1, 2)? { print("soft") }
  case (?a, 2) { print(a) }
  case sum(3) { print("sum") }
  default { print("other") }
}</code></pre>

        <h2>enum_demo.vnt</h2>
        <p>String-backed enums, type annotations, and <code>match</code>.</p>
        <pre class="vnt"><code>enum Color = {
  Red = "Red",
  Blue,
  Green,
}

var favorite: Color = Color.Blue
print(favorite)
match favorite {
  case Color.Blue { print("blue") }
  default { print("other") }
}</code></pre>

        <h2>try_demo.vnt</h2>
        <p>Optional <code>catch</code>, bare <code>catch</code>, <code>catch(error)</code>, and <code>throw</code>.</p>
        <pre class="vnt"><code>try {
  throw "boom"
} catch(error) {
  print(error.message)
  print(error.code)
}

try {
  throw { message: "nope", code: "Custom" }
} catch(error) {
  print(error.code)
}</code></pre>

        <h2>math_lib.vnt</h2>
        <pre class="vnt"><code>export func add(a, b) {
  return a + b
}

export var PI: int = 3</code></pre>

        <h2>import_demo.vnt</h2>
        <pre class="vnt"><code>import add from "math_lib" as sum
import * from "math_lib" as math

print(sum(1, 2))
print(math.PI)
print(math.add(2, 3))</code></pre>

        <h2>objects.vnt</h2>
        <pre class="vnt"><code>interface free Test {
  x: string
  y: int[]
  t: any
}

var x: Test = {
  x: "test",
  y: [1, 2, 3],
  t: 10
}

x.h = 10
print(x.h)</code></pre>

        <h2>blueprint_demo.vnt</h2>
        <pre class="vnt"><code>blueprint ParentCounter {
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
print(c.get())</code></pre>

        <h2>data_blueprint_demo.vnt</h2>
        <pre class="vnt"><code>data blueprint Point(x: int*, y: int*)
data blueprint NamedPoint(z: int*, label?: string*)[Point:*]

var p = NamedPoint(1, 2, 3, "hi")
print(p.x)</code></pre>

        <h2>random_demo.vnt</h2>
        <pre class="vnt"><code>import random from "random"
random.seed(42)
print(random.int(1, 10))
print(random.choice(["a", "b", "c"]))</code></pre>

        <h2>math_demo.vnt</h2>
        <pre class="vnt"><code>import math from "math"
print(math.PI)
print(math.sin(math.PI / 2))
print(math.sqrt(2))
print(math.gcd(48, 18))</code></pre>

        <h2>time_demo.vnt</h2>
        <pre class="vnt"><code>import time from "time"
print(time.format())
print(time.year(), time.month(), time.day())
time.sleep(0.05)
print(time.monotonic())</code></pre>
""",
)


def main():
    landing()
    for path, (title, desc, body) in PAGES.items():
        page(path, title, body, desc)


if __name__ == "__main__":
    main()
