<template>
  <button
    v-if="bound"
    class="vault-cloud"
    :data-state="cloudState"
    type="button"
    :aria-label="`${providerName}${cloudLabel}，打开同步设置`"
    :title="`${providerName}${cloudLabel}，打开同步设置`"
    @click.stop="$router.push('/settings/api?tab=cloud')"
  >
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
      stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M6 19a5 5 0 0 1-1-9.9 7 7 0 0 1 13.6 1A4.5 4.5 0 0 1 18 19Z" />
      <path v-if="cloudState === 'online'" d="m9 12.5 2 2 4-4" />
      <path v-else-if="cloudState === 'checking' || cloudState === 'syncing'" d="M9 13h.1m2.9 0h.1m2.9 0h.1" />
      <path v-else d="M12 9v3m0 3v.1" />
    </svg>
    <span>{{ providerName }} {{ cloudLabel }}</span>
  </button>
</template>

<script setup>
import { bound, cloudLabel, cloudState, providerName } from 'vault-nutstore';
</script>

<style scoped>
.vault-cloud {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: 4px;
  padding: 0 9px;
  height: 29px;
  margin-left: 9px;
  border: 0;
  border-radius: 16px;
  color: var(--primary-text-color);
  background: rgba(128, 128, 128, 0.1);
  font: inherit;
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  pointer-events: auto;
}
.vault-cloud:hover { background: rgba(128, 128, 128, 0.18); }
.vault-cloud svg { width: 19px; height: 19px; color: #db8900; }
.vault-cloud[data-state="online"] svg { color: #19a464; }
.vault-cloud:is([data-state="checking"], [data-state="syncing"]) svg { color: var(--primary-color); }
@media (max-width: 560px) {
  .vault-cloud { margin-left: 2px; padding: 0; width: 30px; height: 32px; background: transparent; }
  .vault-cloud span { display: none; }
}
</style>
