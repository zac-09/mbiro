/** `pnpm --filter @mbiro/site build`: writes the site to `apps/site/dist`. */
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "./build";

const out = join(dirname(fileURLToPath(import.meta.url)), "../dist");
const { pages, drafts } = build(out);
console.log(`Wrote ${pages.length} pages to ${out}`);
if (drafts.length > 0) console.log(`Not written yet: ${drafts.join(", ")}`);
