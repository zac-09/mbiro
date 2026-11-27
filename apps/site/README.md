# Site

The website (`PLAN.md` section 9): home, download, buy, help, legal. Only the
help pages are written. The other four are a heading and one line each, because
they wait on the name, the price and the legal text (`PLAN.md` section 14).

```sh
pnpm --filter @mbiro/site build   # writes apps/site/dist
pnpm --filter @mbiro/site test
```

The result is plain files with relative links. It can be served from any static
host, or opened from disk: open `dist/help/index.html`.

## Where things are

- `content/help/*.html`: the text of each help page, as the inside of the page.
  Write `{{name}}` for the product name. A label the app shows goes in `<kbd>`,
  spelt exactly as the app spells it.
- `src/pages.ts`: the list of pages, their titles and one-line summaries.
- `src/strings.ts`: the words of the frame (navigation, footer).
- `src/layout.ts`, `src/site.css`: the frame and the look, from `DESIGN.md`.
- `src/build.ts`: puts it together. Fonts come from the same packages the app
  uses, and the logo from `design/logo`; nothing is loaded from another site.

## Rules for the text

- No video site is named, anywhere (`AGENTS.md`, hard rule 3).
- Say only what the app does today. When the app changes, change the page.
- The tests check that every link and every in-page anchor leads somewhere.
