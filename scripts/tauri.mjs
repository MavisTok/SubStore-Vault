import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
const require = createRequire(
  new URL('../apps/tauri-client/package.json', import.meta.url),
);
const cli = require.resolve('@tauri-apps/cli/tauri.js');
const args = process.argv.slice(2);
function run(argv) {
  const child = spawnSync(process.execPath, [cli, ...argv], {
    stdio: 'inherit',
  });
  if (child.error) throw child.error;
  if (child.status !== 0) process.exit(child.status ?? 1);
}
if (args[0] === 'android' && ['dev', 'build'].includes(args[1])) {
  if (!existsSync('gen/android/app/src/main/AndroidManifest.xml'))
    run(['android', 'init', '--ci', '--skip-targets-install']);
  await import('./prepare-android.mjs');
}
if (args[0] === 'ios' && ['dev', 'build'].includes(args[1])) {
  if (!existsSync('gen/apple/tauri-client.xcodeproj/project.pbxproj'))
    run(['ios', 'init', '--ci', '--skip-targets-install']);
}
run(args);
