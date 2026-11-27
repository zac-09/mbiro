import type { Page } from "./pages";
import { strings } from "./strings";

const ENTITIES: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" };
export const escape = (text: string) => text.replace(/[&<>"]/g, (c) => ENTITIES[c] ?? c);

/** Fills in the product name wherever a page asks for it. */
export const named = (text: string) =>
  text.replaceAll("{{name}}", strings.name).replaceAll("{{NAME}}", strings.name.toUpperCase());

/** The way from a page back to the top of the site, so links work on any host. */
const toRoot = (page: Page) => "../".repeat(page.path.split("/").length - 1);

export interface Frame {
  page: Page;
  /** The page's own markup, already trusted: it comes from `content/`. */
  body: string;
  /** The list of help topics, on help pages. */
  aside?: string;
}

export function frame({ page, body, aside }: Frame): string {
  const root = toRoot(page);
  const title = named(page.title);
  const fullTitle = title === strings.name ? title : `${title} · ${strings.name}`;
  const section = page.path.startsWith("help/") ? "help" : page.path;
  const link = (href: string, label: string, here: boolean) =>
    `<a href="${root}${href}"${here ? ' aria-current="page"' : ""}>${label}</a>`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(fullTitle)}</title>
<meta name="description" content="${escape(named(page.summary))}">
<link rel="icon" href="${root}assets/mark-lime.svg" type="image/svg+xml">
<link rel="stylesheet" href="${root}assets/site.css">
</head>
<body>
<a class="skip" href="#text">${strings.skip}</a>
<header class="top">
<a class="logo" href="${root}index.html"><img src="${root}assets/lockup-lime.svg" alt="${escape(strings.name)}" height="28"></a>
<nav aria-label="${strings.navLabel}">
${link("download.html", strings.nav.download, section === "download.html")}
${link("buy.html", strings.nav.buy, section === "buy.html")}
${link("help/index.html", strings.nav.help, section === "help")}
</nav>
</header>
<div class="${aside ? "page with-aside" : "page"}">
<main id="text">
${body}
</main>
${aside ?? ""}
</div>
<footer class="bottom">
<span>${escape(strings.footer)}</span>
${link("legal.html", strings.nav.legal, section === "legal.html")}
</footer>
</body>
</html>
`;
}
