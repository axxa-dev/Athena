// The architecture map: what runs, what crosses between, and the way of an action through it. Drawn when the site is
// built; site/map.js only chooses what is lit. Idea and look: the map of Peersus, after Floorplan.
//
// What it says of the code is checked here: a part names its file, and the board of the crates is read from their manifests.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { escape } from './kit/parts.js';

const github = 'https://github.com/axxa-dev/Athena/tree/main/';

// Colours of the lines: `wire` is encrypted between devices, `local` stays on one, `ask` is a question of permission.
const KINDS = { wire: 'Between devices, encrypted', local: 'On one device', ask: 'Asks for permission', relay: 'Relay, when no direct path' };

const boards = [
  {
    id: 'overview', name: 'Overview', title: 'How Athena fits together',
    text: 'Two devices you own, one encrypted connection. The device that is reached decides, each time, what the other may do.',
    cards: [
      { id: 'you', at: [0, 0], name: 'athena and window', group: 'Your computer', path: 'crates/athena-desktop', text: 'What you type or press. They ask the service and show its answer.' },
      { id: 'tools', at: [0, 1], name: 'adb, scrcpy, Studio', group: 'Your computer', path: 'crates/athena-app/src/adb.rs', text: 'Your tools, unchanged. They see the phone at a local port.' },
      { id: 'service', at: [1, 0], name: 'Service', group: 'Your computer', path: 'crates/athena-app', text: 'Holds the key, the known devices and the network, also after the window closes.' },
      { id: 'relay', at: [1, 1], name: 'Relay', group: 'Between them', path: 'crates/athena-net', text: 'Carries sealed traffic only while no direct path is found. It cannot read it.' },
      { id: 'host', at: [2, 0], name: 'Host', group: 'The device you reach', path: 'crates/athena-net/src/host.rs', text: 'Checks who calls and what they may do, then opens ADB or a shell.' },
      { id: 'shell', at: [2, 1], name: 'Shell of a computer', group: 'The device you reach', path: 'crates/athena-net', text: 'A terminal as the person who hosts, much like the one ssh gives.' },
      { id: 'apps', at: [0, 2], name: 'Apps you allow', group: 'On the phone', path: 'android/api', text: 'Made for Athena, Shizuku or Stellar. Each one asks first.' },
      { id: 'privileged', at: [1, 2], name: 'Privileged process', group: 'On the phone', path: 'android/app/src/main/java/ro/athena', text: 'Does what an app was allowed, with the rights of ADB.' },
      { id: 'adbd', at: [2, 2], name: 'ADB of the phone', group: 'On the phone', path: 'crates/athena-adb', text: 'The phone’s own debugging service. It listens on the phone alone.' },
    ],
    lines: [
      ['you', 'service', 'local', 'Commands'], ['tools', 'service', 'local', 'Local port'], ['service', 'host', 'wire', 'Direct'],
      ['service', 'relay', 'relay', 'Sealed'], ['relay', 'host', 'relay', 'Sealed'], ['host', 'shell', 'local', 'Terminal'],
      ['host', 'adbd', 'local', 'ADB'], ['apps', 'privileged', 'ask', 'Asks'], ['privileged', 'adbd', 'local', 'Started by'],
    ],
  },
  {
    id: 'permission', name: 'Permission', title: 'Who may do what',
    text: 'Nothing is allowed until its owner says so. A permission is who, what and until when; when it ends, everything opened through it closes.',
    cards: [
      { id: 'device', at: [0, 0], name: 'A paired device', group: 'Who asks', path: 'crates/athena-api', text: 'Known by its key, which the handshake proves. Its name is only what it says of itself.' },
      { id: 'app', at: [0, 1], name: 'An app', group: 'Who asks', path: 'android/api', text: 'Known by user, package and signing certificate. Signed by another, it is another.' },
      { id: 'extension', at: [0, 2], name: 'An extension', group: 'Who asks', path: 'crates/athena-plugin-api', text: 'Allowed for one device at a time, for what it declared.' },
      { id: 'table', at: [1, 1], name: 'Table of permissions', group: 'Who decides', path: 'crates/athena-core', text: 'Who, what, until when. Looked at on arrival, on every change and when time runs out.' },
      { id: 'person', at: [1, 0], name: 'You', group: 'Who decides', path: 'crates/athena-view', text: 'Allow for an hour, until you take it back, or refuse.' },
      { id: 'disk', at: [1, 2], name: 'On disk first', group: 'Who decides', path: 'crates/athena-net/src/store.rs', text: 'A change is written down before it counts. A damaged file is never replaced.' },
      { id: 'open', at: [2, 0], name: 'Allowed', group: 'What follows', path: 'crates/athena-net/src/host.rs', text: 'ADB, a shell or the privileged service: only the one that was allowed.' },
      { id: 'cut', at: [2, 1], name: 'Ended', group: 'What follows', path: 'crates/athena-net/src/host.rs', text: 'Taken back or out of time: the connection closes, with all that ran on it.' },
      { id: 'log', at: [2, 2], name: 'History', group: 'What follows', path: 'crates/athena-core', text: 'Who and when. Never the line of a command.' },
    ],
    lines: [
      ['device', 'table', 'ask', 'Key'], ['app', 'table', 'ask', 'Certificate'], ['extension', 'table', 'ask', 'Request'],
      ['person', 'table', 'local', 'Your word'], ['table', 'disk', 'local', 'Kept'], ['table', 'open', 'local', 'Yes'],
      ['table', 'cut', 'local', 'No longer'], ['table', 'log', 'local', 'Noted'],
    ],
  },
];

