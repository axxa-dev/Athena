// Bun 1.4 or later. Writes a site described with parts.js to the folder wrangler.jsonc publishes. It takes nothing from the
// network. This folder is a copy: change it in site-kit and run `bun kit.js update`.
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { escape, mark } from './parts.js';

const kit = import.meta.dir;
const policy = { 'default-src': "'none'", 'script-src': "'self'", 'style-src': "'self'", 'img-src': "'self' data:", 'font-src': "'self'",
  'connect-src': "'self'", 'base-uri': "'none'", 'form-action': "'none'", 'frame-ancestors': "'none'" };

// `more` may write further files. It gets { output, text, linked, metadata }.
export async function build(site, more) {
  const wrangler = Bun.JSONC.parse(readFileSync('wrangler.jsonc', 'utf8'));
  const { name, pages, docs = [], image } = site;
  const origin = 'https://' + wrangler.routes[0].pattern;
  const destination = wrangler.assets.directory;

  const written = new Set();
  function output(path, content) {
    const file = join(destination, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, content);
    written.add(file);
  }
  const text = path => readFileSync(path, 'utf8').replaceAll('{{name}}', name).replaceAll('{{origin}}', origin);

  /* ---------- files ---------- */

  // Every script is one file with all it imports. The style of the kit comes before the one of the site.
  const made = new Map();
  const scripts = await Bun.build({ entrypoints: ['site/app.js'], target: 'browser', format: 'iife', minify: true });
  if (!scripts.success) throw new AggregateError(scripts.logs, 'app.js was not built');
  made.set('/app.js', await scripts.outputs[0].text());
  made.set('/ticks.js', readFileSync(join(kit, 'ticks.js'), 'utf8'));
  made.set('/style.css', (readFileSync(join(kit, 'base.css'), 'utf8') + text('site/style.css')).replace(/\/\*[^]*?\*\//g, '').replace(/\n\s*/g, '\n'));

  // A file is published because a page, the style or a script refers to it, and its address carries the hash of its content,
  // so it is kept for ever and is never an old one. What nothing refers to is not published.
  const published = new Map();
  function publish(path) {
    if (!published.has(path)) {
      const source = path.startsWith('/assets/') ? path.replace('/assets/', 'assets/site/') : path.startsWith('/docs/') ? path.slice(1) : 'site' + path;
      const content = made.has(path) ? linked(made.get(path)) : readFileSync(source);
      output(path.slice(1), content);
      published.set(path, path + '?v=' + Bun.hash(content).toString(36).slice(0, 8));
    }
    return published.get(path);
  }
  // An address counts where it is a value: after a quote, a bracket or, in a srcset, a comma. `?inline` puts a small picture
  // into the file itself, for what must be there in the same moment, as a mask.
  function linked(source) {
    return source.replace(/(?<=["'`(]|,\s)\/((?:assets|docs\/images)\/[\w-]+\.\w+|style\.css|app\.js|ticks\.js|favicon\.ico)(\?inline)?(?=["'`)\s])/g, (_, path, inline) => {
      if (!inline) return publish('/' + path);
      const file = path.replace('assets/', 'assets/site/');
      return 'data:' + Bun.file(file).type + ';base64,' + readFileSync(file).toString('base64');
    });
  }

  /* ---------- pages ---------- */

  const listed = [];
  function metadata(route, title, description, open = true) {
    const url = origin + route, picture = origin + publish('/assets/social.jpg');
    const meta = (key, value, attribute = 'name') => '<meta ' + attribute + '="' + key + '" content="' + escape(value) + '">';
    if (open) listed.push(url);
    return [
      '<title>' + escape(title) + '</title>', meta('description', description), meta('theme-color', '#000000'),
      open ? '<link rel="canonical" href="' + url + '">' : meta('robots', 'noindex'),
      '<link rel="icon" sizes="16x16 32x32 48x48" href="/favicon.ico">',
      '<link rel="icon" type="image/svg+xml" sizes="any" href="/assets/favicon.svg">',
      '<link rel="apple-touch-icon" sizes="180x180" href="/assets/icon.png">',
      ...Object.entries({ title, description, url, type: 'website', site_name: name, locale: 'en_US', image: picture, 'image:type': 'image/jpeg',
        'image:width': image.width, 'image:height': image.height, 'image:alt': image.alt }).map(([key, value]) => meta('og:' + key, value, 'property')),
      meta('twitter:card', 'summary_large_image'),
    ].join('\n  ');
  }
  const head = (meta, scripts = '') => '<!doctype html>\n<html lang="en">\n<head>\n  <meta charset="utf-8">\n  <meta name="viewport" content="width=device-width, initial-scale=1">\n  ' + meta +
    '\n  <link rel="preload" as="font" href="/assets/display.woff2" type="font/woff2" crossorigin>\n  <link rel="stylesheet" href="/style.css">' + scripts + '\n</head>\n';

  // The documents. Only the ones named by the site are published.
  const address = new Map(docs.map(doc => [doc.file, '/docs/' + (doc.slug ? doc.slug + '/' : '')]));
  function manual(doc) {
    const html = Bun.markdown.html(readFileSync('docs/' + doc.file + '.md', 'utf8').replaceAll('{{name}}', name).replaceAll(origin + '/', '/'), { headings: { ids: true }, noHtmlBlocks: true, noHtmlSpans: true })
      // A link to a document that is not published goes where the site says, or is its words alone.
      .replace(/<a href="([^"]*)"([^>]*)>([^]*?)<\/a>/g, (all, href, rest, words) => {
        if (/^(https?:|mailto:|[/#])/.test(href)) return all;
        const [path, anchor] = href.split('#');
        const place = address.get(join(dirname(doc.file), path).replace(/\.md$/, '')) ?? site.elsewhere?.(href);
        return place ? '<a href="' + place + (anchor ? '#' + anchor : '') + '"' + rest + '>' + words + '</a>' : words;
      })
      .replace(/<img src="images\//g, '<img loading="lazy" src="/docs/images/')
      .replaceAll('<table>', '<div class="scroll-table" tabindex="0"><table>').replaceAll('</table>', '</table></div>');
    const list = docs.map(other => '<a href="' + address.get(other.file) + '"' + (other === doc ? ' aria-current="page"' : '') + '>' + escape(other.title) + '</a>').join('');
    return '<div class="manual"><aside><strong>Docs</strong>' + list + '</aside><article class="prose">' + html + '</article></div>';
  }

  // One document is sent at every address, set to the part asked for, so it is right from the first moment, also without
  // scripts; page.js then changes the part and loads nothing again. The first page names what it shows, in order: sections
  // of its own, and the ids of sections of other pages.
  const part = route => route.split('/')[1] || 'home';
  const sections = new Map();
  const home = pages.find(page => page.at === '/');
  const own = pages.flatMap(page => page.sections.filter(section => typeof section !== 'string').map(section => ({ ...section, on: new Set([part(page.at)]) })));
  for (const wanted of home.sections) {
    const section = own.find(section => section.id === (wanted.id ?? wanted));
    if (!section) throw new Error('The first page names a section that is not there: ' + wanted);
    section.on.add('home');
    sections.set(section.id, section);
  }
  for (const section of own) if (!sections.has(section.id)) sections.set(section.id, section);
  if (sections.size !== own.length) throw new Error('Two sections have the same id');

  const views = pages.map(page => ({ route: page.at, title: page.title, description: page.description }));
  if (docs.length) {
    for (const doc of docs) views.push({ route: address.get(doc.file), title: doc.title, description: doc.description, doc });
    if (!views.some(view => view.route === '/docs/')) views.push({ route: '/docs/', title: 'Docs', description: site.manual, doc: docs[0] });
  }
  for (const view of views) {
    if (!view.title || !view.description) throw new Error('Without a title or a description: ' + view.route);
    if (view.route !== '/') view.title += ' — ' + name;
  }
  const titles = '\n  <script type="application/json" id="titles">' + JSON.stringify(Object.fromEntries(views.map(view => [view.route, view.title]))).replaceAll('<', '\\u003c') + '</script>';
  // The same at the foot of every site. A page that a site does not have is left out.
  if (!site.support) throw new Error('Say where support is: support');
  const has = at => pages.some(page => page.at === at);
  const foot = [has('/license/') && ['/license/', 'Open source · Apache-2.0'], [site.support, 'Support ↗'], has('/security/') && ['/security/', 'Security'], ['/llms.txt', 'llms.txt'], ['#top', 'Back to top ↑']]
    .filter(Boolean).map(([to, words]) => '<a href="' + escape(to) + '">' + words + '</a>').join('\n    ');
  const menu = [...pages.filter(page => page.nav).map(page => [page.at, page.nav])];
  if (docs.length) menu.splice(site.docsAt ?? menu.length, 0, ['/docs/', 'Docs']);

  function show({ id, kind, on, html, tag = 'section', label }, now) {
    const seen = on.has(now);
    // A browser loads the pictures of a hidden part too, unless they may wait.
    const inside = seen || now === 'home' ? html : html.replace(/<img (?![^>]*loading=)/g, '<img loading="lazy" ');
    return '    <' + tag + ' id="' + id + '" class="' + kind + '" data-on="' + [...on].join(' ') + '"' + (label ? ' aria-labelledby="' + label + '"' : '') + (seen ? '' : ' hidden') + '>\n' + inside + '\n    </' + tag + '>\n';
  }
  for (const { route, title, description, doc } of views) {
    const now = part(route);
    const links = menu.map(([to, words]) => '<a href="' + to + '"' + (part(to) === now ? ' aria-current="page"' : '') + '>' + words + '</a>').join('');
    let body = [...sections.values()].map(section => show(section, now)).join('');
    if (docs.length) body += '    <section id="docs" class="wrap chapter" data-on="docs" data-page="' + (doc ? route : '/docs/') + '"' + (now === 'docs' ? '' : ' hidden') + '>\n' + manual(doc ?? docs[0]) + '\n    </section>\n';
    output(route.slice(1) + 'index.html', linked(head(metadata(route, title, description) + titles, '\n  <script src="/app.js" defer fetchpriority="high"></script>') +
      '<body data-at="' + now + '">\n  <a class="skip" href="#main">Skip to content</a>\n  <header class="wrap" id="top">\n    <a class="brand" href="/">' + (site.sign ?? mark(40)) + name + '</a>\n    <nav id="nav" aria-label="Main">' + links + '</nav>\n    ' +
      (site.badge ?? '<span></span>') + '\n    <button class="menu" aria-label="Toggle navigation" aria-controls="nav" aria-expanded="false">Menu</button>\n  </header>\n  <main id="main">\n' + body +
      '  </main>\n  <footer class="wrap">\n    <a class="brand" href="/">' + mark(32) + name + '</a>\n    ' + foot + '\n  </footer>\n</body>\n</html>\n'));
  }
  output('404.html', linked(head(metadata('/404', 'Nothing here — ' + name, 'There is nothing at this address.', false)) +
    '<body>\n  <main class="wrap chapter lost">\n    <h1>There is nothing <em>at this address</em></h1>\n    <p>It may have moved, or it never was.</p>\n    <a class="text-link" href="/">To the first page →</a>\n  </main>\n</body>\n</html>\n'));

  /* ---------- for machines ---------- */

  if (more) await more({ output, text, linked, metadata });
  publish('/assets/display-OFL.txt');
  const forever = '\n  Cache-Control: public, max-age=31536000, immutable\n';
  output('_headers', '/*\n  X-Content-Type-Options: nosniff\n  Referrer-Policy: no-referrer\n  Cross-Origin-Opener-Policy: same-origin\n  Content-Security-Policy: ' +
    Object.entries({ ...policy, ...site.policy }).map(rule => rule.join(' ')).join('; ') +
    '\n  Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=(), serial=(), hid=(), midi=(), display-capture=()\n\n' +
    ['/assets/*', '/docs/images/*', '/style.css', '/app.js', '/ticks.js'].map(path => path + forever).join('') + (site.headers ?? ''));
  output('llms.txt', text('site/llms.txt'));
  output('robots.txt', 'User-agent: *\nAllow: /\nSitemap: ' + origin + '/sitemap.xml\n');
  output('sitemap.xml', '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">' + listed.map(url => '<url><loc>' + url + '</loc></url>').join('') + '</urlset>\n');

  // What an earlier build left behind goes last, so that a server showing the folder is never without its files.
  for (const entry of readdirSync(destination, { recursive: true, withFileTypes: true })) {
    const file = join(entry.parentPath, entry.name);
    if (entry.isFile() && !written.has(file)) rmSync(file);
  }
  for (const file of written) if (/\.(html|css|js|txt|xml)$/.test(file) && /\{\{\w+\}\}/.test(readFileSync(file, 'utf8'))) throw new Error('Not filled in: ' + basename(file));
  console.log('Built ' + destination + ': ' + listed.length + ' pages and ' + published.size + ' files they refer to.');
}
