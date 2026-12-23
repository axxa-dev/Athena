# The kit of the sites

A site is described, not written page by page. This folder is a copy of `site-kit/kit`; change it there and run
`bun kit.js update <project> ...`. `bun kit.js check` tells whether a copy differs, `bun kit.js new` begins a site.

## What a site gives

| File | What it holds |
|---|---|
| `site/site.js` | The words: pages, sections, documents |
| `site/scene.html`, `site/style.css` | The picture of the first page, the colours, and parts only this site has |
| `site/app.js` | `page()`, and what only this site does |
| `scripts/build-site.js` | `await build(site)`. A second argument may write more files |
| `site-worker.js` | `site({ repo })`. With a repository, `/api/stars` answers |
| `assets/site/` | `display.woff2`, `display-OFL.txt`, `mark.svg`, `favicon.svg`, `icon.png`, `social.jpg`, `tab-0.png` to `tab-4.png`, and the pictures |

## Pages

```js
const start = chapter({ id: 'start', label: 'Get started', title: ['Begin', 'here'], lead: '…', body: steps([['First', 'Get it', '…']]) });

export default {
  name, image, badge, support,
  pages: [
    { at: '/', title, description, sections: [first, 'start'] },
    { at: '/start/', nav: 'Get started', title, description, sections: [start] },
  ],
  docs: [{ slug: 'cli', file: 'cli', title, description }],
};
```

- The first page lists, in order, its own sections and the `id` of sections of other pages.
- `nav` puts a page in the menu. `docsAt` is the place of the documents in it.
- `docs` are the only documents published, from `docs/<file>.md`. `elsewhere(href)` says where any other link goes; without it, the link is its words alone.
- The foot is the same everywhere: license, support, security, `llms.txt`, back to top. `support` is the address of the second one; a page the site does not have is left out.
- `policy` changes the content policy, `headers` adds to `_headers`, `sign` is an own sign in the header.

| Section | What it is |
|---|---|
| `hero` | The first thing seen: words and a scene |
| `chapter` | A heading over what follows |
| `wide` | A heading at the left, its text at the right, the rest under both |
| `split` | Words at the left, something else at the right |
| `article`, `plain` | Text alone; HTML of its own |
| `license` | The terms, the same for every project |

Inside them: `steps`, `questions`, `link`, `image`, `badge`, `stars`.

## In the browser

`page({ turns, every, arrived })` starts the menu, the addresses, Pause and the icon in the tab. `whole(element)` shows an
element once all its pictures are ready. `moving(react)` tells when things may move. `picture(address)` brings a picture that
is only drawn. `stars()` fills the number of stars.

## Rules that keep it fast

- Write an address as `/assets/name.webp`, in quotes or in `url()`. The build publishes it, adds the hash of its content and lets it be kept for ever.
- A picture used as a mask is written `/assets/name.png?inline`. Without that, the browser hides what is masked while it asks for the mask.
- The picture that is seen first has `fetchpriority="high"`. What only moves around it is asked for after `whole()`.
- Move things with `transform`, `translate`, `rotate` and `opacity`, on HTML elements. Inside an SVG they are drawn again at each frame.
- A font that replaces `display.woff2` needs its own stand-in values: `bun font.js <file> <weight>`.

## Publishing

`bun site/kit/deploy.js` builds, publishes with wrangler and checks that the address shows this build. `--dry-run` publishes
nothing.
