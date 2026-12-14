// Static files are served first. Keep GitHub requests off the visitor's browser.
const repo = 'axxa-dev/Athena';

async function starCount() {
  const headers = { 'User-Agent': 'Athena-website' };
  try {
    const response = await fetch('https://api.github.com/repos/' + repo, {
      headers: { ...headers, Accept: 'application/vnd.github+json' }, signal: AbortSignal.timeout(4000),
    });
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

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.pathname !== '/api/stars') return new Response('Not found', { status: 404 });
    if (request.method !== 'GET') return new Response(null, { status: 405, headers: { Allow: 'GET' } });
    url.search = '';
    const cache = caches.default;
    const saved = await cache.match(url.href);
    if (saved) return saved;
    try {
      const stars = await starCount();
      if (Number.isSafeInteger(stars) && stars >= 0) {
        const response = Response.json({ stars }, { headers: { 'Cache-Control': 'public, max-age=600' } });
        ctx.waitUntil(cache.put(url.href, response.clone()));
        return response;
      }
    } catch {
      // The header still offers the star link when neither source can be verified.
    }
    return new Response(null, { status: 503, headers: { 'Cache-Control': 'no-store' } });
  },
};
