// Bun 1.4+. The public document allowlist is deliberate: docs/user contains local signing material.
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { catalog } from '../site/catalog.js';

const docs = new Map([
  ['', 'Overview'], ['cli', 'Command line'], ['desktop', 'Desktop'], ['protocol', 'Protocol'],
  ['architecture', 'Architecture'], ['release', 'Build & release'], ['roadmap', 'Roadmap'],
  ['cli-design', 'CLI design'], ['peersus-extension', 'Peersus extension'],
]);
const destination = 'target/site';
const built = new Set();
function output(name, source, copy = false) {
  const path = join(destination, name);
  mkdirSync(dirname(path), { recursive: true });
  if (copy) copyFileSync(source, path);
  else writeFileSync(path, source);
  built.add(name);
}
// Browsers keep favicons in a separate cache. Version the initial image, script and
// animation together, so no frame can accidentally use an older opaque background.
const icons = ['favicon.ico', 'assets/favicon.svg', 'assets/icon.png',
  ...Array.from({ length: 5 }, (_, i) => 'assets/tab-' + i + '.png')];
const version = Bun.hash(Buffer.concat(icons.map(name => readFileSync('site/' + name)))).toString(16);
const appScript = '/app.js?v=' + version;
for (const [i, name] of icons.slice(3).entries()) {
  output('assets/wing-' + i + '.png', 'site/' + name, true);
}
for (const name of ['style.css', 'app.js', 'playground.js', 'apps.json', 'apps.js', 'catalog.js', 'llms.txt', '_headers',
  'portrait.js', 'assets/tresses.webp',
  'assets/loose-end.png', 'assets/loose-end-mask.png',
  'assets/sky.webp', 'assets/cloud.webp',
  'favicon.ico', 'assets/favicon.svg',
  'assets/aureole.svg', 'assets/guiding-star.webp',
  'assets/newsreader-italic.woff2',
  'assets/hero.webp', 'assets/hero-portrait.webp', 'assets/athena-social.jpg', 'assets/newsreader.woff2', 'assets/OFL.txt', 'assets/mark.svg', 'assets/icon.png']) {
  output(name, 'site/' + name, true);
}
for (const name of ['computer', 'devices', 'console', 'terminal']) {
  const path = 'docs/images/desktop-' + name + '.png';
  output(path, path, true);
}
// Inline the independent SVG at build time so Pause and reduced motion apply to every plane.
const home = readFileSync('site/index.html', 'utf8')
  .replace(/\/assets\/hero(?:-portrait)?\.webp/g, path =>
    path + '?v=' + Bun.hash(readFileSync('site' + path)).toString(16))
  .replace('<!-- solar-aureole -->', readFileSync('site/assets/aureole.svg', 'utf8'));
const origin = 'https://athena.axxa.dev';
const routes = [];
const descriptions = {
  '/': 'Remote shells and Android debugging between your own devices.',
  '/security/': 'Understand shell and ADB permissions, revoke access and report security issues privately.',
  '/playground/': 'Try Athena commands in a local browser demo without contacting a device.',
  '/start/': 'Build the client, pair a phone or grant access on a server and open your first session.',
  '/apps/': 'A curated directory of apps that use Athena, starting with Peersus Community for Android.',
  '/docs/': 'Set up Athena, pair your devices and connect to a phone or computer.',
  '/docs/cli/': 'Open a terminal, run one command, connect Android debugging tools or host a headless server.',
  '/docs/desktop/': 'Manage paired devices, terminal history, networking and access from the desktop app.',
  '/docs/protocol/': 'The Athena wire protocol: pairing, presence, encrypted streams, ADB and remote shells.',
  '/docs/architecture/': 'How the Athena components fit together and where each permission is checked.',
  '/docs/release/': 'Build, verify and sign Athena packages for desktop and Android.',
  '/docs/roadmap/': 'Current limitations and planned changes for Athena.',
  '/docs/cli-design/': 'Design notes for terminal sessions and service management.',
  '/docs/peersus-extension/': 'Proposed integration for controlling devices from Peersus through Athena.',
};
function metadata(route, title) {
  routes.push(origin + route);
  const description = descriptions[route];
  if (!description) throw new Error('Missing description: ' + route);
  const url = origin + route;
  const image = origin + '/assets/athena-social.jpg';
  const alt = 'Athena winged emblem beside a red-haired Valkyrie and a guiding star';
  const meta = (attr, key, value) => '<meta ' + attr + '="' + key + '" content="' + Bun.escapeHTML(value) + '">';
  const common = { title, description, image, 'image:alt': alt };
  const og = { ...common, url, type: 'website', site_name: 'Athena', locale: 'en_US',
    'image:secure_url': image, 'image:type': 'image/jpeg', 'image:width': '1672', 'image:height': '941' };
  const twitter = { card: 'summary', ...common };
  return [
    '<title>' + Bun.escapeHTML(title) + '</title>',
    meta('name', 'description', description), meta('name', 'theme-color', '#000000'),
    '<link rel="canonical" href="' + url + '">',
    '<link rel="icon" type="image/x-icon" sizes="16x16 32x32 48x48" href="/favicon.ico?v=' + version + '">',
    '<link rel="icon" type="image/svg+xml" sizes="any" href="/assets/favicon.svg?v=' + version + '">',
    '<link rel="apple-touch-icon" sizes="180x180" href="/assets/icon.png?v=' + version + '">',
    ...Object.entries(og).map(([k, v]) => meta('property', 'og:' + k, v)),
    ...Object.entries(twitter).map(([k, v]) => meta('name', 'twitter:' + k, v)),
  ].join('\n');
}
output('index.html', home.replace('src="/app.js"', 'src="' + appScript + '"')
  .replace('<!-- metadata -->', metadata('/', 'Athena — Your devices. One command.')));
