<template>
  <div class="vault-settings-page">
    <VaultPanel mode="page" :open-sync="['cloud', 'nutstore'].includes($route.query.tab)" />
  </div>
</template>

<script setup>
import VaultPanel from 'vault-panel';
</script>

<style scoped>
.vault-settings-page {
  min-height: 100%;
  padding: 14px var(--safe-area-side, 16px) 56px;
  box-sizing: border-box;
}
</style>
