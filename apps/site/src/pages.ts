/**
 * Every page of the site, in the order the navigation and the help list show
 * them. `content` is a file under `content/`; its text may use {{name}} for
 * the product name.
 */
export interface Page {
  /** Where it is written under the output folder. */
  path: string;
  /** The page's heading and browser title. */
  title: string;
  /** One line for search engines and the help list. */
  summary: string;
  content?: string;
  /** Not written yet: it waits on a decision in PLAN.md section 14. */
  draft?: boolean;
}

/** The plan's five pages. Only help is written. */
export const topPages: Page[] = [
  { path: "index.html", title: "{{name}}", summary: "A download manager for macOS.", draft: true },
  { path: "download.html", title: "Download", summary: "Get {{name}} for macOS.", draft: true },
  { path: "buy.html", title: "Buy", summary: "Buy a {{name}} licence.", draft: true },
  { path: "legal.html", title: "Legal", summary: "Terms, privacy and licences.", draft: true },
];

export const helpIndex: Page = {
  path: "help/index.html",
  title: "Help",
  summary: "How to use {{name}}, and what to do when something goes wrong.",
};

export const helpPages: Page[] = [
  {
    path: "help/getting-started.html",
    title: "Getting started",
    summary: "Install {{name}}, go through the first three steps, and make a first download.",
    content: "help/getting-started.html",
  },
  {
    path: "help/downloads.html",
    title: "Adding and managing downloads",
    summary: "Add a link, pause and resume, retry, remove, search, and use the keyboard.",
    content: "help/downloads.html",
  },
  {
    path: "help/browser.html",
    title: "Catching downloads from your browser",
    summary: "Set up the extension and choose which downloads it hands to {{name}}.",
    content: "help/browser.html",
  },
  {
    path: "help/menu-bar.html",
    title: "The menu bar and copied links",
    summary: "Watch downloads with the window closed, and download a link you have copied.",
    content: "help/menu-bar.html",
  },
  {
    path: "help/video.html",
    title: "Downloading video",
    summary: "Save a video or a playlist from a page, choose the quality, and know the limits.",
    content: "help/video.html",
  },
  {
    path: "help/settings.html",
    title: "Settings",
    summary: "Folders, categories, how many downloads run at once, connections and speed.",
    content: "help/settings.html",
  },
  {
    path: "help/licence.html",
    title: "The trial and your licence",
    summary: "What the trial includes, how to activate a key, and how to move it to another Mac.",
    content: "help/licence.html",
  },
  {
    path: "help/updates.html",
    title: "Updates",
    summary: "How {{name}} and its video tools stay up to date.",
    content: "help/updates.html",
  },
  {
    path: "help/problems.html",
    title: "When something goes wrong",
    summary: "What each message means and what to do about it.",
    content: "help/problems.html",
  },
  {
    path: "help/privacy.html",
    title: "What {{name}} sends and keeps",
    summary: "Every connection the app makes, and what stays on your Mac.",
    content: "help/privacy.html",
  },
];
