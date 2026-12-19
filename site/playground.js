// The sky is behind the transparent portrait. Each moving viewport crops one of six
// painted silhouettes from the same texture. Only the invisible seam changes the crop.
const clouds = document.querySelector('#clouds');
if (clouds) {
  const svg = name => document.createElementNS('http://www.w3.org/2000/svg', name);
  const between = (low, high) => low + Math.random() * (high - low);
  const choices = [0, 1, 2, 3, 4, 5];
  const active = new Set();
  for (const [lane, altitude] of [180, 400, 625].entries()) {
    const cloud = svg('svg');
    const texture = svg('image');
    texture.setAttribute('href', '/assets/cloud.webp');
    texture.setAttribute('width', '1620');
    texture.setAttribute('height', '912');
    cloud.append(texture);
    cloud.classList.add('cloud');
    cloud.setAttribute('preserveAspectRatio', 'none');
    const period = between(39, 49) - lane * 8;
    cloud.style.setProperty('--period', period + 's');
    cloud.style.setProperty('--phase', -(0.2 + lane * 0.26) * period + 's');
    let previous;
    function vary() {
      const available = choices.filter(i => !active.has(i));
      const next = available[Math.floor(Math.random() * available.length)];
      active.delete(previous);
      active.add(next);
      previous = next;
      const width = between(470, 690) + lane * 82;
      const height = width * between(0.52, 0.84);
      cloud.setAttribute('viewBox', [next % 3 * 540, Math.floor(next / 3) * 456, 540, 456].join(' '));
      cloud.setAttribute('width', width);
      cloud.setAttribute('height', height);
      cloud.setAttribute('x', 890 - width / 2 + between(-48, 48));
      cloud.setAttribute('y', altitude - height / 2 + between(-64, 64));
      cloud.style.setProperty('--density', between(0.24, 0.45));
    }
    vary();
    cloud.addEventListener('animationiteration', vary);
    clouds.append(cloud);
  }
}

// A closed set of examples. No shell, network, storage or HTML interpretation.
const log = document.querySelector('#output');
if (log) {
const prompt = document.querySelector('#prompt');
const input = document.querySelector('#input');
const devices = log.lastElementChild.innerText;
let remote = false;
function print(text, prefix) {
  const line = document.createElement('div');
  if (prefix) {
    const sign = document.createElement('b');
    sign.textContent = prefix + ' ';
    line.append(sign);
  }
  line.append(text);
  log.append(line);
  while (log.childElementCount > 60) log.firstElementChild.remove();
  log.scrollTop = log.scrollHeight;
}
function run(command) {
  if (!command) return;
  if (command === 'clear') return log.replaceChildren();
  print(command, prompt.textContent);
  if (remote) {
    if (command === 'exit' || command === '~.') {
      remote = false;
      print('Connection to lab closed.');
    } else if (command === 'uname -s') print('Linux');
    else if (command === 'pwd') print('/home/demo');
    else print('Try: uname -s, pwd, exit');
  } else {
    switch (command) {
      case 'athena devices': print(devices); break;
      case 'athena connect lab': remote = true; print('Demo shell. Try: uname -s, pwd, exit'); break;
      case 'athena shell lab uname -s': print('Linux'); break;
      case 'athena shell pocket getprop ro.product.model': print('Pixel 8'); break;
      case 'help': print('athena devices\nathena connect lab\nathena shell lab uname -s\nathena shell pocket getprop ro.product.model\nclear'); break;
      default: print('Demo only. Type help to see the available commands.');
    }
  }
  prompt.textContent = remote ? 'lab $' : '$';
}
document.querySelector('#command').addEventListener('submit', event => {
  event.preventDefault();
  run(input.value.trim());
  input.value = '';
});
for (const choice of document.querySelectorAll('[data-command]')) {
  choice.addEventListener('click', () => {
    if (remote) run('exit');
    run(choice.dataset.command);
    log.scrollIntoView({ block: 'nearest' });
  });
}
document.querySelector('#clear').addEventListener('click', () => run('clear'));
}
const copy = document.querySelector('#copy');
copy?.addEventListener('click', async () => {
  const code = copy.previousElementSibling;
  try {
    await navigator.clipboard.writeText(code.textContent);
    copy.textContent = 'Copied';
  } catch {
    const range = document.createRange();
    range.selectNodeContents(code);
    const selected = window.getSelection();
    selected.removeAllRanges();
    selected.addRange(range);
    copy.textContent = 'Selected';
  }
  setTimeout(() => { copy.textContent = 'Copy'; }, 2000);
});
