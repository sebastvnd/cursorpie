# CursorPie Website

This is a root-level, Markdown-driven website for the CursorPie repository.

## Files

- `index.html` — the one-page landing site and the documentation viewer in one file. The landing page is a single scroll (hero, marquee, stats, how it works, features, privacy, download, FAQ). Opening `?doc=...` swaps it for the documentation view without reloading the page.
- `assets/apple.css` — the Apple look in CursorPie's own sage colour, loaded after `site.css` (and after the page CSS on Flow Hub and Developers) on every page. It holds the tokens (light and dark), the 48px frosted top bar (`backdrop-filter: saturate(180%) blur(20px)`), pill buttons, fluid headline sizes (`clamp()`), the landing classes (`lp-*`, `mx-*`), the bento tiles, the dark privacy band, the hairline FAQ, the small footer, the flat documentation layout and scroll-driven hero animation (behind `@supports`). Change the colour in one place: `--accent` at the top of the file. The last block, "POLISH LAYER", holds the footer icons (CSS masks keyed on each link's `href`, no extra files), the larger icon sizes, the light-mode surface separation (`--edge`, `--lift`) and the motion (reveals, hover springs, cross-page view transitions); all of it is switched off by `prefers-reduced-motion` and can be removed as one block.
- `assets/site.css` — design tokens (light and dark), the base styles of the site (`assets/apple.css` is layered on top), animations, documentation layout and responsive rules. Motion is switched off for `prefers-reduced-motion`.
- `assets/site.js` — theme, scroll animations, the interactive pie demo, OS detection and download links, the in-page router and the Markdown documentation engine.
- `assets/modern.js` — drives the previous/next buttons of the gallery rail. Nothing else.
- `assets/gallery/` — the pictures of the landing page (the big hero picture and the four gallery cards). They are placeholders: replace them with your own, see `assets/gallery/README.md`.
- `assets/js/marked.js` — the local Markdown parser used to render project `.md` files.
- `flowhub/` and `assets/flowhub.js`, `assets/flowhub.css` — the Flow Hub page (`/flowhub/`), its `catalog.json` and the flow files. The deploy workflow (`.github/workflows/static.yml`) copies `flowhub/` into the site and fails if it is missing.
- `developer/`, `assets/developer.js`, `assets/developer.css` — the developer page (`/developer/`: build commands and documents grouped by task) and the public, read-only Kanban board (`/developer/kanban/`). The board reads `kanban/BOARD.md` and `kanban/cards/`, so it changes when a card change is pushed to `main`. A new developer document is added by hand to `developer/index.html` (and to `docGroups`).
- `assets/fonts/` — the project's Inter and Phosphor icon fonts, with their license files.
- `assets/cursorpie-logo.png` and `assets/cursorpie-mark.png` — CursorPie logo assets.

## Speculation Rules

`index.html` carries a `<script type="speculationrules">` that prefetches `./flowhub/` and `./developer/` when the pointer rests on a link to them (Chromium only; other browsers ignore it).

## Documentation viewer features

- Sidebar built from the `docGroups` list at the top of the documentation section of `assets/site.js` (grouped, collapsible, filterable). Press `/` or `Ctrl/Cmd+K` to search page titles.
- "On this page" table of contents with scroll tracking, breadcrumbs, reading time, an *Edit on GitHub* link, and previous/next page links.
- Code blocks get a language label and a Copy button; wide tables scroll inside their own frame; blockquotes starting with **Note**, **Tip** or **Warning** become callouts.
- Internal links never reload the page, and the browser back button works. On phones the sidebar becomes a drawer.
- To add a documentation page, add it to `docGroups` (it is then listed in the sidebar and the pager) and keep the file path inside `docs/`, `docs/user/`, `docs/developer/`, `docs/examples/` or `diag/`.

## How the documentation engine works

The site does not contain converted copies of the documentation. It reads the Markdown files already present in the repository and renders them in the browser:

- `docs/README.md`
- `docs/user/getting-started.md`
- `docs/user/install.md`
- `docs/user/README.md`
- `docs/user/using-the-pie.md`
- `docs/user/profiles-and-buttons.md`
- `docs/user/keyboard.md`
- `docs/user/trackpad.md`
- `docs/user/flows.md`
- `docs/user/settings.md`
- `docs/user/themes.md`
- `docs/user/linux.md`
- `docs/user/updates.md`
- `docs/user/configuration.md`
- `docs/user/known-issues.md`
- `docs/FLOWS_FOR_AI.md`
- `docs/examples/README.md`
- `docs/PANELS.md`
- `docs/PANEL_DESIGN_FOR_AI.md`
- `docs/BROWSER_EXTENSION.md`
- `docs/DEBUGGING.md`
- `docs/developer/README.md`
- `docs/developer/LINUX_MIGRATION.md`
- `docs/developer/WAYLAND_SUPPORT.md`
- `docs/developer/WINDOWS_MIGRATION.md`
- `docs/developer/OTHER_DESKTOPS.md`
- `docs/developer/UI_DESIGN.md`
- `docs/developer/TRACKPAD_HAPTICS_PLAN.md`
- `docs/developer/BROWSER_BRIDGE.md`
- `docs/developer/UPDATES_TESTING.md`
- `docs/developer/OPEN_URL_CHOICE.md`
- `CONTRIBUTING.md`
- `CHANGELOG.md`
- `README.md`
- `diag/README.md`

Markdown links to other `.md` files are converted into website documentation links automatically. Relative images and other local resources are resolved from the directory of the source Markdown file.

## Installation in the CursorPie repository

1. Put `index.html` in the repository root, alongside `README.md`, `CHANGELOG.md`, and the `docs/` directory.
2. Copy the supplied `assets/` directory beside `index.html`.
3. Keep the original Markdown files and their existing paths. Do not convert or move them.
4. Publish the repository root with GitHub Pages (or another static web host).

The website expects this layout:

```text
cursorpie/
├── index.html
├── README.md
├── CHANGELOG.md
├── CONTRIBUTING.md
├── docs/
│   ├── README.md
│   ├── user/            (user guide, one .md per page)
│   ├── developer/       (design records)
│   └── ...reference files (FLOWS_FOR_AI.md, PANELS.md, ...)
├── diag/
│   └── README.md
└── assets/
    ├── site.css
    ├── site.js
    ├── js/marked.js
    ├── fonts/
    ├── cursorpie-logo.png
    └── cursorpie-mark.png
```

## Local preview

Browsers commonly block `fetch()` from local `file://` pages. Start a small HTTP server from the repository root instead:

```sh
python3 -m http.server 8000
```

Then open <http://localhost:8000>.

## Updating documentation

Edit the existing `.md` file in `docs/` (or the relevant root-level Markdown file) and publish the changes. The website reads the file when a documentation page is opened, so there is no HTML conversion or duplicate documentation to maintain.

## Search engine optimization (SEO)

- `index.html` carries the title, description, canonical URL, Open Graph/Twitter tags and JSON-LD (`SoftwareApplication`).
- `assets/site.js` updates the title, canonical URL and description for every `?doc=...` page.
- `robots.txt` and `sitemap.xml` live in the repository root and are copied to the site by `.github/workflows/static.yml`.
- `assets/og-image.png` (1200x630) is the preview image for links shared on social networks and chat apps.
- The site URL `https://sebastvnd.github.io/cursorpie/` is written in `index.html`, `robots.txt` and `sitemap.xml`. If the address changes (for example a custom domain), replace it in those three files.
- Google Search Console: either upload the `googleXXXXXXXX.html` file it gives you to the repository root (the workflow copies `google*.html`), or use the commented `google-site-verification` meta tag in `index.html`.
