import { PRODUCT_NAME } from "@mbiro/protocol";

/**
 * The words of the site's frame: navigation, footer, and the lines the build
 * writes itself. The text of each page is in `content/`, one file per page.
 */
export const strings = {
  name: PRODUCT_NAME,
  nav: { home: "HOME", download: "DOWNLOAD", buy: "BUY", help: "HELP", legal: "LEGAL" },
  navLabel: "Site",
  skip: "Skip to the text",
  help: {
    heading: "HELP",
    intro: `How to use ${PRODUCT_NAME}, and what to do when something goes wrong.`,
    topics: "HELP TOPICS",
    all: "ALL HELP TOPICS",
    next: "NEXT",
  },
  draft: "This page has not been written yet.",
  footer: `${PRODUCT_NAME} for macOS`,
} as const;
