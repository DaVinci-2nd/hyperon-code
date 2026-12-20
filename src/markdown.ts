import MarkdownIt from "markdown-it";
import hljs from "highlight.js/lib/core";

import javascript from "highlight.js/lib/languages/javascript";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import css from "highlight.js/lib/languages/css";
import json from "highlight.js/lib/languages/json";
import rust from "highlight.js/lib/languages/rust";
import python from "highlight.js/lib/languages/python";
import bash from "highlight.js/lib/languages/bash";
import sql from "highlight.js/lib/languages/sql";
import yaml from "highlight.js/lib/languages/yaml";
import markdown from "highlight.js/lib/languages/markdown";
import { COPY_ICON } from "./icons";

hljs.registerLanguage("javascript", javascript);
hljs.registerLanguage("js", javascript);
hljs.registerLanguage("typescript", typescript);
hljs.registerLanguage("ts", typescript);
hljs.registerLanguage("xml", xml);
hljs.registerLanguage("html", xml);
hljs.registerLanguage("css", css);
hljs.registerLanguage("json", json);
hljs.registerLanguage("rust", rust);
hljs.registerLanguage("rs", rust);
hljs.registerLanguage("python", python);
hljs.registerLanguage("py", python);
hljs.registerLanguage("bash", bash);
hljs.registerLanguage("sh", bash);
hljs.registerLanguage("sql", sql);
hljs.registerLanguage("yaml", yaml);
hljs.registerLanguage("yml", yaml);
hljs.registerLanguage("markdown", markdown);
hljs.registerLanguage("md", markdown);

export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

const md: MarkdownIt = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: true,
});

md.renderer.rules.fence = (tokens, idx) => {
  const token = tokens[idx];
  const lang = token.info ? token.info.trim() : "";
  const language = lang && hljs.getLanguage(lang) ? lang : "";
  const body = language
    ? hljs.highlight(token.content, { language, ignoreIllegals: true }).value
    : escapeHtml(token.content);
  const label = language || "text";
  return (
    `<div class="code-block">` +
    `<div class="code-head">` +
    `<span class="code-lang">${escapeHtml(label)}</span>` +
    `<button class="code-copy" type="button" title="复制代码">${COPY_ICON}</button>` +
    `</div>` +
    `<pre class="code-pre"><code class="hljs">${body}</code></pre>` +
    `</div>`
  );
};

const cache = new Map<string, string>();
const CACHE_LIMIT = 400;
const CACHE_MAX_CHARS = 200_000;

export function renderMarkdown(source: string): string {
  const hit = cache.get(source);
  if (hit !== undefined) return hit;
  const html = md.render(source);
  if (source.length <= CACHE_MAX_CHARS) {
    if (cache.size >= CACHE_LIMIT) {
      const first = cache.keys().next().value;
      if (first !== undefined) cache.delete(first);
    }
    cache.set(source, html);
  }
  return html;
}

export function renderFresh(source: string): string {
  return md.render(source);
}

export interface TailState {
  head: string;
  base: number;
  tail: string;
}

const TAIL_MARKS = ["\n\n", "\n```", "\n# ", "\n## ", "\n### ", "\n- ", "\n1. ", "\n| "];

export function splitTail(source: string): TailState {
  let cut = -1;
  for (const mark of TAIL_MARKS) {
    const idx = source.lastIndexOf(mark);
    if (idx > cut) cut = idx;
  }
  if (cut <= 0) {
    return { head: "", base: 0, tail: source };
  }
  return { head: source.slice(0, cut), base: cut, tail: source.slice(cut) };
}

export function renderMarkdownTail(source: string): string {
  const full = cache.get(source);
  if (full !== undefined) return full;

  const { head, base, tail } = splitTail(source);
  const headHtml = base > 0 ? renderMarkdown(head) : "";
  const tailHtml = md.render(tail);
  const html = headHtml + tailHtml;

  if (head.length > 0 && head.length <= CACHE_MAX_CHARS) {
    const prev = cache.get(head);
    if (prev === undefined) {
      if (cache.size >= CACHE_LIMIT) {
        const first = cache.keys().next().value;
        if (first !== undefined) cache.delete(first);
      }
      cache.set(head, headHtml);
    }
  }
  return html;
}