const flows = [
  { id: 'pair', board: 'permission', name: 'Pair two devices', steps: [
    ['device', 'Your computer finds the phone on the network, or by the code you copied. A code names a device; it allows nothing.'],
    ['person', 'Both screens show the same five numbers. You tap them in one order on both.'],
    ['table', 'The order matched: each device keeps the other’s key with what it may do.'],
    ['disk', 'The permission is on disk before it counts.'],
    ['open', 'From now on they know each other, from any network.'],
  ] },
  { id: 'adb', board: 'overview', name: 'Use the phone’s ADB', steps: [
    ['tools', 'You run adb, or open Android Studio. It talks to a port on your own computer.'],
    ['service', 'The service opens one encrypted connection to the phone, only now that it is needed.'],
    ['host', 'The phone checks the computer’s key and its permission for ADB.'],
    ['adbd', 'The phone’s own ADB answers, as over a cable.'],
  ] },
  { id: 'terminal', board: 'overview', name: 'Open a terminal', steps: [
    ['you', 'You run athena connect with the name of a computer, or press Terminal.'],
    ['service', 'It finds a direct path. While there is none, a relay carries the sealed traffic.'],
    ['host', 'The other computer checks your key and its permission for a shell.'],
    ['shell', 'A terminal opens there, as the person who hosts.'],
  ] },
  { id: 'app', board: 'overview', name: 'Allow a Shizuku app', steps: [
    ['apps', 'An app made for Shizuku asks for its service, as it always does.'],
    ['privileged', 'Athena answers in its place, and asks you about this app. Until you allow it, it gets nothing.'],
    ['adbd', 'The process that serves it has the rights of ADB, and no more.'],
  ] },
];

// Every crate of the workspace, with what it is built on, in layers from the contract up.
const ROLES = {
  'athena-api': 'The contract. Data and checks, no I/O.', 'athena-core': 'Who may do what, and until when.', 'athena-net': 'Key, encrypted endpoint, host and tunnels.',
  'athena-adb': 'The phone’s own ADB.', 'athena-app': 'The one owner of key, permissions and network.', 'athena-view': 'What desk and permissions look like.',
  'athena-plugin-api': 'The contract with an extension.', 'athena-plugin-runtime': 'One page of an extension, kept apart.', 'athena-ui': 'The scenes, drawn with Xen.',
  'athena-desktop': 'The service and the window.', 'athena-diag': 'Writes a report of a crash.', 'athena-android': 'The Android side.',
};
function crates() {
  const names = readdirSync('crates').filter(name => existsSync('crates/' + name + '/Cargo.toml'));
  for (const name of names) if (!ROLES[name]) throw new Error('Say in site/architecture.js what ' + name + ' is');
  for (const name of Object.keys(ROLES)) if (!names.includes(name)) throw new Error('site/architecture.js names a crate that is gone: ' + name);
  const uses = Object.fromEntries(names.map(name => {
    const found = Bun.TOML.parse(readFileSync('crates/' + name + '/Cargo.toml', 'utf8'));
    const all = [found, ...Object.values(found.target ?? {})].flatMap(part => Object.keys(part.dependencies ?? {}));
    return [name, [...new Set(all)].filter(other => names.includes(other))];
  }));
  const depth = {};
  const layer = name => depth[name] ??= uses[name].length ? 1 + Math.max(...uses[name].map(layer)) : 0;
  names.forEach(layer);
  const reaches = (from, to) => uses[from].some(next => next === to || reaches(next, to));
  // Three beside each other; the highest layers first, as they stand on the others.
  const order = names.toSorted((a, b) => depth[b] - depth[a] || a.localeCompare(b));
  return {
    id: 'code', name: 'Code', title: 'The crates',
    text: names.length + ' crates. Each stands on the ones below it. Choose one to see what it is built on and what is built on it.',
    quiet: true,
    cards: order.map((name, at) => ({ id: name, at: [at % 3, Math.floor(at / 3)], name, group: 'Layer ' + (depth[name] + 1), path: 'crates/' + name, text: ROLES[name] })),
    // What is reached through another one is not drawn twice.
    lines: names.flatMap(name => uses[name].filter(to => !uses[name].some(other => other !== to && reaches(other, to))).map(to => [name, to, 'local', ''])),
  };
}
boards.push(crates());

