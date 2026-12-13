<template>
  <button ref="trigger" class="vault-preview-eye" type="button" :aria-label="'预览 ' + platform" @click.stop="open">
    <slot />
  </button>
  <Teleport v-if="visible" to="body">
    <div class="vault-preview-shade" @click.self="close" @keydown.esc.stop.prevent="close">
      <section class="vault-preview" role="dialog" aria-modal="true" :aria-label="platform + ' 订阅预览'">
        <header>
          <strong>{{ platform }} · 订阅预览</strong>
          <button type="button" :disabled="busy" @click="load">刷新</button>
          <button ref="dismiss" type="button" @click="close">关闭</button>
        </header>
        <div v-if="busy || error" role="status">{{ busy ? '正在读取订阅…' : error }}</div>
        <pre v-else :key="page" tabindex="0">{{ pages[page] }}</pre>
        <footer v-if="pages.length > 1">
          <button type="button" :disabled="!page" @click="page--">上一页</button>
          <span>{{ page + 1 }} / {{ pages.length }}</span>
          <button type="button" :disabled="page + 1 === pages.length" @click="page++">下一页</button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<script setup>
import { nextTick, onBeforeUnmount, ref, shallowRef } from 'vue';
import { previewDownload } from 'vault-transport';

const props = defineProps({ url: String, platform: String });
const trigger = ref(null);
const dismiss = ref(null);
const visible = ref(false);
const busy = ref(false);
const error = ref('');
const pages = shallowRef([]);
const page = ref(0);
let version = 0;

// Keep very large YAML files and single-line Base64 results out of the DOM.
// Prefer whole lines and never split a UTF-16 surrogate pair.
function splitPages(text) {
  const result = [];
  const size = 65536;
  for (let start = 0; start < text.length;) {
    let end = Math.min(start + size, text.length);
    if (end < text.length) {
      const newline = text.lastIndexOf('\n', end - 1);
      if (newline > start + size / 2) end = newline + 1;
      else if (/[\uDC00-\uDFFF]/.test(text[end])) end--;
    }
    result.push(text.slice(start, end));
    start = end;
  }
  return result;
}

async function load() {
  const current = ++version;
  busy.value = true;
  error.value = '';
  page.value = 0;
  pages.value = [];
  try {
    const text = await previewDownload(props.url);
    if (current === version) pages.value = splitPages(text);
  } catch (e) {
    if (current === version)
      error.value = e instanceof Error ? e.message : '无法读取订阅，请检查后端连接后重试。';
  } finally {
    if (current === version) busy.value = false;
  }
}

function open() {
  visible.value = true;
  nextTick(() => dismiss.value?.focus());
  load();
}
function close() {
  version++;
  visible.value = false;
  pages.value = [];
  trigger.value?.focus();
}
onBeforeUnmount(() => { version++; });
</script>

<style scoped>
.vault-preview-eye { display: inline-flex; align-items: center; font-size: inherit; color: inherit; }
.vault-preview-shade {
  position: fixed;
  inset: 0;
  z-index: 2147483646;
  display: grid;
  place-items: center;
  padding: max(12px, env(safe-area-inset-top)) 12px max(12px, env(safe-area-inset-bottom));
  background: rgba(10, 18, 34, .46);
}
.vault-preview {
  box-sizing: border-box;
  width: min(820px, calc(100vw - 24px));
  height: 85vh;
  max-height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--background-color, #fff);
  color: var(--primary-text-color, #222);
  border-radius: 18px;
  overflow: hidden;
  box-shadow: 0 20px 60px rgba(0,0,0,.2);
}
header, footer { display: flex; align-items: center; gap: 8px; padding: 12px; }
header strong { margin-right: auto; font-size: 16px; }
footer { justify-content: center; font-size: 13px; }
.vault-preview button {
  font: inherit; font-size: 14px; cursor: pointer;
  color: var(--primary-color); background: rgba(128,128,128,.1);
  border-radius: 16px; padding: 7px 12px; border: 0; white-space: nowrap;
}
.vault-preview button:disabled { opacity: .5; }
[role="status"] { margin: auto; padding: 20px; text-align: center; }
pre {
  flex: 1; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere;
  margin: 0; padding: 16px; background: rgba(128,128,128,.06);
  font: 13px/1.65 ui-monospace, monospace; text-align: left;
  -webkit-user-select: text; user-select: text; overscroll-behavior: contain;
}
</style>
