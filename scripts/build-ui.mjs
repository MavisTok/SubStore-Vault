import path from 'node:path';
import fs from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const upstream = path.join(root, 'upstream/Sub-Store-Front-End');
const bridge = path.join(root, 'packages/shell-bridge');
process.chdir(upstream);
const require = createRequire(path.join(upstream, 'package.json'));
const { build, loadConfigFromFile } = require('vite');
const { config } = await loadConfigFromFile(
  { command: 'build', mode: 'production' },
  path.join(upstream, 'vite.config.ts'),
);
const overrides = new Map([
  ['/hooks/useHostAPI.ts', 'host.ts'],
  ['/views/settings/APISetting.vue', 'VaultSettings.vue'],
  ['/components/MagicPathDialog.vue', 'VaultPrompt.vue'],
]);
const plugin = {
  name: 'substore-native-transport',
  enforce: 'pre',
  async transform(source, id) {
    if (id.includes('?')) return;
    const normId = id.replace(/\\/g, '/');
    if (normId.endsWith('/src/components/NavBar.vue')) {
      const setup = '<script lang="ts" setup>';
      const right = '<template #right>';
      if (!source.includes(setup) || !source.includes(right) || source.includes('<template #content'))
        throw new Error('上游导航栏结构已更改');
      return source
        .replace(setup, setup + "\nimport NutstoreBadge from 'vault-nutstore-badge';")
        .replace(right, `<template #content>
          <NutstoreBadge v-if="route.path === '/subs' && !isLogsOverlayOpen && !isListSearchActive" />
        </template>
        ${right}`);
    }
    if (normId.endsWith('/src/App.vue')) {
      // Expose Vue's visibility state to the Apple layout without parsing inline styles.
      const sidebar = '<SideBar v-show="shouldShowSideBar"';
      const navbar = '<NavBar />';
      if (!source.includes(sidebar) || !source.includes(navbar))
        throw new Error('上游导航栏或侧栏结构已更改');
      return source
        .replace(navbar, '<div class="vault-mac-drag-bar" data-tauri-drag-region aria-hidden="true"></div>\n  ' + navbar)
        .replace(sidebar, sidebar + ' :data-vault-visible="shouldShowSideBar"');
    }
    if (normId.endsWith('/src/hooks/useThemes.ts')) {
      const marker = 'const changeVariables = (newMode: CustomTheme) => {';
      if (!source.includes(marker)) throw new Error('上游主题钩子已更改');
      return source.replace(
        marker,
        marker + `
  const scheme = modules[newMode]?.meta?.label === 'dark' ? 'dark' : 'light';
  document.documentElement.dataset.vaultScheme = scheme;
  document.documentElement.style.colorScheme = scheme;`,
      );
    }
    if (normId.endsWith('/@nutui/nutui/dist/packages/_es/Notify.js')) {
      return source.replace('unmount: new Function()', 'unmount: () => {}');
    }
    for (const [suffix, file] of overrides) {
      if (normId.endsWith('/src' + suffix))
        return fs.readFile(path.join(bridge, file), 'utf8');
    }
    if (normId.endsWith('/src/utils/initApp.ts')) {
      const marker = 'const globalStore = useGlobalStore();';
      if (!source.includes(marker)) throw new Error('上游初始化流程已更改');
      return (
        "import { needsVaultSetup, vaultReady } from '@/hooks/useHostAPI';\n" +
        source.replace(marker, marker + `
          if (window.__VAULT_APPLE__) {
            await vaultReady;
            if (needsVaultSetup.value) {
              globalStore.setFetchResult(false);
              globalStore.setLoading(false);
              return;
            }
          }`)
      );
    }
    if (normId.endsWith('/src/api/index.ts')) {
      return source
        .replace(
          'const service = axios.create(',
          'installTransport(axios);\nconst service = axios.create(',
        )
        .replace(
          'import axios,',
          "import { installTransport } from 'vault-transport';\nimport axios,",
        );
    }
    if (normId.endsWith('/src/utils/clipboard.ts')) {
      const signature =
        'export async function copyText(text: string): Promise<void> {';
      if (!source.includes(signature)) throw new Error('上游剪贴板接口已更改');
      return (
        "import { copyVirtual } from 'vault-transport';\n" +
        source.replace(
          signature,
          signature + '\n  if (await copyVirtual(text)) return;',
        )
      );
    }
    if (normId.endsWith('/src/utils/download.ts')) {
      const marker = 'const objectUrl = URL.createObjectURL(response.data);';
      if (!source.includes(marker)) throw new Error('上游文件下载接口已更改');
      return (
        "import { saveDownloadedBlob } from 'vault-transport';\n" +
        source.replace(
          marker,
          "if ('__TAURI_INTERNALS__' in window) { void saveDownloadedBlob(response, fallbackFilename).catch(console.error); return; }\n  " +
            marker,
        )
      );
    }
    if (normId.endsWith('/src/views/Sub.vue')) {
      const refreshBtn = `<nut-button icon="refresh" type="primary" @click="refresh">
        {{ $t(\`subPage.loadFailed.btn\`) }}
      </nut-button>`;
      if (source.includes(refreshBtn)) {
        const failed = '<div v-if="!isLoading && !fetchResult" class="empty-state-wrapper">';
        const setup = '<script lang="ts" setup>';
        if (!source.includes(failed) || !source.includes(setup))
          throw new Error('上游订阅空状态已更改');
        return source
          .replace(setup, setup + "\nimport { needsVaultSetup } from '@/hooks/useHostAPI';")
          .replace(failed, `<div v-if="!isLoading && needsVaultSetup" class="empty-state-wrapper">
            <h3>连接 Sub-Store</h3>
            <p>打开保险箱，添加或解锁后端以管理订阅。</p>
            <nut-button type="primary" @click="router.push('/settings/api')">打开保险箱</nut-button>
          </div>
          <div v-else-if="!isLoading && !fetchResult" class="empty-state-wrapper">`)
          .replace(
          refreshBtn,
          `<div style="display:flex;gap:12px;justify-content:center;flex-wrap:wrap">
        ${refreshBtn}
        <nut-button plain type="primary" @click="router.push('/settings/api')">
          配置 / 切换后端
        </nut-button>
      </div>`,
        );
      }
    }
  },
  transformIndexHtml() {
    return [
      {
        tag: 'meta',
        attrs: { name: 'referrer', content: 'no-referrer' },
        injectTo: 'head-prepend',
      },
    ];
  },
};
config.plugins = [
  plugin,
  ...config.plugins
    .flat(Infinity)
    .filter((p) => !/pwa|compression/i.test(p?.name || '')),
];
config.resolve.alias['vault-transport'] = path.join(bridge, 'transport.mjs');
config.resolve.alias['vault-apple.css'] = path.join(bridge, 'apple.css');
config.resolve.alias['vault-panel'] = path.join(bridge, 'VaultPanel.vue');
config.resolve.alias['vault-nutstore'] = path.join(bridge, 'nutstore.ts');
config.resolve.alias['vault-nutstore-badge'] = path.join(bridge, 'NutstoreBadge.vue');
config.resolve.alias.vue =
  require.resolve('vue/dist/vue.runtime.esm-bundler.js');
config.define.__INTLIFY_JIT_COMPILATION__ = true;
config.build.outDir = path.join(bridge, 'dist');
config.build.emptyOutDir = true;
await build({ ...config, configFile: false, base: '/' });