/* ---------- drawing ---------- */
const W = 250, H = 158, X = 92, Y = 74, EDGE = 46;
const wrap = (words, most) => words.split(' ').reduce((lines, word) => {
  if ((lines.at(-1) + ' ' + word).trim().length > most) lines.push(word); else lines[lines.length - 1] = (lines.at(-1) + ' ' + word).trim();
  return lines;
}, ['']);

function draw(board) {
  const place = Object.fromEntries(board.cards.map(card => [card.id, { x: EDGE + card.at[0] * (W + X), y: EDGE + card.at[1] * (H + Y), at: card.at }]));
  const width = 2 * EDGE + 3 * W + 2 * X, height = 2 * EDGE + Math.max(...board.cards.map(card => card.at[1])) * (H + Y) + H;
  // Lines that share a side or a gap stand beside each other, not on each other.
  const taken = {};
  const apart = (key, step = 13) => { const at = taken[key] = (taken[key] ?? -1) + 1; return (at % 2 ? 1 : -1) * Math.ceil(at / 2) * step; };
  // The side a line leaves or enters by; on a side, lines stand in the order of where they go, so they do not cross there.
  const sideways = (a, b) => { const across = b.at[0] - a.at[0]; return across ? across > 0 : a.at[0] > 0; };
  const plain = (a, b) => (a.at[0] === b.at[0] && Math.abs(a.at[1] - b.at[1]) === 1) || (Math.abs(a.at[0] - b.at[0]) === 2 && a.at[1] === b.at[1]);
  const ends = {};
  for (const [from, to] of board.lines) for (const [one, other] of [[from, to], [to, from]]) {
    const a = place[one], b = place[other];
    if (a && b && !plain(a, b)) (ends[one + sideways(a, b)] ??= []).push([b.at[1], other]);
  }
  for (const side of Object.values(ends)) side.sort((a, b) => a[0] - b[0]);
  const slot = (one, other, right) => { const side = ends[one + right]; return (side.findIndex(end => end[1] === other) - (side.length - 1) / 2) * 13; };
  const labels = [];
  const lines = board.lines.map(([from, to, kind, words]) => {
    const a = place[from], b = place[to];
    if (!a || !b || !KINDS[kind]) throw new Error('A line of the map goes nowhere: ' + from + ' to ' + to);
    const across = b.at[0] - a.at[0], down = b.at[1] - a.at[1];
    let points, label;
    if (!across && Math.abs(down) === 1) {
      const x = a.x + W / 2 + apart('v' + a.at[0] + Math.min(a.at[1], b.at[1])), low = down > 0;
      points = [[x, low ? a.y + H : a.y], [x, low ? b.y : b.y + H]];
      label = [x, (points[0][1] + points[1][1]) / 2];
    } else if (Math.abs(across) === 2 && !down) {
      const lane = a.y - Y / 2 + 12 + apart('h' + a.at[1]), one = a.x + W / 2 + apart('t' + from), two = b.x + W / 2 + apart('t' + to);
      points = [[one, a.y], [one, lane], [two, lane], [two, b.y]];
      label = [(one + two) / 2, lane];
    } else {
      const right = sideways(a, b), into = sideways(b, a);
      const start = [right ? a.x + W : a.x, a.y + H / 2 + slot(from, to, right)];
      const end = [into ? b.x + W : b.x, b.y + H / 2 + slot(to, from, into)];
      const outside = !across && a.at[0] !== 1;
      const gap = outside ? (right ? a.x + W + 24 : a.x - 24)
        : (right ? a.x + W : a.x - X) + X / 2 + (Math.abs(start[1] - end[1]) > 1 ? apart('g' + (right ? a.at[0] : a.at[0] - 1), 11) : 0);
      if (Math.abs(across) < 2) {
        points = [start, [gap, start[1]], [gap, end[1]], end];
        label = Math.abs(down) ? [gap, end[1] + (start[1] > end[1] ? 1 : -1) * (H / 2 + Y / 2)] : [(start[0] + end[0]) / 2, start[1]];
      } else {
        const lane = (down > 0 ? b.y - Y / 2 : b.y + H + Y / 2) + apart('h' + b.at[1] + down);
        const near = (across > 0 ? b.x - X / 2 : b.x + W + X / 2) + apart('g' + (across > 0 ? b.at[0] - 1 : b.at[0]), 11);
        points = [start, [gap, start[1]], [gap, lane], [near, lane], [near, end[1]], end];
        label = [(gap + near) / 2, lane];
      }
    }
    const path = points.map(([x, y], at) => (at ? 'L' : 'M') + x + ' ' + y).join('');
    const end = points.at(-1), size = words.length * 6.4 + 14;
    const data = `class="line ${kind}" data-from="${from}" data-to="${to}"`;
    // Above every line, so that none runs through a word.
    if (words) labels.push(`<g ${data}><rect x="${label[0] - size / 2}" y="${label[1] - 9}" width="${size}" height="18" rx="4"/><text x="${label[0]}" y="${label[1] + 4}">${escape(words)}</text></g>`);
    return `<g ${data}><path d="${path}"/><circle cx="${points[0][0]}" cy="${points[0][1]}" r="3"/><circle class="end" cx="${end[0]}" cy="${end[1]}" r="4"/></g>`;
  }).join('\n');
  const cards = board.cards.map(card => {
    if (!existsSync(card.path)) throw new Error('The map names a file that is gone: ' + card.path);
    const { x, y } = place[card.id];
    return `<g class="card" data-card="${card.id}" role="button" tabindex="0" aria-label="${escape(card.name + '. ' + card.text)}"><rect x="${x}" y="${y}" width="${W}" height="${H}" rx="12"/>` +
      `<text class="group" x="${x + 20}" y="${y + 30}">${escape(card.group)}</text><text class="name" x="${x + 20}" y="${y + 58}">${escape(card.name)}</text>` +
      wrap(card.text, 32).map((words, at) => `<text class="what" x="${x + 20}" y="${y + 84 + at * 18}">${escape(words)}</text>`).join('') + '</g>';
  }).join('\n');
  return `<svg viewBox="0 0 ${width} ${height}" role="group" aria-label="${escape(board.title)}">\n${lines}\n${labels.join('\n')}\n${cards}\n</svg>`;
}

