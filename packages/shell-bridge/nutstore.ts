import { computed, ref } from 'vue';
import { invoke } from 'vault-transport';

// Shared by the home toolbar, the settings page and the setup dialog.
// Only the native vault holds the saved credentials.
export const providers = { nutstore: '坚果云', dropbox: 'Dropbox' };
const provider = ref<keyof typeof providers | null>(null);
export const bindingLoaded = ref(false);
export const bound = computed(() => provider.value !== null);
export const providerName = computed(() => provider.value ? providers[provider.value] : '');
export const isDropbox = computed(() => provider.value === 'dropbox');
export const conflict = ref<{ token: string; count: number } | null>(null);
export const syncMessage = ref('');
export const syncError = ref(false);
export const syncing = ref(false);
const connection = ref<'checking' | 'online' | 'offline' | 'failed'>('checking');
let revision = 0;

export const cloudState = computed(() => {
  if (syncing.value) return 'syncing';
  if (conflict.value) return 'conflict';
  return connection.value;
});
export const cloudLabel = computed(() => ({
  checking: '验证中',
  online: '已连接',
  offline: '连接失败',
  failed: '同步失败',
  syncing: '同步中',
  conflict: '待处理',
})[cloudState.value]);

async function checkConnection() {
  if (!bound.value || syncing.value || conflict.value) return;
  if (navigator.onLine === false) {
    connection.value = 'offline';
    return;
  }
  const current = ++revision;
  connection.value = 'checking';
  try {
    await invoke('nutstore_check');
    if (current !== revision) return;
    connection.value = 'online';
    syncError.value = false;
    syncMessage.value = '';
  } catch (error) {
    if (current !== revision) return;
    connection.value = 'offline';
    syncError.value = true;
    syncMessage.value = String(error);
  }
}

async function readProvider() {
  const saved = await invoke('cloud_provider');
  if (saved !== null && saved !== 'nutstore' && saved !== 'dropbox') throw new Error('未知云服务');
  provider.value = saved;
  bindingLoaded.value = true;
}

async function restoreBinding() {
  if (!('__TAURI_INTERNALS__' in window)) return;
  try {
    await readProvider();
    if (bound.value) void checkConnection();
  } catch {
    syncError.value = true;
    syncMessage.value = '无法读取本机云同步设置。';
  }
}
export const bindingReady = restoreBinding();

window.addEventListener('offline', () => {
  if (!bound.value || syncing.value || conflict.value) return;
  revision++;
  connection.value = 'offline';
});
window.addEventListener('online', () => {
  if (connection.value === 'offline') void checkConnection();
});

export function clearBinding() {
  revision++;
  provider.value = null;
  conflict.value = null;
}

export async function synchronize(credentials, choice) {
  if (!bindingLoaded.value) throw new Error('无法确认本机云服务绑定状态');
  if (bound.value && credentials) throw new Error('请先解除当前绑定');
  if (!bound.value && !credentials) throw new Error('请先绑定云服务');
  if (syncing.value) throw new Error('正在同步，请稍后再试');
  revision++;
  syncing.value = true;
  conflict.value = null;
  try {
    const result = await invoke('nutstore_sync', { credentials, choice });
    if (credentials) provider.value = 'appKey' in credentials ? 'dropbox' : 'nutstore';
    connection.value = 'online';
    if (result.action === 'conflict') conflict.value = result;
    return result;
  } catch (error) {
    connection.value = 'failed';
    // The upload can succeed and save the binding before a concurrent local edit.
    if (credentials) await readProvider().catch(() => { bindingLoaded.value = false; });
    throw error;
  } finally {
    syncing.value = false;
  }
}
