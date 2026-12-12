import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const stable = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const config = 'apps/tauri-client/tauri.conf.json';

function compare(a, b) {
  const [x, y, z] = a.split('.').map(Number);
  const [i, j, k] = b.split('.').map(Number);
  return x - i || y - j || z - k;
}

export function plan(base, tags, current, publish) {
  if (!stable.test(base)) throw new Error('Invalid base version');
  const versions = (list) => list.filter(t => t.startsWith('v') && stable.test(t.slice(1)))
    .map(t => t.slice(1)).sort(compare);
  const previous = versions(tags).at(-1);
  const existing = versions(current).at(-1);
  let version = existing || base;
  if (publish && !existing && previous && compare(previous, base) >= 0) {
    const [major, minor, patch] = previous.split('.');
    version = `${major}.${minor}.${Number(patch) + 1}`;
  }
  return { version, previous: previous ? 'v' + previous : '', publish: publish && !existing };
}

// Keep the app metadata, workspace and lockfile aligned without committing CI changes.
export function applyVersion(version) {
  if (!stable.test(version)) throw new Error('Invalid output version');
  const base = JSON.parse(readFileSync(config, 'utf8')).version;
  const files = [
    [config, /("version": ")([^"]+)"/g, 1],
    ['Cargo.toml', /(\[workspace\.package\]\s+version = ")([^"]+)"/g, 1],
    ['Cargo.lock', /(name = "(?:tauri-client|substore-vault-core)"\s+version = ")([^"]+)"/g, 2],
  ];
  for (const [file, pattern, expected] of files) {
    const source = readFileSync(file, 'utf8');
    const matches = [...source.matchAll(pattern)];
    if (matches.length !== expected || matches.some(m => m[2] !== base))
      throw new Error(`Version mismatch in ${file}`);
    writeFileSync(file, source.replace(pattern, (_, prefix) => prefix + version + '"'));
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === 'apply') {
    applyVersion(process.argv[3]);
  } else if (process.argv[2] === 'plan') {
    const tags = (...args) => execFileSync('git', ['tag', ...args], { encoding: 'utf8' }).split(/\r?\n/);
    const result = plan(JSON.parse(readFileSync(config, 'utf8')).version,
      tags('--merged', 'HEAD'), tags('--points-at', 'HEAD'),
      process.env.GITHUB_EVENT_NAME === 'push' && process.env.GITHUB_REF === 'refs/heads/main');
    for (const [key, value] of Object.entries(result)) console.log(`${key}=${value}`);
  } else {
    throw new Error('Expected plan or apply');
  }
}
