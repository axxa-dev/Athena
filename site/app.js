// Stay on this origin. Keep the star without a count if GitHub is unavailable.
fetch('/api/stars').then(async response => {
  if (!response.ok) return;
  const { stars } = await response.json();
  if (!Number.isSafeInteger(stars) || stars < 0) return;
  const badge = document.querySelector('#stars');
  badge.textContent = '★ ' + new Intl.NumberFormat('en', { notation: 'compact' }).format(stars);
  badge.setAttribute('aria-label', stars + (stars === 1 ? ' star' : ' stars'));
}).catch(() => {});

const menu = document.querySelector('.menu');
const nav = document.querySelector('nav');
function showMenu(open) {
  nav.classList.toggle('open', open);
  menu.setAttribute('aria-expanded', String(open));
}
menu.addEventListener('click', () => showMenu(!nav.classList.contains('open')));
nav.addEventListener('click', () => showMenu(false));
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && nav.classList.contains('open')) {
    showMenu(false);
    menu.focus();
  }
});

// Some browsers freeze animated SVGs in tabs. Use a short sequence of local raster
// frames there instead, without a render loop or any third-party badge service.
const motion = document.querySelector('#motion');
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const favicon = document.querySelector('link[rel="icon"][type="image/svg+xml"]');
const still = favicon.href;
const revision = new URL(still).search;
const frames = [0, 1, 2, 3, 4, 3, 2, 1];
let index = 0;
let timer;
let stopped = false;
function syncMotion() {
  clearInterval(timer);
  const paused = stopped || document.hidden || reduced.matches;
  document.documentElement.classList.toggle('paused', paused);
  if (paused) {
    favicon.type = 'image/svg+xml';
    favicon.href = still;
  } else {
    const advance = () => {
      favicon.type = 'image/png';
      favicon.href = '/assets/wing-' + frames[index] + '.png' + revision;
      index = (index + 1) % frames.length;
    };
    advance();
    timer = setInterval(advance, 420);
  }
}
motion?.addEventListener('click', () => {
  stopped = !stopped;
  motion.title = stopped ? 'Resume animation' : 'Pause animation';
  motion.setAttribute('aria-label', motion.title);
  motion.querySelector('path').setAttribute('d', stopped ? 'M4 2l9 6-9 6Z' : 'M5 2v12M11 2v12');
  syncMotion();
});
reduced.addEventListener('change', syncMotion);
document.addEventListener('visibilitychange', syncMotion);
syncMotion();
