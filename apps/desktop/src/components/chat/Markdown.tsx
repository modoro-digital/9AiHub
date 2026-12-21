// Markdown for assistant messages: `marked` (GFM: tables, task lists, strikethrough)
// + highlight.js core with a curated set of languages for fenced code.
// Model output is untrusted: raw HTML is escaped, links are limited to http(s)/mailto,
// and images render as links (no remote loads from the webview).
import { memo, useMemo, type MouseEvent } from "react";
import { Marked, Renderer, type Tokens } from "marked";
import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import markdown from "highlight.js/lib/languages/markdown";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import sql from "highlight.js/lib/languages/sql";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import { cn, copyText } from "@/lib/utils";

const LANGS = { bash, c, cpp, css, diff, go, ini, java, javascript, json, markdown, python, rust, sql, typescript, xml, yaml };
for (const [name, def] of Object.entries(LANGS)) hljs.registerLanguage(name, def);
hljs.registerAliases(["sh", "shell", "zsh", "console"], { languageName: "bash" });
hljs.registerAliases(["toml"], { languageName: "ini" });
hljs.registerAliases(["html", "svg"], { languageName: "xml" });
hljs.registerAliases(["js", "jsx", "mjs"], { languageName: "javascript" });
hljs.registerAliases(["ts", "tsx"], { languageName: "typescript" });
hljs.registerAliases(["rs"], { languageName: "rust" });
hljs.registerAliases(["py"], { languageName: "python" });

const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: string) => s.replace(/[&<>"']/g, (ch) => ESC[ch]);

function safeHref(href: string): string | null {
  try {
    const u = new URL(href, "https://invalid.local/");
    if (u.origin === "https://invalid.local") return null; // relative: nowhere to go
    return ["http:", "https:", "mailto:"].includes(u.protocol) ? u.href : null;
  } catch {
    return null;
  }
}

const COPY_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>';
const CHECK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="text-good"><path d="M20 6 9 17l-5-5"/></svg>';

function highlight(code: string, lang: string): string {
  try {
    if (lang && hljs.getLanguage(lang)) return hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
    if (!lang && code.length < 20_000) return hljs.highlightAuto(code).value;
  } catch {
    /* fall through */
  }
  return esc(code);
}

const md = new Marked({ gfm: true, async: false });
md.use({
  renderer: {
    html({ text }: Tokens.HTML | Tokens.Tag) {
      return esc(text);
    },
    code({ text, lang }: Tokens.Code) {
      const l = (lang ?? "").trim().split(/\s+/)[0].toLowerCase();
      return (
        `<div class="chat-code"><div class="chat-code-head"><span>${esc(l || "text")}</span>` +
        `<button type="button" data-copy aria-label="Copy code">${COPY_ICON}<span>Copy</span></button></div>` +
        `<pre><code class="hljs">${highlight(text.replace(/\n$/, ""), l)}</code></pre></div>`
      );
    },
    codespan({ text }: Tokens.Codespan) {
      return `<code class="chat-inline-code">${esc(text)}</code>`;
    },
    link(this: Renderer, token: Tokens.Link) {
      const inner = this.parser.parseInline(token.tokens);
      const href = safeHref(token.href);
      return href ? `<a href="${esc(href)}" target="_blank" rel="noreferrer noopener">${inner}</a>` : inner;
    },
    image({ href, text }: Tokens.Image) {
      const h = safeHref(href);
      return h ? `<a href="${esc(h)}" target="_blank" rel="noreferrer noopener">${esc(text || h)}</a>` : esc(text);
    },
    table(this: Renderer, token: Tokens.Table) {
      return `<div class="chat-table">${Renderer.prototype.table.call(this, token)}</div>`;
    },
  },
});

/** Copy buttons live inside generated HTML: handle them by delegation. */
async function onClick(e: MouseEvent<HTMLDivElement>) {
  const btn = (e.target as HTMLElement).closest<HTMLButtonElement>("button[data-copy]");
  if (!btn) return;
  const code = btn.closest(".chat-code")?.querySelector("pre")?.textContent ?? "";
  if (await copyText(code)) {
    btn.innerHTML = `${CHECK_ICON}<span>Copied</span>`;
    setTimeout(() => {
      btn.innerHTML = `${COPY_ICON}<span>Copy</span>`;
    }, 1400);
  }
}

export const Markdown = memo(function Markdown({ text, streaming }: { text: string; streaming?: boolean }) {
  const html = useMemo(() => md.parse(text) as string, [text]);
  return (
    <div
      className={cn("chat-prose", streaming && "chat-streaming")}
      onClick={onClick}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
});
