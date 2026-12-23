// The search of the apps. The address follows it only where the page is about it.
import apps from './apps.json';
import { catalog } from './catalog.js';

const input = document.querySelector('#search');
const results = document.querySelector('#results');
const show = page => { results.innerHTML = catalog(apps, input.value, page); };

if (location.pathname.startsWith('/apps')) {
  const asked = new URLSearchParams(location.search);
  input.value = asked.get('q') || '';
  if (asked.size) show(asked.get('page'));
}
input.disabled = false;
input.addEventListener('input', () => {
  const url = new URL(location.href);
  url.search = '';
  if (input.value) url.searchParams.set('q', input.value);
  history.replaceState(null, '', url);
  show(1);
});
// The pages of the list turn in their place.
results.addEventListener('click', event => {
  const link = event.target.closest('a[href^="/apps/"]');
  if (!link || event.ctrlKey || event.metaKey || event.shiftKey) return;
  event.preventDefault();
  const wanted = new URL(link.href).searchParams;
  input.value = wanted.get('q') || '';
  show(wanted.get('page'));
});
