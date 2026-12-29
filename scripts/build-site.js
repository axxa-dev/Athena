// Bun 1.4 or later. Writes the site to target/site, where wrangler.jsonc looks for it. It takes nothing from the network.
// What the site says is in site/site.js.
import { readFileSync } from 'node:fs';
import { build } from '../site/kit/build.js';
import site from '../site/site.js';

// The list of apps is also there for whoever asks for it by its name, and so is the installer for Linux.
await build(site, ({ output }) => {
  output('apps.json', readFileSync('site/apps.json'));
  output('install.sh', readFileSync('site/install.sh'));
  // The address the install page had first: links to it are out there.
  output('_redirects', '/start /install/ 301\n/start/ /install/ 301\n');
});
