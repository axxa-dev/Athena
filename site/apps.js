import { catalog } from './catalog.js';

const input = document.querySelector('#search');
const results = document.querySelector('#results');
const params = new URLSearchParams(location.search);
input.value = params.get('q') || '';
try {
  const response = await fetch('/apps.json');
  if (!response.ok) throw new Error();
  const apps = await response.json();
  const render = page => { results.innerHTML = catalog(apps, input.value, page); };
  render(params.get('page'));
  input.disabled = false;
  input.addEventListener('input', () => {
    const url = new URL(location.href);
    url.search = '';
    if (input.value) url.searchParams.set('q', input.value);
    history.replaceState(null, '', url);
    render(1);
  });
} catch {
  input.placeholder = 'Search unavailable. Showing the first page.';
}
