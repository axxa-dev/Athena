// Each entry places one transparent, painted lock on the original artboard. The
// portrait is never redrawn or sampled. Only the free ends sweep around their roots.
const figure = document.querySelector('.valkyrie');
const canvas = figure.querySelector('canvas');
const ctx = canvas.getContext('2d');
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const hair = new Image();
const tip = new Image();
const silhouette = new Image();
const roots = [[.67,.1], [.68,.08], [.55,.08], [.52,.89], [.89,.65], [.91,.56], [.06,.56], [.06,.54], [.06,.54]];
// Sprite, root x/y, span, resting angle, lift in degrees, lag in seconds, opacity.
const locks = [
  // Loose bangs and the wisps below the cheek.
  [0, 1065, 328, 117, 204,   8, -3.8, .21, .87],
  [1, 1045, 381,  65, 151,  10, -5.2, .40, .65],
  [2, 1048, 374,  59, 182, -10,  3.4, .62, .60],
  // Sweep from the opposite temple, under the metal wing.
  [7, 1173, 355, 168,  58,  25,  2.4, .18, .66],
  [8, 1241, 411, 195,  89,  14,  3.6, .39, .62],
  // Fine crown hairs and the two free curls above the wing.
  [4, 1266, 201, 188,  79,-22, -2.3, .17, .78],
  [5, 1320, 206, 154,  90, -7, -3.2, .32, .68],
  [3, 1438, 223, 204, 191, -5, -4.6, .52, .94],
  [3, 1393, 212, 102, 102, -9, -5.3, .31, .75],
  // Trailing locks have progressively more freedom away from the head.
  [6, 1441, 287, 274, 105, -11,  2.3, .25, .48],
  [8, 1426, 330, 326, 132,   6,  3.1, .55, .57],
  [7, 1443, 373, 242, 105,  17,  3.5, .76, .46],
  [6, 1419, 510, 305, 125, -17,  2.8, .44, .68],
];

let frame;
let visible = false;
function draw() {
  const clock = figure.getAnimations()[0];
  if (!clock) return;
  const t = clock.currentTime / 1000;
  const cell = hair.naturalWidth / 3;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  if (tip.naturalWidth && silhouette.naturalWidth) {
    figure.classList.add('free-end');
    const angle = -.15 * Math.sin((t - .62) * 2 * Math.PI / 9) + .05 * Math.sin(t * 1.53);
    ctx.globalAlpha = 1;
    ctx.translate(1081 - 920, 514);
    ctx.rotate(angle);
    ctx.drawImage(tip, -36, 0);
  }
  for (const [index, lock] of locks.entries()) {
    const [tile, x, y, w, h, angle, reach, lag, opacity] = lock;
    const [rx, ry] = roots[tile];
    // As the body falls, lighter ends stay up. A weaker, slower gust catches each lock
    // at a different moment. No spatial sine waves or displacement of the underlying head.
    const lift = Math.sin((t - lag) * 2 * Math.PI / 9);
    const gust = Math.sin(t * (1.04 + .043 * (index % 7)) + index * 2.4);
    const turn = (angle + reach * (lift + .35 * gust)) * Math.PI / 180;
    const c = Math.cos(turn), s = Math.sin(turn);
    ctx.setTransform(c, s, -s, c, x - 920, y);
    ctx.globalAlpha = opacity;
    ctx.drawImage(hair, tile % 3 * cell, Math.floor(tile / 3) * cell, cell, cell, -rx * w, -ry * h, w, h);
  }
  ctx.resetTransform();
  frame = requestAnimationFrame(draw);
}

function sync() {
  cancelAnimationFrame(frame);
  if (!visible || !ctx || reduced.matches || document.documentElement.classList.contains('paused')) return;
  if (!hair.src) hair.src = '/assets/tresses.webp';
  if (!tip.src && CSS.supports('mask-composite', 'exclude')) {
    tip.src = '/assets/loose-end.png';
    silhouette.src = '/assets/loose-end-mask.png';
  }
  if (hair.complete && hair.naturalWidth) frame = requestAnimationFrame(draw);
}

hair.addEventListener('load', sync);
reduced.addEventListener('change', sync);
new MutationObserver(sync).observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; sync(); }).observe(figure.closest('.art'));
