<template>
  <Teleport to="body">
    <Transition name="vault-modal-fade">
      <div
        v-if="modelValue"
        class="vault-modal-backdrop"
        role="dialog"
        aria-modal="true"
        aria-label="后端连接管理"
      >
        <div class="vault-modal-sheet" @click.stop>
          <VaultPanel
            mode="modal"
            :external-error="urlApiError"
            @close="dismiss"
          />
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup>
import { watchEffect } from 'vue';
import VaultPanel from 'vault-panel';

const props = defineProps({
  modelValue: Boolean,
  urlApiError: String,
  urlApiValue: String,
  connectionCycle: Number,
});

const emit = defineEmits(['update:modelValue']);

function dismiss() {
  if (props.connectionCycle) {
    sessionStorage.setItem(
      'skippedConnectionCycle',
      String(props.connectionCycle),
    );
  }
  localStorage.setItem('backendConfigured', 'true');
  localStorage.setItem('magicPathConfigured', 'true');
  sessionStorage.removeItem('showMagicPathDialog');
  emit('update:modelValue', false);
}

watchEffect(() => {
  if (typeof document !== 'undefined') {
    document.body.style.overflow = props.modelValue ? 'hidden' : '';
  }
});
</script>

<style scoped>
.vault-modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 12000;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: max(14px, env(safe-area-inset-top, 0px))
    max(14px, env(safe-area-inset-right, 0px))
    max(14px, env(safe-area-inset-bottom, 0px))
    max(14px, env(safe-area-inset-left, 0px));
  background: rgba(8, 11, 18, 0.62);
  backdrop-filter: blur(10px);
  -webkit-backdrop-filter: blur(10px);
  overscroll-behavior: contain;
}

.vault-modal-sheet {
  width: min(100%, 540px);
  max-height: min(88vh, 760px);
  max-height: min(90dvh, 760px);
  overflow-y: auto;
  -webkit-overflow-scrolling: touch;
  overscroll-behavior: contain;
  border-radius: 20px;
  background: var(--dialog-color, var(--card-color, #1e1f24));
  border: 1px solid rgba(128, 136, 152, 0.18);
  box-shadow:
    0 24px 64px rgba(0, 0, 0, 0.34),
    0 2px 8px rgba(0, 0, 0, 0.12);
  scrollbar-width: thin;
}

@media (min-width: 768px) {
  .vault-modal-sheet {
    width: min(100%, 620px);
    max-height: min(86dvh, 820px);
  }
}

@media (max-width: 480px) {
  .vault-modal-backdrop {
    padding: 10px;
  }

  .vault-modal-sheet {
    border-radius: 16px;
    max-height: 92dvh;
  }
}

@media (max-height: 520px) {
  .vault-modal-backdrop {
    align-items: flex-start;
    padding-top: 8px;
    padding-bottom: 8px;
  }

  .vault-modal-sheet {
    max-height: 96dvh;
  }
}

.vault-modal-fade-enter-active,
.vault-modal-fade-leave-active {
  transition:
    opacity 0.2s ease,
    transform 0.2s ease;
}

.vault-modal-fade-enter-from,
.vault-modal-fade-leave-to {
  opacity: 0;
}

.vault-modal-fade-enter-from .vault-modal-sheet,
.vault-modal-fade-leave-to .vault-modal-sheet {
  transform: translateY(10px) scale(0.98);
}
</style>
