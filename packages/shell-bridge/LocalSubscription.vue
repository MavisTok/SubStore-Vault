<template>
  <section class="local-fetch" v-if="form.source">
    <div class="fetch-row">
      <strong>{{ form.source === 'remote' ? '转为本地订阅' : '更新本地订阅' }}</strong>
      <button v-if="!draft" type="button" :disabled="disabled || busy || !sourceUrl" @click="load">
        {{ busy ? '拉取并校验中…' : '本机拉取' }}
      </button>
    </div>
    <input v-if="form.source === 'local' && !form.url && !draft"
      class="source-url" type="url" v-model="manualUrl" autocomplete="off"
      autocorrect="off" autocapitalize="off" spellcheck="false" data-1p-ignore
      aria-label="本机拉取地址" placeholder="可选，粘贴订阅链接从本机拉取" />
    <p v-if="form.source === 'local' && host">订阅源 {{ host }}</p>
    <p v-if="!draft && !message">
      本机直连订阅源，将文件发给当前后端预览。保存后仅使用本地内容，关闭来源合并。
    </p>
    <p v-if="/^http:\/\//i.test(sourceUrl) && !draft" class="failure">HTTP 会明文传输链接和节点，建议使用 HTTPS。</p>
    <p v-if="message" role="status" :class="{ failure }">{{ message }}</p>
    <template v-if="draft">
      <p v-if="draft.nodesOnly">完整配置超过后端上传限制。已提取 Clash 节点，应用后不含分流规则和策略组。</p>
      <p role="status">解析到 {{ draft.nodeCount }} 个节点。{{ form.content ? '应用将替换编辑器中的原内容。' : '' }}保存后仅使用本地内容，不合并远程来源。</p>
      <label>
        <input type="checkbox" v-model="keepUrl" />
        在后端保留原链接（含密钥），便于下次拉取
      </label>
      <div class="fetch-actions">
        <button type="button" class="cancel" @click="reset">取消</button>
        <button type="button" @click="apply">应用到编辑器</button>
      </div>
    </template>
  </section>
</template>

<script setup>
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue';
import { fetchSubscription } from 'vault-transport';

const props = defineProps({ disabled: Boolean, editing: Boolean });
const emit = defineEmits(['pending', 'apply']);
const form = inject('form');
const manualUrl = ref('');
const sourceUrl = computed(() => (form.source === 'local' && !form.url ? manualUrl.value : form.url || '').trim());
const host = computed(() => {
  try { return new URL(sourceUrl.value).host; } catch { return ''; }
});
const busy = ref(false);
const message = ref('');
const failure = ref(false);
const draft = ref(null);
const keepUrl = ref(false);
let version = 0;

function reset() {
  version++;
  busy.value = false;
  message.value = '';
  failure.value = false;
  draft.value = null;
  emit('pending', false);
}

// Ignore late responses after navigation or edits, including manual code changes.
watch(() => [form.source, form.url, manualUrl.value, form.ua, form.content, form.mergeSources], reset, { flush: 'sync' });
onBeforeUnmount(() => { version++; });

async function load() {
  if (busy.value || props.disabled) return;
  reset();
  const request = version;
  busy.value = true;
  emit('pending', true);
  try {
    const result = await fetchSubscription(sourceUrl.value, form.ua);
    if (version !== request) return;
    keepUrl.value = props.editing && !!form.url;
    draft.value = result;
  } catch (error) {
    if (version !== request) return;
    failure.value = true;
    message.value = typeof error === 'string' ? error : '本机拉取失败，请重试';
    emit('pending', false);
  } finally {
    if (version === request) busy.value = false;
  }
}

function apply() {
  const { content, nodeCount } = draft.value;
  const url = keepUrl.value ? sourceUrl.value : '';
  manualUrl.value = '';
  reset();
  emit('apply', { content, url });
  message.value = `已载入 ${nodeCount} 个节点，点击「保存」同步到后端。`;
}
</script>

<style scoped>
.local-fetch {
  margin: 8px 15px 12px;
  padding: 12px;
  background: rgba(128, 128, 128, .08);
  border-radius: 12px;
  font-size: 13px;
  line-height: 1.55;
  color: var(--primary-text-color);
  text-align: left;
}
.fetch-row, .fetch-actions, label { display: flex; align-items: center; gap: 8px; }
.fetch-row { justify-content: space-between; flex-wrap: wrap; }
.fetch-actions { justify-content: flex-end; margin-top: 10px; }
label { margin-top: 8px; cursor: pointer; }
.source-url {
  width: 100%;
  box-sizing: border-box;
  margin-top: 8px;
  padding: 8px;
  color: inherit;
  background: transparent;
  border: 1px solid rgba(128, 128, 128, .45);
  border-radius: 8px;
  font: inherit;
}
label input { flex: none; width: 16px; height: 16px; accent-color: var(--primary-color); }
p { margin: 6px 0 0; opacity: .85; overflow-wrap: anywhere; }
.failure { color: #d54b36; opacity: 1; }
button {
  cursor: pointer;
  color: white;
  background: var(--primary-color);
  border: none;
  padding: 7px 13px;
  border-radius: 18px;
  font: inherit;
  font-weight: 600;
}
button.cancel { color: inherit; background: transparent; }
button:disabled { opacity: .5; cursor: default; }
</style>
