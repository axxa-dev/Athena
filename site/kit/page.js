// What every site does in the browser. app.js of a site imports what it needs and is built into one file.
export const reduced = matchMedia('(prefers-reduced-motion: reduce)');
export const root = document.documentElement;
const main = document.querySelector('#main');
let stopped = false;

// Starts the page. `turns`: the order in which the five pictures of the sign follow each other in the tab. `every`: how long
// each stays there, in milliseconds. `arrived`: called with the part that is now shown.
export function page({ turns = [0, 1, 2, 3, 4, 3, 2, 1], every = 420, arrived = () => {} } = {}) {
  const art = document.querySelector('.art');
  menu();
  motion(art);
  travel(part => { look(art); arrived(part); });
  // After everything that is seen.
  if (document.readyState === 'complete') sign(turns, every);
  else addEventListener('load', () => sign(turns, every), { once: true });
}

function menu() {
  const button = document.querySelector('.menu');
  const nav = document.querySelector('#nav');
  const show = open => {
    nav.classList.toggle('open', open);
    button.setAttribute('aria-expanded', String(open));
  };
  button.addEventListener('click', () => show(!nav.classList.contains('open')));
  nav.addEventListener('click', () => show(false));
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !nav.classList.contains('open')) return;
    show(false);
    button.focus();
  });
}

// Each address shows its own part of this document. A link writes the address and changes what is shown; nothing is loaded
// again but a document, when it is asked for. Back and forward do the same.
function travel(arrived) {
  const titles = JSON.parse(document.querySelector('#titles').textContent);
  const docs = document.querySelector('#docs');
  const named = (where, hash) => hash.length > 1 ? where.querySelector('#' + CSS.escape(decodeURIComponent(hash.slice(1)))) : null;
  let asked = 0;
  async function arrive(url) {
    const turn = ++asked;
    const path = url.pathname.replace(/\/?$/, '/');
    if (!titles[path]) return;
    const part = path.split('/')[1] || 'home';
    if (part === 'docs' && docs.dataset.page !== path) {
      const response = await fetch(path);
      if (!response.ok) throw new Error(path);
      const page = new DOMParser().parseFromString(await response.text(), 'text/html');
      if (turn !== asked) return;
      docs.replaceChildren(...page.querySelector('#docs').children);
      docs.dataset.page = path;
    }
    document.title = titles[path];
    document.body.dataset.at = part;
    for (const section of main.children) section.hidden = !section.dataset.on.split(' ').includes(part);
    for (const link of document.querySelectorAll('#nav a')) {
      if (link.getAttribute('href') === '/' + part + '/') link.setAttribute('aria-current', 'page');
      else link.removeAttribute('aria-current');
    }
    const place = part === 'docs' ? named(docs, url.hash) : null;
    if (place) place.scrollIntoView({ behavior: 'instant' });
    else {
      scrollTo({ top: 0, behavior: 'instant' });
      main.focus({ preventScroll: true });
    }
    arrived(part);
  }
  const go = url => arrive(url).catch(() => location.reload());
  main.tabIndex = -1;
  document.addEventListener('click', event => {
    const link = event.target.closest('a[href]');
    if (!link || event.defaultPrevented || event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    const url = new URL(link.href);
    if (url.origin !== location.origin) return;
    if (link.getAttribute('href').startsWith('#')) {
      event.preventDefault();
      const place = named(link.closest('.manual') ?? document, url.hash) ?? main;
      if (place === main) main.focus();
      return place.scrollIntoView({ behavior: reduced.matches ? 'instant' : 'smooth' });
    }
    if (!titles[url.pathname]) return;
    event.preventDefault();
    if (url.href !== location.href) history.pushState(null, '', url);
    go(url);
  });
  addEventListener('popstate', () => go(new URL(location.href)));
}

// The root says when things may move: `paused` while the page is hidden, after Pause, or if less motion is asked for;
// `unseen` while the picture is scrolled away. No IntersectionObserver: while one waits, Chromium wakes this thread at every
// frame in which something turns.
const state = () => root.classList.toggle('paused', stopped || document.hidden || reduced.matches);
const look = art => art && root.classList.toggle('unseen', document.body.dataset.at !== 'home' || scrollY >= art.offsetHeight * .95);
export const moves = () => !root.classList.contains('paused') && !root.classList.contains('unseen');
// Called now, and whenever things start or stop moving.
export function moving(react) {
  let last;
  const see = () => { if (moves() !== last) react(last = moves()); };
  new MutationObserver(see).observe(root, { attributes: true, attributeFilter: ['class'] });
  see();
}
function motion(art) {
  const button = document.querySelector('#motion');
  button?.addEventListener('click', () => {
    stopped = !stopped;
    button.title = (stopped ? 'Resume' : 'Pause') + ' background animation';
    button.setAttribute('aria-label', button.title);
    button.querySelector('path').setAttribute('d', stopped ? 'M4 2l9 6-9 6Z' : 'M5 2v12M11 2v12');
    state();
  });
  reduced.addEventListener('change', state);
  document.addEventListener('visibilitychange', state);
  addEventListener('scroll', () => look(art), { passive: true });
  state();
  look(art);
}

// The sign moves in the tab too, also while another tab is in front. Some browsers stop an animated SVG there, so it is five
// pictures. They are kept here, and nothing is asked for each time.
async function sign(turns, every) {
  try {
    const pictures = await Promise.all(['/assets/tab-0.png', '/assets/tab-1.png', '/assets/tab-2.png', '/assets/tab-3.png', '/assets/tab-4.png'].map(async file => {
      const reader = new FileReader();
      reader.readAsDataURL(await (await fetch(file, { priority: 'low' })).blob());
      await new Promise((done, failed) => { reader.onload = done; reader.onerror = failed; });
      return reader.result;
    }));
    // One icon only, or a browser may go on showing another of them.
    const icon = document.createElement('link');
    icon.rel = 'icon';
    icon.type = 'image/png';
    icon.href = pictures[turns[0]];
    document.querySelectorAll('link[rel="icon"]').forEach(other => other.remove());
    document.head.append(icon);
    let turn = 0;
    // A page in the background may not count this often; a worker may.
    const clock = new Worker('/ticks.js');
    clock.onmessage = () => { if (!stopped && !reduced.matches) icon.href = pictures[turns[turn = (turn + 1) % turns.length]]; };
    clock.postMessage(every);
  } catch {
    // The icon that is there stays.
  }
}

// Shows an element whole: not a part of a picture, nor one of its pictures before the other. Gives a promise for that moment.
export async function whole(element) {
  const pictures = [...element.querySelectorAll('img')];
  if (pictures.every(picture => picture.complete)) return;
  element.classList.add('coming');
  await Promise.allSettled(pictures.map(picture => picture.decode()));
  element.classList.remove('coming');
}
// A picture that is not in the page, ready to be drawn.
export async function picture(source) {
  const image = new Image();
  image.src = source;
  await image.decode();
  return image;
}

// How many stars the project has. The star stays without a number if that is not known.
export async function stars() {
  try {
    const { stars } = await (await fetch('/api/stars', { priority: 'low' })).json();
    if (!Number.isSafeInteger(stars) || stars < 0) return;
    const badge = document.querySelector('#stars');
    badge.textContent = '★ ' + new Intl.NumberFormat('en', { notation: 'compact' }).format(stars);
    badge.setAttribute('aria-label', stars + (stars === 1 ? ' star' : ' stars'));
  } catch {
    // Nothing to say.
  }
}
