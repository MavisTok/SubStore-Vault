import 'vault-apple.css';
import { ref } from 'vue';
import { VIRTUAL, invoke } from 'vault-transport';

export const getHostAPIUrl = () => VIRTUAL;
export const getHostAPIShareBaseUrl = () => VIRTUAL;

const apple = (globalThis as typeof globalThis & { __VAULT_APPLE__?: string }).__VAULT_APPLE__;
if (apple) {
  const root = document.documentElement;
  root.dataset.vaultApple = apple;
  if (!root.dataset.vaultScheme) {
    const dark = window.matchMedia?.('(prefers-color-scheme: dark)').matches;
    root.dataset.vaultScheme = dark ? 'dark' : 'light';
    root.style.colorScheme = root.dataset.vaultScheme;
  }
}

const defaultName = 'Sub-Store Vault';
const activeName = ref(defaultName);
const safeApis = ref([{ name: defaultName, url: VIRTUAL, shareBaseUrl: VIRTUAL }]);

// Populate active backend display name from encrypted vault summaries (zero URL exposure)
export const needsVaultSetup = ref(false);
export const vaultReady = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
  ? invoke('list_backends')
    .then((rows) => {
      const active = rows?.find((r) => r.isActive);
      needsVaultSetup.value = Boolean(apple && !active);
      if (active?.name) {
        activeName.value = active.name;
      }
      if (Array.isArray(rows) && rows.length) {
        safeApis.value = rows.map((r) => ({
          name: r.name,
          url: VIRTUAL,
          shareBaseUrl: VIRTUAL,
        }));
      }
    })
    .catch(() => {
      // A locked vault must be opened before requesting the backend environment.
      needsVaultSetup.value = Boolean(apple);
    })
  : Promise.resolve();

localStorage.setItem(
  'hostAPI',
  JSON.stringify({
    current: defaultName,
    apis: [{ name: defaultName, url: VIRTUAL, shareBaseUrl: VIRTUAL }],
  }),
);

export const useHostAPI = () => ({
  defaultAPI: VIRTUAL,
  apis: safeApis,
  currentUrl: ref(VIRTUAL),
  currentShareBaseUrl: ref(VIRTUAL),
  currentName: activeName,
  setCurrent: async () => {},
  addApi: async () => true,
  deleteApi: async () => {},
  editApi: () => true,
  editApiName: async () => true,
  handleUrlQuery: async ({ errorCb }) => {
    await errorCb?.();
    return false;
  },
});
