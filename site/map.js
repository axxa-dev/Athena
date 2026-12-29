// The architecture map (site/architecture.js draws it): which board is open, which part is chosen, which step is lit.
export function map() {
  const root = document.querySelector('.map');
  if (!root || root.dataset.ready) return;
  root.dataset.ready = '';
  const all = (from, what) => [...from.querySelectorAll(what)];
  const boards = all(root, '.board'), tabs = all(root, '[role=tab]'), flows = all(root, '[data-flow]');

  // The panel shows one thing: the board itself, a part, or a flow.
  const tell = (board, which) => { for (const one of board.querySelector('aside').children) one.hidden = one !== which; };
  const light = (board, cards, lines) => {
    board.classList.toggle('chosen', cards !== null);
    for (const one of all(board, '.card')) one.classList.toggle('lit', !!cards?.includes(one.dataset.card));
    for (const one of all(board, '.line')) one.classList.toggle('lit', !!cards && lines(one.dataset.from, one.dataset.to));
  };
  const clear = board => {
    light(board, null);
    tell(board, board.querySelector('[data-about]'));
    for (const one of all(board, '.card')) one.classList.remove('now');
    for (const one of flows) one.setAttribute('aria-pressed', 'false');
  };
  const open = id => {
    for (const one of boards) one.hidden = one.id !== 'board-' + id;
    for (const one of tabs) { const on = one.dataset.board === id; one.setAttribute('aria-selected', on); one.tabIndex = on ? 0 : -1; }
    const board = boards.find(one => !one.hidden);
    clear(board);
    return board;
  };
  const choose = (board, id) => {
    clear(board);
    const near = all(board, '.line').filter(one => one.dataset.from === id || one.dataset.to === id).flatMap(one => [one.dataset.from, one.dataset.to]);
    light(board, [id, ...near], (from, to) => from === id || to === id);
    board.querySelector(`[data-card="${id}"]`).classList.add('now');
    tell(board, board.querySelector(`[data-part="${id}"]`));
  };
  const step = (board, way, at) => {
    const steps = all(way, '[data-step]'), cards = steps.map(one => one.dataset.step), until = cards.slice(0, at + 1);
    way.dataset.at = at;
    light(board, until, (from, to) => until.some((card, i) => i && ((from === until[i - 1] && to === card) || (to === until[i - 1] && from === card))));
    for (const one of all(board, '.card')) one.classList.toggle('now', one.dataset.card === cards[at]);
    steps.forEach((one, i) => { one.classList.toggle('done', i < at); if (i === at) one.setAttribute('aria-current', 'step'); else one.removeAttribute('aria-current'); });
    way.querySelector('.back').disabled = !at;
    way.querySelector('.next').disabled = at === steps.length - 1;
  };

  for (const one of tabs) one.addEventListener('click', () => open(one.dataset.board));
  root.querySelector('[role=tablist]').addEventListener('keydown', event => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!by) return;
    const next = tabs[(tabs.indexOf(document.activeElement) + by + tabs.length) % tabs.length];
    next.focus();
    next.click();
  });
  for (const one of flows) one.addEventListener('click', () => {
    const way = root.querySelector(`[data-way="${one.dataset.flow}"]`), board = way.closest('.board'), on = one.getAttribute('aria-pressed') === 'true';
    open(board.id.slice('board-'.length));
    if (on) return;
    one.setAttribute('aria-pressed', 'true');
    tell(board, way);
    step(board, way, 0);
  });
  for (const board of boards) {
    for (const card of all(board, '.card')) {
      const act = () => card.classList.contains('now') && board.querySelector('[data-part]:not([hidden])') ? clear(board) : choose(board, card.dataset.card);
      card.addEventListener('click', act);
      card.addEventListener('keydown', event => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); act(); } });
    }
    for (const way of all(board, '[data-way]')) {
      all(way, 'li button').forEach((one, at) => one.addEventListener('click', () => step(board, way, at)));
      way.querySelector('.back').addEventListener('click', () => step(board, way, +way.dataset.at - 1));
      way.querySelector('.next').addEventListener('click', () => step(board, way, +way.dataset.at + 1));
    }
  }
  root.addEventListener('keydown', event => { if (event.key === 'Escape') clear(boards.find(one => !one.hidden)); });
}
