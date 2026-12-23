// The server of a site. Files are served before this runs, so what arrives here is not the exact name of one. Nothing
// redirects: a page is answered where it is asked for, with or without the last slash, and anything else gets the page that
// says so. With `repo`, /api/stars tells how many stars it has.
const FRESH = 10 * 60, KEPT = 7 * 24 * 60 * 60;

export function site({ repo } = {}) {
  return {
    async fetch(request, env, ctx) {
      const { pathname } = new URL(request.url);
      if (request.method !== 'GET' && request.method !== 'HEAD') return new Response(null, { status: 405, headers: { Allow: 'GET, HEAD' } });
      if (repo && pathname === '/api/stars') return stars(repo, request.url, ctx);
      const ask = name => env.FILES.fetch(new URL(name, request.url), { method: request.method, headers: request.headers });
      const page = await ask(pathname.replace(/\/?$/, '/index.html'));
      if (page.status !== 404) return page;
      const lost = await env.FILES.fetch(new URL('/404.html', request.url), { method: request.method });
      return new Response(lost.body, { status: 404, headers: lost.headers });
    },
  };
}

// The last known number is answered at once, whatever its age, and a new one is fetched after the answer: a visitor waits for
// GitHub only if this place never knew it.
async function stars(repo, url, ctx) {
  const key = new URL('/api/stars', url).href;
  const cache = caches.default;
  const saved = await cache.match(key);
  const renew = async () => {
    const count = await counted(repo).catch(() => null);
    if (!Number.isSafeInteger(count) || count < 0) return null;
    await cache.put(key, Response.json({ stars: count, at: Date.now() }, { headers: { 'Cache-Control': 'public, max-age=' + KEPT } }));
    return count;
  };
  let known = null;
  if (saved) {
    const { stars, at } = await saved.json();
    known = stars;
    if (!(Date.now() - at < FRESH * 1000)) ctx.waitUntil(renew());
  } else known = await renew();
  if (known === null) return new Response(null, { status: 503, headers: { 'Cache-Control': 'no-store' } });
  return Response.json({ stars: known }, { headers: { 'Cache-Control': 'public, max-age=' + FRESH } });
}

async function counted(repo) {
  const headers = { 'User-Agent': 'axxa-website' };
  try {
    const response = await fetch('https://api.github.com/repos/' + repo, { headers: { ...headers, Accept: 'application/vnd.github+json' }, signal: AbortSignal.timeout(4000) });
    if (response.ok) {
      const { stargazers_count: count } = await response.json();
      if (Number.isSafeInteger(count) && count >= 0) return count;
    }
  } catch {
    // The anonymous API can be unavailable even while the public repository page works.
  }
  const page = await fetch('https://github.com/' + repo, { headers, signal: AbortSignal.timeout(4000) });
  if (!page.ok) return null;
  // Only accept the repository's own structured sidebar, never a number from the README.
  const embedded = (await page.text()).match(/<script\b[^>]*data-target="react-app\.embeddedData"[^>]*>([^<]+)<\/script>/);
  if (!embedded) return null;
  const sidebar = JSON.parse(embedded[1]).payload?.sidebarAbout;
  if (sidebar?.stargazersPath !== '/' + repo + '/stargazers') return null;
  return sidebar.stargazerCount;
}
