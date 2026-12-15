const vscode = require("vscode");
const path = require("path");
const fs = require("fs");

/** @type {{ math: any, random: any } | null} */
let catalog = null;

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
    /\bimport\s+([A-Za-z_][\w]*)\s+from\s+["'](math|random|time|json|fetch|test|gui|chess|graph|rest|sqlite|fs|stats)(?:\.vnt)?["'](?!\s+as\b)/g;
  // `import * from "math" as alias`
  const star =
    /\bimport\s+\*\s+from\s+["'](math|random|time|json|fetch|test|gui|chess|graph|rest|sqlite|fs|stats)(?:\.vnt)?["']\s+as\s+([A-Za-z_][\w]*)/g;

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
  if (!aliases.has("chess")) aliases.set("chess", "chess");
  if (!aliases.has("graph")) aliases.set("graph", "graph");
  if (!aliases.has("rest")) aliases.set("rest", "rest");
  if (!aliases.has("sqlite")) aliases.set("sqlite", "sqlite");
  if (!aliases.has("fs")) aliases.set("fs", "fs");
  if (!aliases.has("stats")) aliases.set("stats", "stats");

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

function activate(context) {
  const selector = { language: "vantascript", scheme: "*" };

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

        return ["math", "random", "time", "json", "fetch", "test", "gui", "chess", "graph", "rest", "sqlite", "fs", "stats"].map((name) => {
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
            chess: "Native chess module — rules engine for hotseat play",
            graph: "Native graph module — matplotlib-style plotting",
            rest: "Native rest module — Express-style HTTP server",
            sqlite: "Native sqlite module — SQLite database access",
            fs: "Native fs module — create, read, update, delete, list files and folders",
            stats: "Native stats module — descriptive stats, distributions, and hypothesis tests",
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

  context.subscriptions.push(memberProvider, importProvider);
}

function deactivate() {}

module.exports = { activate, deactivate };
