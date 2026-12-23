// The picture of the first page. The portrait comes first and whole; what only moves around it is asked for after it, so it
// never waits for them, and nothing of it is shown alone.
import { moving, picture, whole } from './kit/page.js';

const figure = document.querySelector('.valkyrie');
const shown = whole(figure.querySelector('picture'));

/* ---------- clouds ---------- */

// Each moving cloud is one of six painted silhouettes of the same picture. It changes only while it is not seen.
const between = (low, high) => low + Math.random() * (high - low);
async function clouds() {
  await picture('/assets/cloud.webp');
  const sky = document.querySelector('.clouds');
  const active = new Set();
  for (const [lane, altitude] of [180, 400, 625].entries()) {
    const cloud = document.createElement('i');
    const period = between(39, 49) - lane * 8;
    cloud.style.setProperty('--period', period + 's');
    cloud.style.setProperty('--phase', -(.2 + lane * .26) * period + 's');
    let previous;
    function vary() {
      const free = [0, 1, 2, 3, 4, 5].filter(shape => !active.has(shape));
      const shape = free[Math.floor(Math.random() * free.length)];
      active.delete(previous);
      active.add(previous = shape);
      const width = between(470, 690) + lane * 82;
      const height = width * between(.52, .84);
      // Places are parts of the artboard, 1672 by 941.
      cloud.style.width = width / 16.72 + '%';
      cloud.style.height = height / 9.41 + '%';
      cloud.style.left = (890 - width / 2 + between(-48, 48)) / 16.72 + '%';
      cloud.style.top = (altitude - height / 2 + between(-64, 64)) / 9.41 + '%';
      cloud.style.backgroundPosition = shape % 3 * 50 + '% ' + Math.floor(shape / 3) * 100 + '%';
      cloud.style.setProperty('--density', between(.24, .45));
    }
    vary();
    cloud.addEventListener('animationiteration', vary);
    sky.append(cloud);
  }
}

/* ---------- hair ---------- */

// Each entry places one transparent, painted lock on the original artboard. The portrait is never redrawn or sampled. Only
// the free ends sweep around their roots.
const roots = [[.67, .1], [.68, .08], [.55, .08], [.52, .89], [.89, .65], [.91, .56], [.06, .56], [.06, .54], [.06, .54]];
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
  [4, 1266, 201, 188,  79, -22, -2.3, .17, .78],
  [5, 1320, 206, 154,  90,  -7, -3.2, .32, .68],
  [3, 1438, 223, 204, 191,  -5, -4.6, .52, .94],
  [3, 1393, 212, 102, 102,  -9, -5.3, .31, .75],
  // Trailing locks have progressively more freedom away from the head.
  [6, 1441, 287, 274, 105, -11,  2.3, .25, .48],
  [8, 1426, 330, 326, 132,   6,  3.1, .55, .57],
  [7, 1443, 373, 242, 105,  17,  3.5, .76, .46],
  [6, 1419, 510, 305, 125, -17,  2.8, .44, .68],
];

async function hair() {
  const ctx = figure.querySelector('canvas').getContext('2d');
  // The loose end under her chin is painted in the portrait. The style sheet cuts it out there while this copy moves.
  const cuts = CSS.supports('mask-composite', 'exclude');
  const [tresses, tip] = await Promise.all([picture('/assets/tresses.webp'), cuts && picture('/assets/loose-end.png')]);
  // Every lock is brought to its size once, not at each frame.
  const cell = tresses.naturalWidth / 3;
  const sprites = locks.map(([tile, , , w, h]) => {
    const sprite = document.createElement('canvas');
    sprite.width = w * 1.5;
    sprite.height = h * 1.5;
    const pen = sprite.getContext('2d');
    pen.imageSmoothingQuality = 'high';
    pen.drawImage(tresses, tile % 3 * cell, Math.floor(tile / 3) * cell, cell, cell, 0, 0, sprite.width, sprite.height);
    return sprite;
  });
  // She floats by the same clock.
  const clock = figure.getAnimations()[0];
  // Hair this slow needs no more than 30 pictures a second, and between them this thread sleeps.
  let frame, rest;
  const next = () => { frame = requestAnimationFrame(draw); };
  function draw() {
    rest = setTimeout(next, 24);
    const t = clock.currentTime / 1000;
    ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
    if (tip) {
      const angle = -.15 * Math.sin((t - .62) * 2 * Math.PI / 9) + .05 * Math.sin(t * 1.53);
      ctx.globalAlpha = 1;
      ctx.translate(1081 - 920, 514);
      ctx.rotate(angle);
      ctx.drawImage(tip, -36, 0);
    }
    for (const [index, [tile, x, y, w, h, angle, reach, lag, opacity]] of locks.entries()) {
      const [rx, ry] = roots[tile];
      // As the body falls, lighter ends stay up. A weaker, slower gust catches each lock at a different moment.
      const lift = Math.sin((t - lag) * 2 * Math.PI / 9);
      const gust = Math.sin(t * (1.04 + .043 * (index % 7)) + index * 2.4);
      const turn = (angle + reach * (lift + .35 * gust)) * Math.PI / 180;
      const c = Math.cos(turn), s = Math.sin(turn);
      ctx.setTransform(c, s, -s, c, x - 920, y);
      ctx.globalAlpha = opacity;
      ctx.drawImage(sprites[index], -rx * w, -ry * h, w, h);
    }
    ctx.resetTransform();
    figure.classList.add('alive');
    if (tip) figure.classList.add('free-end');
  }
  moving(now => {
    cancelAnimationFrame(frame);
    clearTimeout(rest);
    if (now) next();
  });
}

// Without motion there are no clouds and no hair of their own, and nothing is asked for.
shown.then(() => {
  let begun = false;
  moving(now => {
    if (!now || begun) return;
    begun = true;
    clouds().catch(() => {});
    hair().catch(() => {});
  });
});
