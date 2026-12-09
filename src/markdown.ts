// Model output is untrusted. It is rendered as a small Markdown subset and
// sanitised; raw HTML, images and non-web links never reach the page.

import DOMPurify from "dompurify";
import { marked } from "marked";
import { plainMath } from "./speech";

const ALLOWED_TAGS = [
  "p", "br", "strong", "em", "del", "code", "pre", "blockquote",
  "ul", "ol", "li", "a", "h1", "h2", "h3", "h4", "hr",
  "table", "thead", "tbody", "tr", "th", "td",
];

// A link text can hide its target, so the tooltip always shows the real address.
DOMPurify.addHook("afterSanitizeAttributes", (node) => {
  const href = node.tagName === "A" ? node.getAttribute("href") : null;
  if (href) node.setAttribute("title", href);
});

export function renderMarkdown(text: string): string {
  const html = marked.parse(plainMath(text), { async: false, gfm: true, breaks: true });
  return DOMPurify.sanitize(html, {
    ALLOWED_TAGS,
    ALLOWED_ATTR: ["href"],
    ALLOWED_URI_REGEXP: /^https?:\/\//i,
  });
}
