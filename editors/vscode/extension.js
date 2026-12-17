const vscode = require("vscode");
const path = require("path");
const fs = require("fs");
const { spawn } = require("child_process");

/** @type {{ math: any, random: any } | null} */
let catalog = null;

/** @type {vscode.DiagnosticCollection | null} */
let diagnosticCollection = null;

/** @type {Map<string, NodeJS.Timeout>} */
const debounceTimers = new Map();

/** @type {string | null} */
let resolvedVantacPath = null;

/** @type {import("child_process").ChildProcess | null} */
let hoverChild = null;

const DEBOUNCE_MS = 400;

function loadCatalog() {
  if (catalog) return catalog;
  const file = path.join(__dirname, "stdlib-completions.json");
  catalog = JSON.parse(fs.readFileSync(file, "utf8"));
  return catalog;
}

/**
 * Map local aliases to stdlib module names from import statements.
 * Supports:
 *   import math from "math"
 *   import * from "math" as math
 * @param {vscode.TextDocument} document
 * @returns {Map<string, string>}
 */
function findStdlibAliases(document) {
  const aliases = new Map();
  const text = document.getText();

  // `import name from "math"` (no `as`) → whole module bound as `name`
  const whole =
    /\bimport\s+([A-Za-z_][\w]*)\s+from\s+["'](math|random|time|json|fetch|test|gui|game|chess|graph|rest|sqlite|fs|stats|os|path|regex|csv)(?:\.vnt)?["'](?!\s+as\b)/g;
  // `import * from "math" as alias`
  const star =
    /\bimport\s+\*\s+from\s+["'](math|random|time|json|fetch|test|gui|game|chess|graph|rest|sqlite|fs|stats|os|path|regex|csv)(?:\.vnt)?["']\s+as\s+([A-Za-z_][\w]*)/g;

  let m;
  while ((m = whole.exec(text)) !== null) {
    aliases.set(m[1], m[2]);
  }
  while ((m = star.exec(text)) !== null) {
    aliases.set(m[2], m[1]);
  }

  // Fallback: common names even without a visible import (helps mid-edit)
  if (!aliases.has("math")) aliases.set("math", "math");
  if (!aliases.has("random")) aliases.set("random", "random");
  if (!aliases.has("time")) aliases.set("time", "time");
  if (!aliases.has("json")) aliases.set("json", "json");
  if (!aliases.has("fetch")) aliases.set("fetch", "fetch");
  if (!aliases.has("test")) aliases.set("test", "test");
  if (!aliases.has("gui")) aliases.set("gui", "gui");
  if (!aliases.has("game")) aliases.set("game", "game");
  if (!aliases.has("chess")) aliases.set("chess", "chess");
  if (!aliases.has("graph")) aliases.set("graph", "graph");
  if (!aliases.has("rest")) aliases.set("rest", "rest");
  if (!aliases.has("sqlite")) aliases.set("sqlite", "sqlite");
  if (!aliases.has("fs")) aliases.set("fs", "fs");
  if (!aliases.has("stats")) aliases.set("stats", "stats");
  if (!aliases.has("os")) aliases.set("os", "os");
  if (!aliases.has("path")) aliases.set("path", "path");
  if (!aliases.has("regex")) aliases.set("regex", "regex");
  if (!aliases.has("csv")) aliases.set("csv", "csv");
  if (!aliases.has("base64")) aliases.set("base64", "base64");
  if (!aliases.has("hash")) aliases.set("hash", "hash");
  if (!aliases.has("uuid")) aliases.set("uuid", "uuid");
  if (!aliases.has("color")) aliases.set("color", "color");
  if (!aliases.has("crypto")) aliases.set("crypto", "crypto");
  if (!aliases.has("compress")) aliases.set("compress", "compress");
  if (!aliases.has("image")) aliases.set("image", "image");
  if (!aliases.has("audio")) aliases.set("audio", "audio");

  return aliases;
}

/**
 * @param {string} moduleName
 * @returns {vscode.CompletionItem[]}
 */
function completionsForModule(moduleName) {
  const data = loadCatalog()[moduleName];
  if (!data) return [];

  /** @type {vscode.CompletionItem[]} */
  const items = [];

  for (const c of data.constants || []) {
    const item = new vscode.CompletionItem(
      c.label,
      vscode.CompletionItemKind.Constant
    );
    item.detail = `${moduleName}.${c.label}: ${c.detail}`;
    item.documentation = new vscode.MarkdownString(c.doc || "");
    item.insertText = c.label;
    item.filterText = c.label;
    item.sortText = `0_${c.label}`;
    item.commitCharacters = ["(", ")"];
    items.push(item);
  }

  for (const f of data.functions || []) {
    const item = new vscode.CompletionItem(
      f.label,
      vscode.CompletionItemKind.Method
    );
    item.detail = `${moduleName}.${f.label}${f.detail ? " " + f.detail : ""}`;
    item.documentation = new vscode.MarkdownString(f.doc || "");
    item.insertText = new vscode.SnippetString(f.insert || `${f.label}($0)`);
    item.filterText = f.label;
    item.sortText = `1_${f.label}`;
    items.push(item);
  }

  return items;
}

/**
 * @param {vscode.TextDocument} document
 * @param {vscode.Position} position
 * @returns {string | null}
 */
function memberReceiver(document, position) {
  const line = document.lineAt(position.line).text.slice(0, position.character);
  const match = line.match(/([A-Za-z_][\w]*)\.\w*$/);
  return match ? match[1] : null;
}

/**
 * @returns {string | null}
 */
function findVantacBinary() {
  if (resolvedVantacPath && fs.existsSync(resolvedVantacPath)) {
    return resolvedVantacPath;
  }

  const config = vscode.workspace.getConfiguration("vantascript");
  const configured = (config.get("vantacPath") || "vantac").trim();

  const candidates = [];
  if (configured && configured !== "vantac") {
    candidates.push(configured);
  }

  const folders = vscode.workspace.workspaceFolders || [];
  for (const folder of folders) {
    const root = folder.uri.fsPath;
    candidates.push(
      path.join(root, "target", "debug", "vantac"),
      path.join(root, "target", "release", "vantac")
    );
  }

  candidates.push(configured || "vantac");

  for (const candidate of candidates) {
    if (candidate === "vantac" || candidate.includes(path.sep) || candidate.includes("/")) {
      if (candidate !== "vantac" && !fs.existsSync(candidate)) {
        continue;
      }
      if (candidate !== "vantac") {
        resolvedVantacPath = candidate;
        return candidate;
      }
    }
  }

  // Fall back to PATH lookup via spawning `vantac` directly.
  resolvedVantacPath = configured || "vantac";
  return resolvedVantacPath;
}

/**
 * Quote a path for the integrated terminal shell.
 * @param {string} value
 * @returns {string}
 */
function shellQuote(value) {
  return `"${String(value).replace(/"/g, '\\"')}"`;
}

/**
 * Run a .vnt file via `vantac` in the integrated terminal.
 * @param {vscode.Uri | undefined} uri
 */
async function runFile(uri) {
  const target = uri || vscode.window.activeTextEditor?.document.uri;
  if (!target) {
    vscode.window.showErrorMessage("VantaScript: no file to run.");
    return;
  }

  const doc = vscode.workspace.textDocuments.find(
    (d) => d.uri.toString() === target.toString()
  );
  if (doc && doc.isDirty) {
    await doc.save();
  }

  const binary = findVantacBinary();
  if (!binary) {
    vscode.window.showErrorMessage(
      "VantaScript: vantac binary not found. Set vantascript.vantacPath or build target/debug/vantac."
    );
    return;
  }

  const cmd = `${shellQuote(binary)} ${shellQuote(target.fsPath)}`;
  const folder = vscode.workspace.getWorkspaceFolder(target);
  const existing = vscode.window.terminals.find((t) => t.name === "VantaScript");
  const term =
    existing ||
    vscode.window.createTerminal({
      name: "VantaScript",
      cwd: folder?.uri.fsPath,
    });
  term.show(true);
  term.sendText(cmd);
}

/**
 * @param {vscode.TextDocument} document
 */
function scheduleDiagnostics(document) {
  if (document.languageId !== "vantascript") return;

  const key = document.uri.toString();
  const existing = debounceTimers.get(key);
  if (existing) clearTimeout(existing);

  const timer = setTimeout(() => {
    debounceTimers.delete(key);
    runDiagnostics(document);
  }, DEBOUNCE_MS);
  debounceTimers.set(key, timer);
}

/**
 * @param {vscode.TextDocument} document
 */
function runDiagnostics(document) {
  if (!diagnosticCollection) return;

  const config = vscode.workspace.getConfiguration("vantascript");
  if (config.get("diagnostics.enable") === false) {
    diagnosticCollection.delete(document.uri);
    return;
  }

  const binary = findVantacBinary();
  if (!binary) {
    diagnosticCollection.delete(document.uri);
    return;
  }

  const checkArgs = ["check", "--json"];
  if (document.uri.scheme === "file") {
    checkArgs.push("--from", document.uri.fsPath);
  }
  checkArgs.push("-");

  const child = spawn(binary, checkArgs, {
    stdio: ["pipe", "pipe", "pipe"],
  });

  let stdout = "";
  let stderr = "";

  child.stdout.on("data", (chunk) => {
    stdout += chunk.toString();
  });
  child.stderr.on("data", (chunk) => {
    stderr += chunk.toString();
  });

  child.on("error", (err) => {
    // Binary missing from PATH — clear squiggles rather than spam.
    console.warn("[vantascript] vantac not available:", err.message);
    diagnosticCollection.delete(document.uri);
  });

  child.on("close", () => {
    /** @type {vscode.Diagnostic[]} */
    let diagnostics = [];
    try {
      const parsed = JSON.parse(stdout || "[]");
      if (Array.isArray(parsed)) {
        diagnostics = parsed.map(diagFromJson).filter(Boolean);
      }
    } catch (err) {
      if (stderr.trim()) {
        console.warn("[vantascript] check failed:", stderr.trim());
      } else {
        console.warn("[vantascript] invalid check JSON:", err.message);
      }
    }
    diagnosticCollection.set(document.uri, diagnostics);
  });

  child.stdin.write(document.getText());
  child.stdin.end();
}

/**
 * @param {any} item
 * @returns {vscode.Diagnostic | null}
 */
function diagFromJson(item) {
  if (!item || typeof item.message !== "string") return null;

  const line = Math.max(0, (item.line || 1) - 1);
  const column = Math.max(0, (item.column || 1) - 1);
  const endLine = Math.max(line, (item.endLine || item.line || 1) - 1);
  const endColumn = Math.max(
    column + 1,
    (item.endColumn || (item.column || 1) + 1) - 1
  );

  const range = new vscode.Range(line, column, endLine, endColumn);
  const severity =
    item.severity === "error"
      ? vscode.DiagnosticSeverity.Error
      : vscode.DiagnosticSeverity.Warning;

  const diag = new vscode.Diagnostic(range, item.message, severity);
  diag.source = "vantascript";
  return diag;
}

/**
 * @param {vscode.TextDocument} document
 * @param {vscode.Position} position
 * @param {vscode.CancellationToken} token
 * @returns {Promise<vscode.Hover | undefined>}
 */
function provideHover(document, position, token) {
  const binary = findVantacBinary();
  if (!binary) return Promise.resolve(undefined);

  const wordRange = document.getWordRangeAtPosition(
    position,
    /[A-Za-z_][\w]*/
  );
  if (!wordRange) return Promise.resolve(undefined);

  // Cancel any in-flight hover query.
  if (hoverChild) {
    try {
      hoverChild.kill();
    } catch (_) {
      /* ignore */
    }
    hoverChild = null;
  }

  const line = position.line + 1;
  const column = position.character + 1;

  return new Promise((resolve) => {
    if (token.isCancellationRequested) {
      resolve(undefined);
      return;
    }

    const args = [
      "hover",
      "--line",
      String(line),
      "--column",
      String(column),
      "--json",
    ];
    // Pass the document path so relative imports resolve for type hover.
    if (document.uri.scheme === "file") {
      args.push("--from", document.uri.fsPath);
    }
    args.push("-");

    const child = spawn(binary, args, {
      stdio: ["pipe", "pipe", "pipe"],
    });
    hoverChild = child;

    let stdout = "";
    child.stdout.on("data", (chunk) => {
      stdout += chunk.toString();
    });

    const finish = (result) => {
      if (hoverChild === child) hoverChild = null;
      resolve(result);
    };

    child.on("error", () => finish(undefined));
    token.onCancellationRequested(() => {
      try {
        child.kill();
      } catch (_) {
        /* ignore */
      }
      finish(undefined);
    });

    child.on("close", () => {
      try {
        const parsed = JSON.parse(stdout || "{}");
        if (!parsed || typeof parsed.contents !== "string") {
          finish(undefined);
          return;
        }
        const md = new vscode.MarkdownString();
        md.appendCodeblock(parsed.contents, "vantascript");
        finish(new vscode.Hover(md, wordRange));
      } catch (_) {
        finish(undefined);
      }
    });

    child.stdin.write(document.getText());
    child.stdin.end();
  });
}

function activate(context) {
  const selector = { language: "vantascript", scheme: "*" };

  diagnosticCollection =
    vscode.languages.createDiagnosticCollection("vantascript");
  context.subscriptions.push(diagnosticCollection);

  const hoverProvider = vscode.languages.registerHoverProvider(selector, {
    provideHover,
  });

  const memberProvider = vscode.languages.registerCompletionItemProvider(
    selector,
    {
      provideCompletionItems(document, position) {
        try {
          const alias = memberReceiver(document, position);
          if (!alias) return undefined;

          const aliases = findStdlibAliases(document);
          const moduleName = aliases.get(alias);
          if (!moduleName) return undefined;

          return completionsForModule(moduleName);
        } catch (err) {
          console.error("[vantascript] completion error", err);
          return undefined;
        }
      },
    },
    ".",
    // also re-filter as the user types letters after the dot
    ..."abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_".split("")
  );

  const importProvider = vscode.languages.registerCompletionItemProvider(
    selector,
    {
      provideCompletionItems(document, position) {
        const line = document
          .lineAt(position.line)
          .text.slice(0, position.character);
        if (!/\bfrom\s+["'][^"']*$/.test(line)) {
          return undefined;
        }

        return ["math", "random", "time", "json", "fetch", "test", "gui", "game", "chess", "graph", "rest", "sqlite", "fs", "stats", "os", "path", "regex", "csv", "base64", "hash", "uuid", "color", "crypto", "compress", "image", "audio"].map((name) => {
          const item = new vscode.CompletionItem(
            name,
            vscode.CompletionItemKind.Module
          );
          item.detail = "native stdlib";
          const docs = {
            math: "Native math module — constants and numeric helpers",
            random: "Native random module — seeded RNG helpers",
            time: "Native time module — clock, sleep, local date parts",
            json: "Native json module — parse, stringify, and object helpers",
            fetch: "Native fetch module — HTTP/HTTPS requests",
            test: "Native test module — soft checks and hard asserts",
            gui: "Native gui module — immediate-mode window UI",
            game: "Native game module — timing, input edges, grid and 2D helpers",
            chess: "Native chess module — rules engine for hotseat play",
            graph: "Native graph module — matplotlib-style plotting",
            rest: "Native rest module — Express-style HTTP server",
            sqlite: "Native sqlite module — SQLite database access",
            fs: "Native fs module — create, read, update, delete, list files and folders",
            stats: "Native stats module — descriptive stats, distributions, and hypothesis tests",
            os: "Native os module — cwd, env, args, exit, platform helpers",
            path: "Native path module — join, basename, dirname, normalize, abs",
            regex: "Native regex module — test, find, findall, replace, split",
            csv: "Native csv module — parse, stringify, and validate CSV text",
            base64: "Native base64 module — encode and decode (standard + URL-safe)",
            hash: "Native hash module — sha256, md5, and file checksums",
            uuid: "Native uuid module — v4 generation, nil, and validation",
            color: "Native color module — pack/unpack 0xRRGGBB for gui",
            crypto: "Native crypto module — AES-GCM, HMAC-SHA256, and CSPRNG",
            compress: "Native compress module — gzip and zlib text compression",
            image: "Native image module — load/save RGB images, pixels, transforms, gui draw",
            audio: "Native audio module — play files and generate sine tones",
          };
          item.documentation = new vscode.MarkdownString(docs[name]);
          item.insertText = name;
          return item;
        });
      },
    },
    '"',
    "'"
  );

  context.subscriptions.push(
    hoverProvider,
    memberProvider,
    importProvider,
    vscode.commands.registerCommand("vantascript.runFile", runFile),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.languageId === "vantascript") scheduleDiagnostics(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((e) => {
      if (e.document.languageId === "vantascript") {
        scheduleDiagnostics(e.document);
      }
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (doc.languageId === "vantascript") runDiagnostics(doc);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      diagnosticCollection.delete(doc.uri);
      const key = doc.uri.toString();
      const timer = debounceTimers.get(key);
      if (timer) {
        clearTimeout(timer);
        debounceTimers.delete(key);
      }
    }),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (
        e.affectsConfiguration("vantascript.diagnostics.enable") ||
        e.affectsConfiguration("vantascript.vantacPath")
      ) {
        resolvedVantacPath = null;
        for (const doc of vscode.workspace.textDocuments) {
          if (doc.languageId === "vantascript") scheduleDiagnostics(doc);
        }
      }
    })
  );

  for (const doc of vscode.workspace.textDocuments) {
    if (doc.languageId === "vantascript") scheduleDiagnostics(doc);
  }
}

function deactivate() {
  for (const timer of debounceTimers.values()) clearTimeout(timer);
  debounceTimers.clear();
}

module.exports = { activate, deactivate };
