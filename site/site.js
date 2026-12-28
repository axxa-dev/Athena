// What the site says and in which order. How it is made: site/kit/README.md.
import { readFileSync } from 'node:fs';
import apps from './apps.json';
import { catalog } from './catalog.js';
import { article, chapter, hero, image, license, link, plain, questions, split, stars, steps } from './kit/parts.js';

const name = 'Athena';
const repo = 'axxa-dev/Athena';
const github = 'https://github.com/' + repo;

const first = hero({
  label: ['Remote access', 'Open source'],
  title: ['Your devices.', 'One command'],
  text: 'Open a shell on your computer or reach your Android phone’s ADB over the internet. Encrypted end to end, without an account.',
  actions: [['/start/', 'Get started <span aria-hidden="true">→</span>'], ['/playground/', '<span aria-hidden="true">&gt;_</span> Try the CLI']],
  // The light behind her is a file of its own, put into the page so that Pause reaches it.
  scene: readFileSync('site/scene.html', 'utf8').replace('<!-- solar-aureole -->', () => readFileSync('assets/site/aureole.svg', 'utf8')),
});

const playground = split({
  id: 'console', label: 'Playground', title: ['Which device', 'do you need?'],
  text: [
    'Pick a command or type one in the demo. These examples run entirely in your browser. No device is contacted.',
    `<div class="choices" aria-label="Example commands">
<button data-command="athena devices">List devices</button>
<button data-command="athena connect lab">Open a terminal</button>
<button data-command="athena shell pocket getprop ro.product.model">Ask Android</button>
</div>`,
    '<div>' + link('/docs/cli/', 'CLI reference →') + '</div>',
  ],
  beside: `<div class="terminal">
<div class="bar"><span>Athena / Demo</span><button id="clear">Clear</button></div>
<div id="output" role="log" aria-label="Demo terminal output" tabindex="0"><div><b>$</b> athena devices</div><div>lab       computer    paired
pocket    phone       paired</div></div>
<form id="command" autocomplete="off"><label for="input" id="prompt">$</label><input id="input" aria-label="Demo command" placeholder="Type help for commands" spellcheck="false" autocapitalize="off" maxlength="160"><button aria-label="Run demo command">↵</button></form>
</div>`,
});

const start = chapter({
  id: 'start', label: 'Get started', title: 'Start with <em>two devices</em>',
  lead: 'Athena is a development preview. Build it from source today. There’s no stable package yet.',
  body: steps([
    ['Build', 'Choose a client', 'Use Rust 1.101 or later. Build just the command line, or add the desktop window and service.', link('/docs/', 'Build instructions →')],
    ['Authorize', 'Pair or grant', 'Compare the numbers on both screens. For a headless server, verify the client key through a trusted channel and grant shell access.', link('/docs/cli/', 'Server setup →')],
    ['Connect', 'Work remotely', 'Use a computer’s terminal or connect a local ADB tool to a phone. To leave a terminal, type <kbd>~.</kbd> on a new line.', link('/docs/desktop/', 'Desktop guide →')],
  ]) + '\n<div class="snippet"><code>cargo build --locked -p athena-app</code><button id="copy">Copy</button></div>',
});

const security = split({
  id: 'security', label: 'Security', title: ['Know what', 'you grant.'],
  text: '<div>' + link('/docs/protocol/', 'Read the protocol →') + '</div>',
  beside: questions([
    ['What can a paired device do?', 'An ADB grant allows Android debugging, including app installation and shell commands. A computer shell runs as the hosting user. Only authorize devices you control.'],
    ['What can a relay see?', 'Connections go direct when possible. Relays can see metadata such as network addresses, timing and traffic volume, but not the encrypted session contents. You can choose LAN only or configure your own relay.'],
    ['How do I stop access?', 'Turn off the host or unpair the device. For a standalone server, revoke its grant. Check incoming permissions with <code>athena list</code>.'],
    ['Is this an SSH client?', 'No. Athena speaks its own protocol. Its interactive shell feels like SSH, but both sides need Athena. Update older hosts to enable terminal sessions.'],
  ]),
});
const report = article({
  id: 'report', title: 'Report a security issue',
  text: 'Send a private report to <a href="mailto:a@axxa.dev">a@axxa.dev</a>. Include the revision, affected platform and redacted steps. Do not publish credentials or reproduction details in a public issue.',
});

