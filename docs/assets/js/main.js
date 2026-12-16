(function () {
  "use strict";

  var KEYWORDS = new Set([
    "func", "var", "const", "for", "in", "while", "iterate",
    "if", "elif", "else", "break", "continue", "return",
    "import", "export", "from", "as", "builtin", "interface", "free",
    "magic", "and", "or", "not"
  ]);
  var BOOLS = new Set(["True", "False", "null"]);
  var BUILTINS = new Set(["print", "range", "len", "str", "int", "float", "type", "read", "input"]);

  function escapeHtml(s) {
    return s
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  function highlightLine(line) {
    var commentIdx = -1;
    var inStr = false;
    for (var i = 0; i < line.length; i++) {
      var ch = line[i];
      if (ch === '"' && (i === 0 || line[i - 1] !== "\\")) {
        inStr = !inStr;
      } else if (ch === "#" && !inStr) {
        commentIdx = i;
        break;
      }
    }

    var code = commentIdx >= 0 ? line.slice(0, commentIdx) : line;
    var comment = commentIdx >= 0 ? line.slice(commentIdx) : "";

    var out = "";
    var re = /("(?:\\.|[^"\\])*")|(\b\d+\b)|(\b[A-Za-z_][A-Za-z0-9_]*\b)|([^A-Za-z0-9_"\s]+)|(\s+)/g;
    var m;
    while ((m = re.exec(code)) !== null) {
      if (m[1]) {
        out += '<span class="tok-str">' + escapeHtml(m[1]) + "</span>";
      } else if (m[2]) {
        out += '<span class="tok-num">' + escapeHtml(m[2]) + "</span>";
      } else if (m[3]) {
        var word = m[3];
        if (KEYWORDS.has(word)) {
          out += '<span class="tok-kw">' + word + "</span>";
        } else if (BOOLS.has(word)) {
          out += '<span class="tok-bool">' + word + "</span>";
        } else if (BUILTINS.has(word)) {
          out += '<span class="tok-builtin">' + word + "</span>";
        } else {
          out += escapeHtml(word);
        }
      } else if (m[4]) {
        out += escapeHtml(m[4]);
      } else if (m[5]) {
        out += m[5];
      }
    }

    if (comment) {
      out += '<span class="tok-cmt">' + escapeHtml(comment) + "</span>";
    }
    return out;
  }

  function highlightVnt(text) {
    return text.split("\n").map(highlightLine).join("\n");
  }

  function initHighlight() {
    document.querySelectorAll("pre.vnt").forEach(function (pre) {
      var code = pre.querySelector("code") || pre;
      var raw = code.textContent.replace(/^\n/, "").replace(/\n$/, "");
      code.innerHTML = highlightVnt(raw);
    });
  }

  function initCodeReveal() {
    var blocks = document.querySelectorAll("pre.vnt, pre.shell");
    if (!("IntersectionObserver" in window)) {
      blocks.forEach(function (el) { el.classList.add("is-visible"); });
      return;
    }
    var io = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-visible");
            io.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.12, rootMargin: "0px 0px -24px 0px" }
    );
    blocks.forEach(function (el) { io.observe(el); });
  }

  function initNavToggle() {
    var btn = document.querySelector(".nav-toggle");
    if (!btn) return;
    btn.addEventListener("click", function () {
      document.body.classList.toggle("nav-open");
      var open = document.body.classList.contains("nav-open");
      btn.setAttribute("aria-expanded", open ? "true" : "false");
      btn.textContent = open ? "Close" : "Menu";
    });
    document.querySelectorAll(".sidebar a").forEach(function (a) {
      a.addEventListener("click", function () {
        document.body.classList.remove("nav-open");
        btn.setAttribute("aria-expanded", "false");
        btn.textContent = "Menu";
      });
    });
  }

  document.addEventListener("DOMContentLoaded", function () {
    initHighlight();
    initCodeReveal();
    initNavToggle();
  });
})();
