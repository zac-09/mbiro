/**
 * Builds the site: every page in `pages.ts`, wrapped in the frame, plus the
 * stylesheet, the fonts and the logo. The result is plain files with relative
 * links, so it can be served from any static host or opened from disk. No
 * page loads anything from another site.
 */
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { escape, frame, named } from "./layout";
import { helpIndex, helpPages, topPages, type Page } from "./pages";
import { strings } from "./strings";

const here = dirname(fileURLToPath(import.meta.url));
const site = join(here, "..");
const repo = join(site, "../..");

/** The font files the stylesheet names: Latin only, as the app's text is. */
const FONTS = [
  ["@fontsource/barlow-condensed", "barlow-condensed-latin-600-normal.woff2"],
  ["@fontsource/barlow-condensed", "barlow-condensed-latin-700-normal.woff2"],
  ["@fontsource/ibm-plex-mono", "ibm-plex-mono-latin-400-normal.woff2"],
  ["@fontsource/ibm-plex-mono", "ibm-plex-mono-latin-500-normal.woff2"],
  ["@fontsource/ibm-plex-mono", "ibm-plex-mono-latin-600-normal.woff2"],
] as const;
const LOGOS = ["lockup-lime.svg", "mark-lime.svg"];

const file = (page: Page) => page.path.split("/").at(-1) ?? page.path;

/** The list of help topics beside each help page. */
function topics(current: Page): string {
  const items = helpPages
    .map((page) => {
      const mark = page === current ? ' aria-current="page"' : "";
      return `<li><a href="${file(page)}"${mark}>${escape(named(page.title))}</a></li>`;
    })
    .join("\n");
  return `<nav class="topics" aria-label="${strings.help.topics}">
<h2>${strings.help.topics}</h2>
<ul>
${items}
</ul>
</nav>`;
}

function helpPage(page: Page, index: number): string {
  const text = named(readFileSync(join(site, "content", page.content ?? ""), "utf8"));
  const next = helpPages[index + 1];
  const onward = next
    ? `<p class="onward"><span>${strings.help.next}</span> <a href="${file(next)}">${escape(named(next.title))}</a></p>`
    : "";
  const body = `<p class="crumb"><a href="index.html">${strings.help.all}</a></p>
<h1>${escape(named(page.title))}</h1>
${text}
${onward}`;
  return frame({ page, body, aside: topics(page) });
}

function helpHome(): string {
  const items = helpPages
    .map(
      (page) =>
        `<li><a href="${file(page)}">${escape(named(page.title))}</a><p>${escape(named(page.summary))}</p></li>`,
    )
    .join("\n");
  const body = `<h1>${strings.help.heading}</h1>
<p class="lead">${escape(strings.help.intro)}</p>
<ul class="topic-list">
${items}
</ul>`;
  return frame({ page: helpIndex, body });
}

const draftPage = (page: Page) =>
  frame({
    page,
    body: `<h1>${escape(named(page.title))}</h1>\n<p class="lead">${strings.draft}</p>`,
  });

export interface Built {
  pages: string[];
  /** Pages that are only a heading so far. */
  drafts: string[];
}

export function build(out: string): Built {
  rmSync(out, { recursive: true, force: true });
  const write = (path: string, text: string) => {
    mkdirSync(dirname(join(out, path)), { recursive: true });
    writeFileSync(join(out, path), text);
  };

  for (const page of topPages) write(page.path, draftPage(page));
  write(helpIndex.path, helpHome());
  helpPages.forEach((page, index) => write(page.path, helpPage(page, index)));

  write("assets/site.css", readFileSync(join(here, "site.css"), "utf8"));
  const require = createRequire(import.meta.url);
  for (const [family, name] of FONTS) {
    const from = join(dirname(require.resolve(`${family}/package.json`)), "files", name);
    cpSync(from, join(out, "assets/fonts", name));
  }
  for (const logo of LOGOS) cpSync(join(repo, "design/logo", logo), join(out, "assets", logo));

  const all = [...topPages, helpIndex, ...helpPages];
  return {
    pages: all.map((page) => page.path),
    drafts: all.filter((page) => page.draft).map((page) => page.path),
  };
}