const header = home.match(/<header [\s\S]*?<\/header>/)?.[0];
const footer = home.match(/<footer [\s\S]*?<\/footer>/)?.[0];
if (!header || !footer) throw new Error('Missing site navigation');
function page(route, title, contents, extra = '') {
  const section = route.startsWith('/docs/') ? '/docs/' : route;
  const nav = header.replace('href="' + section + '"', 'href="' + section + '" aria-current="page"');
  output(route.slice(1) + 'index.html', '<!doctype html><html lang="en"><head><meta charset="utf-8">' +
    '<meta name="viewport" content="width=device-width, initial-scale=1">' + metadata(route, title + ' — Athena') +
    '<link rel="stylesheet" href="/style.css"><script defer src="' + appScript + '"></script>' + extra + '</head>' +
    '<body class="inside"><a class="skip" href="#main">Skip to content</a>' + nav +
    '<main class="wrap" id="main">' + contents + '</main>' + footer + '</body></html>');
}
// Render the same examples at their own addresses. Navigation and refresh work without JS.
for (const [id, path, title] of [['console', 'playground', 'Playground'], ['start', 'start', 'Get started'], ['security', 'security', 'Security']]) {
  const start = home.indexOf('<section id="' + id + '"');
  const end = home.indexOf('</section>', start);
  if (start < 0 || end < 0) throw new Error('Missing section ' + id);
  let contents = home.slice(start, end + 10).replace('class="wrap chapter', 'class="chapter')
    .replace('<h2>', '<h1>').replace('</h2>', '</h1>');
  if (id === 'security') {
    contents += '<article class="prose reports"><h2>Report a security issue</h2><p>Send a private report to <a href="mailto:a@axxa.dev">a@axxa.dev</a>. Include the revision, affected platform and redacted steps. Do not publish credentials or reproduction details in a public issue.</p></article>';
  }
  page('/' + path + '/', title, contents, id === 'security' ? '' : '<script defer src="/playground.js"></script>');
}
function route(slug) { return slug ? '/docs/' + slug + '/' : '/docs/'; }
for (const [slug, title] of docs) {
  const source = readFileSync('docs/' + (slug || 'README') + '.md', 'utf8');
  const html = Bun.markdown.html(source, { headings: { ids: true }, noHtmlBlocks: true, noHtmlSpans: true })
    .replace(/href="([a-z-]+)[.]md(#[^"]*)?"/g, (_, key, anchor) => {
      if (!docs.has(key)) throw new Error('Unknown document: ' + key);
      return 'href="' + route(key) + (anchor || '') + '"';
    })
    .replaceAll('src="images/', 'src="/docs/images/')
    .replaceAll('href="../.github/"', 'href="https://github.com/axxa-dev/Athena/tree/main/.github/"')
    .replaceAll('<table>', '<div class="scroll-table" tabindex="0"><table>').replaceAll('</table>', '</table></div>');
  const index = Array.from(docs, ([key, label]) => '<a href="' + route(key) + '"' +
    (key === slug ? ' aria-current="page"' : '') + '>' + label + '</a>').join('');
  page(route(slug), title, '<div class="manual"><aside><strong>Documentation</strong>' + index +
    '</aside><article class="prose">' + html + '</article></div>');
}
const apps = JSON.parse(readFileSync('site/apps.json', 'utf8'));
page('/apps/', 'Apps using Athena', '<div class="directory"><div class="eyebrow"><i></i> Curated directory</div>' +
  '<h1>Apps using <em>Athena</em></h1><p>Check which edition supports Athena and what access it needs before you grant permission.</p>' +
  '<label for="search">Search apps</label><input type="search" id="search" maxlength="120" placeholder="Name, platform or feature" disabled>' +
  '<div id="results" aria-live="polite">' + catalog(apps, '', 1) + '</div></div>', '<script type="module" src="/apps.js"></script>');
output('robots.txt', 'User-agent: *\nAllow: /\nSitemap: ' + origin + '/sitemap.xml\n');
output('sitemap.xml', '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">' +
  routes.map(url => '<url><loc>' + url + '</loc></url>').join('') + '</urlset>');
for (const entry of readdirSync(destination, { recursive: true, withFileTypes: true })) {
  if (entry.isDirectory()) continue;
  const name = relative(destination, join(entry.parentPath, entry.name)).replaceAll('\\', '/');
  if (!built.has(name) || !entry.isFile()) throw new Error('Unexpected public asset: ' + name);
}
console.log('Built ' + docs.size + ' guides and ' + apps.length + ' curated apps.');