const directory = plain({ id: 'apps', html: `<div class="directory"><div class="eyebrow"><i></i> Curated directory</div>
<h1>Apps using <em>Athena</em></h1><p>Check which edition supports Athena and what access it needs before you grant permission.</p>
<label for="search">Search apps</label><input type="search" id="search" maxlength="120" placeholder="Name, platform or feature" disabled>
<div id="results" aria-live="polite">${catalog(apps, '', 1)}</div></div>` });

const terms = license({
  name, repo, names: 'its logo and its icon',
  figure: image('/assets/figure.webp', 960, 998, 'The Valkyrie of Athena stands with a tall sword, and together they are the letter A', ' loading="lazy"'),
});

export default {
  name,
  image: { width: 1200, height: 630, alt: 'Athena: a terminal on your devices. Its winged emblem beside a red-haired Valkyrie and a guiding star' },
  badge: stars(repo),
  support: github + '/issues',

  pages: [
    { at: '/', title: 'Athena — Your devices. One command.', sections: [first, 'console', 'start', 'security'],
      description: 'Remote shells and Android debugging between your own devices.' },
    { at: '/playground/', nav: 'Playground', title: 'Playground', sections: [playground],
      description: 'Try Athena commands in a local browser demo without contacting a device.' },
    { at: '/start/', nav: 'Get started', title: 'Get started', sections: [start],
      description: 'Build the client, pair a phone or grant access on a server and open your first session.' },
    { at: '/apps/', nav: 'Apps', title: 'Apps using Athena', sections: [directory],
      description: 'A curated directory of apps that use Athena, starting with Peersus Community for Android.' },
    { at: '/security/', nav: 'Security', title: 'Security', sections: [security, report],
      description: 'Understand shell and ADB permissions, revoke access and report security issues privately.' },
    { at: '/license/', nav: 'License', title: 'License', sections: [terms],
      description: 'Athena is open source under the Apache License 2.0. What you may do with it and what to pass on.' },
  ],

  // This list is deliberate: docs/user holds local signing material. A document that is not named here is not published.
  docsAt: 2,
  docs: [
    { slug: '', file: 'README', title: 'Overview', description: 'Set up Athena, pair your devices and connect to a phone or computer.' },
    { slug: 'cli', file: 'cli', title: 'Command line', description: 'Open a terminal, run one command, connect Android debugging tools or host a headless server.' },
    { slug: 'desktop', file: 'desktop', title: 'Desktop', description: 'Manage paired devices, terminal history, networking and access from the desktop app.' },
    { slug: 'extensions', file: 'extensions', title: 'Extensions', description: 'Pages others make for your devices: what one may do, how you allow it, and how to write one.' },
    { slug: 'protocol', file: 'protocol', title: 'Protocol', description: 'The Athena wire protocol: pairing, presence, encrypted streams, ADB and remote shells.' },
    { slug: 'architecture', file: 'architecture', title: 'Architecture', description: 'How the Athena components fit together and where each permission is checked.' },
    { slug: 'release', file: 'release', title: 'Build & release', description: 'Build, verify and sign Athena packages for desktop and Android.' },
    { slug: 'roadmap', file: 'roadmap', title: 'Roadmap', description: 'Current limitations and planned changes for Athena.' },
    { slug: 'cli-design', file: 'cli-design', title: 'CLI design', description: 'Design notes for terminal sessions and service management.' },
    { slug: 'peersus-extension', file: 'peersus-extension', title: 'Peersus extension', description: 'Proposed integration for controlling devices from Peersus through Athena.' },
  ],
  elsewhere(href) {
    if (href.startsWith('../')) return github + '/tree/main/' + href.slice(3);
    // Why things are as they are is for whoever works on them, and is read where the code is.
    if (href.startsWith('decisions/') || href === 'languages.md') return github + '/blob/main/docs/' + href;
    // Kept beside the code and not in the repository: its words alone.
    if (href === 'engineering-log.md') return;
    throw new Error('Unknown document: ' + href);
  },
};
