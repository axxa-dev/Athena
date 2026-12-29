// What the site says and in which order. How it is made: site/kit/README.md.
import { readFileSync } from 'node:fs';
import apps from './apps.json';
import { map } from './architecture.js';
import { catalog } from './catalog.js';
import { article, chapter, hero, image, license, link, plain, questions, split, stars, steps } from './kit/parts.js';

const name = 'Athena';
const repo = 'axxa-dev/Athena';
const github = 'https://github.com/' + repo;

const first = hero({
  label: ['Remote access', 'Open source'],
  title: ['Your devices.', 'One command'],
  text: 'Open a shell on your computer or reach your Android phone’s ADB over the internet. Encrypted end to end, without an account.',
  actions: [['/install/', 'Install <span aria-hidden="true">→</span>'], ['/playground/', '<span aria-hidden="true">&gt;_</span> Try the CLI']],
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
  id: 'start', label: 'Install', title: 'Start with <em>two devices</em>',
  lead: 'Athena is a development preview: expect changes. Install it on both devices, then pair them.',
  body: '<div class="snippet"><code>curl -fsSL https://athena.axxa.dev/install.sh | sh</code><button id="copy">Copy</button></div>\n' + steps([
    ['Linux', 'One command', 'It installs for your user, without administrator rights, and checks the release’s signature before anything runs. An AppImage and a Flatpak are in the newest release too. ' + link('/install.sh', 'Read install.sh first →'), link(github + '/releases', 'All releases ↗')],
    // TODO: when the app is public on Google Play, its page there takes the place of the group and the test (docs/todo/google-play.md).
    ['Android', 'Google Play, in testing', 'Android 11 or later. Join the group with the Google account you use in Play, become a tester, then install. Staying for 14 days helps Athena become public. Without Google Play: ' + link(github + '/releases', 'the APK ↗'), link('https://groups.google.com/g/athena-testers', '1. Join the group ↗') + '<br>' + link('https://play.google.com/apps/testing/ro.athena', '2. Become a tester ↗')],
    // TODO: when it is in the Microsoft Store, the Store comes first here (docs/todo/microsoft-store.md).
    ['Windows', 'Microsoft Store, not yet', 'Athena is not in the Microsoft Store yet. Until it is, unpack the archive from the newest release and open <code>athena-desktop.exe</code>. This build has not been tried on many computers.', link(github + '/releases', 'Get the archive ↗')],
    ['macOS', 'Unzip and allow', 'Apple silicon or Intel: unzip <code>Athena.app</code> from the newest release. It is not notarized, so macOS asks you to allow it once in Privacy &amp; Security. It has not been tried on a real Mac yet.', link(github + '/releases', 'Get the application ↗')],
    ['Pair', 'Tap the same numbers', 'With both on one network, choose Add device and tap the five numbers in the same order on both. For a headless server, grant access to the client’s key.', link('/docs/cli/', 'Server setup →')],
    ['Source', 'Build it yourself', 'With Rust 1.101 or later: <code>cargo build --locked -p athena-app</code>.', link('/docs/', 'Build instructions →')],
  ]),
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

// What the app and this site send, and to whom. Google Play links here: it changes together with what the code does.
const privacy = article({
  id: 'privacy', title: 'Privacy policy',
  text: `<strong>In effect since December 29, 2026.</strong> For the Athena apps on Android, Linux, Windows and macOS, including the one from Google Play, and for this website. Athena is made by axxa.dev. Questions and requests: <a href="mailto:a@axxa.dev">a@axxa.dev</a>.</p>
<h2>In short</h2>
<p>No account, no ads, no analytics. The author of Athena does not receive your files, commands, contacts or usage data. Your devices talk to each other, encrypted end to end.</p>
<h2>What stays on your device</h2>
<p>The private key that is your device’s identity, the devices you paired, what you allowed and to whom, your settings, the activity history and the diagnostics. Nothing sends them to us. Clear the app’s storage or uninstall it, and Android removes them.</p>
<h2>What your devices tell each other</h2>
<p>Paired devices exchange the device’s name, its picture if you chose one, whether it is awake, and what you ask for: ADB traffic, terminal sessions, commands and their results. This is encrypted between their keys. A paired device can do what you allowed it; with ADB that includes installing apps and reading files. Pair only devices you trust.</p>
<h2>What others can see</h2>
<p>To find your devices beyond your network, Athena uses the iroh network run by n0. Your device publishes its public identifier and the relay it can be reached through to n0’s address lookup, and connects to a relay. Whoever runs the relay can see the devices’ public identifiers, their IP addresses, the time and the amount of traffic. They cannot read it. With a relay of your own, that relay carries the traffic, and n0’s lookup is still used.</p>
<p>In the network settings you can choose this network only. Then no relay and no lookup are used. Devices on the same network can still see your device’s name and public identifier if you left it discoverable nearby.</p>
<h2>Downloads</h2>
<p>Athena asks GitHub for the list of translations and for the language you choose. A copy that did not come from a store can also ask GitHub for new versions. GitHub sees an ordinary request, with your IP address. The copy from Google Play is updated by Google Play.</p>
<h2>Other apps on your phone</h2>
<p>An app made for Athena, Shizuku or Stellar can ask to use Athena’s privileged service. It gets nothing until you allow it, and you can take that back. What such an app does with the access is governed by its own policy.</p>
<h2>This website</h2>
<p>Cloudflare serves it and may process your IP address, the time and the page you asked for, to deliver and protect it. The site has no ads and no analytics.</p>
<h2>Deleting</h2>
<p>We hold no account and no copy of your data, so there is nothing of yours for us to delete, except the messages you send us; write to us to have them deleted. What n0, GitHub, Google and Cloudflare keep follows their own policies.</p>
<h2>Children and changes</h2>
<p>Athena is not meant for children. When what Athena sends changes, this page changes with it, with a new date at the top.`,
});

const architecture = plain({ id: 'architecture', html: map + '\n<p class="map-more">The whole text: ' + link('/docs/architecture/', 'Architecture in the docs →') + '</p>' });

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
    { at: '/install/', nav: 'Install', title: 'Install', sections: [start],
      description: 'Build the client, pair a phone or grant access on a server and open your first session.' },
    // The address this page had first: links to it are out there.
    { at: '/start/', title: 'Install', sections: ['start'],
      description: 'Build the client, pair a phone or grant access on a server and open your first session.' },
    { at: '/architecture/', nav: 'Architecture', title: 'Architecture', sections: [architecture],
      description: 'An interactive map of Athena: what runs on each device, what crosses between them and who decides.' },
    { at: '/apps/', nav: 'Apps', title: 'Apps using Athena', sections: [directory],
      description: 'A curated directory of apps that use Athena, starting with Peersus Community for Android.' },
    { at: '/security/', nav: 'Security', title: 'Security', sections: [security, report],
      description: 'Understand shell and ADB permissions, revoke access and report security issues privately.' },
    { at: '/privacy/', title: 'Privacy policy', sections: [privacy],
      description: 'What Athena keeps on your device, what your devices tell each other and what others can see.' },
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
