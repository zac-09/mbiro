import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, normalize } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { build, type Built } from "./build";
import { helpPages } from "./pages";

let out = "";
let built: Built = { pages: [], drafts: [] };
const read = (path: string) => readFileSync(join(out, path), "utf8");

beforeAll(() => {
  out = mkdtempSync(join(tmpdir(), "site-"));
  built = build(out);
});
afterAll(() => rmSync(out, { recursive: true, force: true }));

/** Every value of an attribute in a page. */
const attributes = (html: string, name: string) =>
  [...html.matchAll(new RegExp(`\\s${name}="([^"]*)"`, "g"))].map((match) => match[1] ?? "");

describe("the built site", () => {
  it("writes every page, with one heading and a title each", () => {
    expect(built.pages).toHaveLength(5 + helpPages.length);
    for (const page of built.pages) {
      const html = read(page);
      expect(html.match(/<h1[ >]/g), page).toHaveLength(1);
      expect(html, page).toMatch(/<title>[^<]+<\/title>/);
      expect(html, page).toMatch(/<meta name="description" content="[^"]+">/);
      // Nothing left for the build to fill in.
      expect(html, page).not.toContain("{{");
    }
  });

  it("has no link or anchor that leads nowhere", () => {
    for (const page of built.pages) {
      const html = read(page);
      for (const href of attributes(html, "href")) {
        expect(href, `${page}: links leave the site only on purpose`).not.toMatch(/^[a-z]+:/i);
        const [path = "", anchor] = href.split("#");
        const target = path ? normalize(join(dirname(page), path)) : page;
        expect(existsSync(join(out, target)), `${page} links to ${href}`).toBe(true);
        if (anchor) {
          expect(read(target), `${page} links to ${href}`).toContain(` id="${anchor}"`);
        }
      }
    }
  });

  it("loads nothing from another site", () => {
    for (const page of built.pages) {
      for (const src of attributes(read(page), "src")) {
        expect(src, page).not.toMatch(/^([a-z]+:)?\/\//i);
        expect(existsSync(join(out, normalize(join(dirname(page), src)))), `${page}: ${src}`).toBe(
          true,
        );
      }
    }
    const css = read("assets/site.css");
    const files = [...css.matchAll(/url\("([^"]+)"\)/g)].map((match) => match[1] ?? "");
    expect(files).toHaveLength(5);
    for (const file of files) expect(existsSync(join(out, "assets", file)), file).toBe(true);
    expect(css).not.toMatch(/@import|https?:/);
  });

  it("gives every section of a help page an anchor of its own", () => {
    for (const page of helpPages) {
      const text = read(page.path).split('<main id="text">')[1]?.split("</main>")[0] ?? "";
      const ids = attributes(text, "id");
      expect(text.match(/<h2[ >]/g)?.length, page.path).toBe(
        text.match(/<h2 id="[a-z-]+">/g)?.length,
      );
      expect(new Set(ids).size, page.path).toBe(ids.length);
    }
  });

  it("lists every help page on the help index and beside each help page", () => {
    const index = read("help/index.html");
    for (const page of helpPages) {
      const file = page.path.replace("help/", "");
      expect(index).toContain(`href="${file}"`);
      expect(read("help/getting-started.html")).toContain(`href="${file}"`);
    }
  });

  it("says which pages are still only a heading", () => {
    expect(built.drafts).toEqual(["index.html", "download.html", "buy.html", "legal.html"]);
  });
});
