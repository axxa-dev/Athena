// Publishes the site of this folder with wrangler, which builds it first, then looks whether its address shows what was
// built. `bun site/kit/deploy.js --dry-run` builds and checks, and publishes nothing.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const dry = process.argv.includes('--dry-run');
const wrangler = Bun.JSONC.parse(readFileSync('wrangler.jsonc', 'utf8'));
const origin = 'https://' + wrangler.routes[0].pattern;
const run = Bun.spawnSync(['wrangler', 'deploy', ...(dry ? ['--dry-run'] : [])], { stdio: ['inherit', 'inherit', 'inherit'] });
if (run.exitCode) process.exit(run.exitCode);
if (dry) process.exit(0);

// The addresses of files carry the hash of their content: if they are the same, everything they name is the same.
const files = html => [...html.matchAll(/["(](\/[\w/.-]+\?v=\w+)/g)].map(([, file]) => file).sort().join();
const built = readFileSync(join(wrangler.assets.directory, 'index.html'), 'utf8');
for (let left = 12; left; left--) {
  const response = await fetch(origin + '/', { headers: { 'Cache-Control': 'no-cache' } }).catch(() => null);
  if (response?.ok && files(await response.text()) === files(built)) {
    const first = files(built).split(',')[0];
    const file = await fetch(origin + first);
    if (file.ok) {
      console.log(origin + ' shows this build.');
      process.exit(0);
    }
  }
  await Bun.sleep(5000);
}
console.error(origin + ' does not show this build after a minute.');
process.exit(1);
