import { copyFile, cp, readFile, writeFile, mkdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const app = fileURLToPath(new URL('../apps/tauri-client/', import.meta.url));
const androidApp = path.join(app, 'gen/android/app');
const main = path.join(androidApp, 'src/main');
const source = path.join(main, 'java/io/substore/vault');

await mkdir(source, { recursive: true });
for (const file of ['MainActivity.kt', 'VaultPlugin.kt'])
  await copyFile(path.join(app, 'android', file), path.join(source, file));

await cp(path.join(app, 'icons/android'), path.join(main, 'res'), {
  recursive: true,
});

const manifest = path.join(main, 'AndroidManifest.xml');
let xml = await readFile(manifest, 'utf8');

// 1. Declare explicit support across phones, foldables, tablets, and non-touch desktop/tablet docks
if (!xml.includes('<supports-screens')) {
  xml = xml.replace(
    '<application',
    `<supports-screens android:smallScreens="true" android:normalScreens="true" android:largeScreens="true" android:xlargeScreens="true" android:anyDensity="true" />\n    <uses-feature android:name="android.hardware.touchscreen" android:required="false" />\n    <application`,
  );
}

// 2. Harden backup policy & RTL support on <application>
xml = xml
  .replace(/\s+android:allowBackup="[^"]*"/g, '')
  .replace(/\s+android:fullBackupContent="[^"]*"/g, '')
  .replace(
    '<application',
    '<application android:allowBackup="false" android:fullBackupContent="false"',
  );

// 3. Support multi-window / split-screen simultaneous active state on tablets & foldables
if (!xml.includes('android.allow_multiple_resumed_activities')) {
  xml = xml.replace(
    '</application>',
    '    <meta-data android:name="android.allow_multiple_resumed_activities" android:value="true" />\n    </application>',
  );
}

// 4. Unlock screen orientation, enable freeform/split-screen resizeableActivity, soft-input resize,
//    and prevent Activity destruction when rotating tablets or unfolding foldables.
const fullConfigChanges =
  'orientation|keyboardHidden|keyboard|screenSize|locale|smallestScreenSize|screenLayout|uiMode|density|navigation';
xml = xml.replace(/<activity\b([\s\S]*?)>/, (_, attrs) => {
  const cleaned = attrs
    .replace(/\s+android:screenOrientation="[^"]*"/g, '')
    .replace(/\s+android:resizeableActivity="[^"]*"/g, '')
    .replace(/\s+android:windowSoftInputMode="[^"]*"/g, '')
    .replace(/\s+android:configChanges="[^"]*"/g, '');
  return `<activity${cleaned} android:resizeableActivity="true" android:windowSoftInputMode="adjustResize" android:configChanges="${fullConfigChanges}">`;
});

await writeFile(manifest, xml);

// 5. Ensure release APK builds are signed (custom release keystore via env vars if provided,
//    otherwise fallback to debug signingConfig so local/CI release APKs can be installed directly).
const gradleFile = path.join(androidApp, 'build.gradle.kts');
if (existsSync(gradleFile)) {
  let gradle = await readFile(gradleFile, 'utf8');
  if (!gradle.includes('SUBSTORE_SIGNING_CONFIGURED')) {
    const signingSnippet = `
    // SUBSTORE_SIGNING_CONFIGURED
    signingConfigs {
        val ksPath = System.getenv("ANDROID_KEYSTORE_PATH")
        if (!ksPath.isNullOrBlank() && file(ksPath).exists()) {
            create("release") {
                storeFile = file(ksPath)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD") ?: ""
                keyAlias = System.getenv("ANDROID_KEY_ALIAS") ?: ""
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD") ?: ""
            }
        }
    }
`;
    gradle = gradle
      .replace(/compileSdk\s*=\s*37\b/g, 'compileSdk = 36')
      .replace(/targetSdk\s*=\s*37\b/g, 'targetSdk = 36')
      .replace(/(\bandroid\s*\{)/, `$1${signingSnippet}`)
      .replace(
        /(getByName\("release"\)\s*\{)/,
        `$1\n            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")`,
      );
    await writeFile(gradleFile, gradle);
  } else if (/compileSdk\s*=\s*37\b/.test(gradle)) {
    gradle = gradle
      .replace(/compileSdk\s*=\s*37\b/g, 'compileSdk = 36')
      .replace(/targetSdk\s*=\s*37\b/g, 'targetSdk = 36');
    await writeFile(gradleFile, gradle);
  }
}
