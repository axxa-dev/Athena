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

// A closed set of examples. No shell, network, storage or HTML interpretation.
const log = document.querySelector('#output');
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
const copy = document.querySelector('#copy');
copy.addEventListener('click', async () => {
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
