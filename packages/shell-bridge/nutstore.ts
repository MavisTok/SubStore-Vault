import { computed, ref } from 'vue';
import { invoke } from 'vault-transport';

// Shared by the home toolbar, the settings page and the setup dialog.
// Only the native vault holds the saved credentials.
export const bound = ref(false);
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

async function restoreBinding() {
  if (!('__TAURI_INTERNALS__' in window)) return;
  try {
    bound.value = await invoke('nutstore_connected');
    if (bound.value) void checkConnection();
  } catch {
    syncError.value = true;
    syncMessage.value = '无法读取已保存的坚果云设置，请重新绑定。';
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
  bound.value = false;
  conflict.value = null;
}

export async function synchronize(credentials, choice) {
  revision++;
  syncing.value = true;
  conflict.value = null;
  try {
    const result = await invoke('nutstore_sync', { credentials, choice });
    bound.value = true;
    connection.value = 'online';
    if (result.action === 'conflict') conflict.value = result;
    return result;
  } catch (error) {
    connection.value = 'failed';
    // The upload can succeed and save the binding before a concurrent local edit.
    if (!bound.value) bound.value = await invoke('nutstore_connected').catch(() => false);
    throw error;
  } finally {
    syncing.value = false;
  }
}
