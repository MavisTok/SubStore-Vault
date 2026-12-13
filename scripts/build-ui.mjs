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
    // Windows checkouts may use CRLF, while multiline JS template literals use LF.
    if (normId.endsWith('.vue')) source = source.replace(/\r\n/g, '\n');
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
    if (normId.endsWith('/src/components/PreviewPanel.vue')) {
      const link = `<a
            :href="getUrl(platform.path, appearanceSetting.displayPreviewInWebPage)"
            target="_blank"
          >`;
      const webOption = `<div class="preview-option-item">
        <input
          type="checkbox"
          id="displayPreviewInWebPage"`;
      const setup = '<script lang="ts" setup>';
      const start = source.indexOf(webOption);
      const end = source.indexOf('</div>', start);
      if (start < 0 || end < 0 || !source.includes(link) || !source.includes(setup))
        throw new Error('上游订阅预览面板已更改');
      // Vault has no external web preview URL. Keep the platform-specific download
      // options, but render the response in this WebView for every target.
      return (source.slice(0, start) + source.slice(end + '</div>'.length))
        .replace(setup, setup + "\nimport DownloadPreview from 'vault-download-preview';")
        .replace(link, '<DownloadPreview :url="getUrl(platform.path)" :platform="platform.name">')
        .replace('</a>', '</DownloadPreview>');
    }
    if (normId.endsWith('/src/views/icon/IconPopup.vue')) {
      const request = `const { data } = await axios.get(rewriteGithubUrl(form.iconCollectionUrl), {
      timeout: getApiRequestTimeout(),
    });`;
      if (!source.includes(request) || !source.includes('import axios from "axios";'))
        throw new Error('上游图标仓库请求已更改');
      return source
        .replace('import axios from "axios";', "import { fetchIconCollection } from 'vault-transport';")
        .replace('import { getApiRequestTimeout } from "@/utils/requestTimeout";', '')
        .replace(request, 'const data = await fetchIconCollection(rewriteGithubUrl(form.iconCollectionUrl));');
    }
    if (normId.endsWith('/src/views/SubEditor.vue')) {
      const patches = [
        ['<script lang="ts" setup>', `<script lang="ts" setup>
import LocalSubscription from 'vault-local-subscription';
const localPending = ref(false);
const deferContentEditor = ref(false);
function prepareContentEditor(content) {
  // Decide only on import or load, never unmount an editor as the user types.
  deferContentEditor.value = (content?.length || 0) > 1024 * 1024;
}
function applyLocal({ content, url }) {
  prepareContentEditor(content);
  Object.assign(form, { source: 'local', mergeSources: '', content, url });
  cmStore.setEditCode('SubEditer', content);
}`],
        [`<nut-form-item
            v-else-if="form.source === 'local'"`, `<LocalSubscription :disabled="isget" :editing="isEditMode"
            @pending="localPending = $event" @apply="applyLocal" />
          <nut-form-item
            v-if="form.source === 'local'"`],
        ['form.content = sourceData.content;', `prepareContentEditor(sourceData.content);
      form.content = sourceData.content;`],
        ['<cmView', `<nut-button v-if="deferContentEditor" plain type="primary" block
                @click="deferContentEditor = false">大文件已载入，可直接保存 · 展开编辑</nut-button>
              <cmView v-else`],
        ['@click="submit"', ':disabled="localPending || isget" @click="submit"'],
        ['@click="compare"', ':disabled="localPending" @click="compare"'],
        [String.raw`console.log('submit.....\n', data);`, ''],
      ];
      for (const [marker, replacement] of patches) {
        if (!source.includes(marker)) throw new Error('上游单条订阅编辑器已更改');
        source = source.replace(marker, replacement);
      }
      return source;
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
config.resolve.alias['vault-download-preview'] = path.join(bridge, 'DownloadPreview.vue');
config.resolve.alias['vault-local-subscription'] = path.join(bridge, 'LocalSubscription.vue');
config.resolve.alias['vault-panel'] = path.join(bridge, 'VaultPanel.vue');
config.resolve.alias['vault-nutstore'] = path.join(bridge, 'nutstore.ts');
config.resolve.alias['vault-nutstore-badge'] = path.join(bridge, 'NutstoreBadge.vue');
config.resolve.alias.vue =
  require.resolve('vue/dist/vue.runtime.esm-bundler.js');
config.define.__INTLIFY_JIT_COMPILATION__ = true;
config.build.outDir = path.join(bridge, 'dist');
config.build.emptyOutDir = true;
await build({ ...config, configFile: false, base: '/' });
