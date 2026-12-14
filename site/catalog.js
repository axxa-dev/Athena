// Use the very same page selection for a direct link, a search and the static first page.
export function catalog(apps, query, requestedPage) {
  const term = query.trim().toLowerCase();
  const matches = term ? apps.filter(app =>
    [app.name, app.edition, app.description].some(value => value.toLowerCase().includes(term))) : apps;
  const size = 12;
  const pages = Math.ceil(matches.length / size);
  const page = Math.max(1, Math.min(Number.parseInt(requestedPage, 10) || 1, pages));
  const items = matches.slice((page - 1) * size, page * size);
  const link = (n, label) => {
    const params = new URLSearchParams();
    if (term) params.set('q', query);
    params.set('page', n);
    return '<a class="text-link" href="/apps/?' + params + '">' + label + '</a>';
  };
  const escape = value => value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
  const cards = items.map(app => {
    const url = new URL(app.url);
    if (url.protocol !== 'https:') throw new Error('App links must use HTTPS');
    return '<li><div class="app-title"><h3>' + escape(app.name) + '</h3></div><span>' + escape(app.edition) +
      '</span><p>' + escape(app.description) + '</p><a class="text-link" href="' + escape(url.href) + '">Explore ' + escape(app.name) + ' ↗</a></li>';
  });
  if (!cards.length) return '<p>No matching apps. <a class="text-link" href="/apps/">Clear search</a></p>';
  const nav = pages > 1 ? '<div class="pager">' + (page > 1 ? link(page - 1, '← Previous') : '') +
    '<span>Page ' + page + ' of ' + pages + '</span>' + (page < pages ? link(page + 1, 'Next →') : '') + '</div>' : '';
  return '<ul class="apps">' + cards.join('') + '</ul>' + nav;
}