const panel = board => `<div class="about" data-about><h2>${escape(board.title)}</h2><p>${escape(board.text)}</p></div>` +
  board.cards.map(card => `<div data-part="${card.id}" hidden><small>${escape(card.group)}</small><h2>${escape(card.name)}</h2><p>${escape(card.text)}</p><a class="text-link" href="${github + card.path}">${escape(card.path)} ↗</a></div>`).join('\n');

export const map = `<div class="map">
<div class="map-top"><h1>Architecture</h1><div role="tablist" aria-label="Boards">${boards.map((board, at) => `<button role="tab" id="tab-${board.id}" aria-controls="board-${board.id}" aria-selected="${!at}" data-board="${board.id}"${at ? ' tabindex="-1"' : ''}>${board.name}</button>`).join('')}</div></div>
<div class="map-flows"><span>Follow</span>${flows.map(flow => `<button data-flow="${flow.id}" aria-pressed="false">${escape(flow.name)}</button>`).join('')}</div>
${boards.map((board, at) => `<div class="board${board.quiet ? ' quiet' : ''}" role="tabpanel" id="board-${board.id}" aria-labelledby="tab-${board.id}"${at ? ' hidden' : ''}>
<div class="sheet"><div class="legend">${board.quiet ? '<span class="local">Built on</span>' : [...new Set(board.lines.map(line => line[2]))].map(kind => `<span class="${kind}">${KINDS[kind]}</span>`).join('')}</div><div class="plan">${draw(board)}</div></div>
<aside aria-live="polite">${panel(board)}${flows.filter(flow => flow.board === board.id).map(flow => `<div data-way="${flow.id}" hidden><small>Step by step</small><h2>${escape(flow.name)}</h2><ol>${flow.steps.map(([card, words]) => {
  if (!board.cards.some(one => one.id === card)) throw new Error('A step stands on no card: ' + card);
  return `<li data-step="${card}"><button>${escape(words)}</button></li>`;
}).join('')}</ol><div class="walk"><button class="back">Back</button><button class="next">Next</button></div></div>`).join('')}</aside>
</div>`).join('\n')}
</div>`;
