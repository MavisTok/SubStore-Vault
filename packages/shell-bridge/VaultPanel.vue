<template>
  <section class="vp-root" :class="{ 'is-modal': mode === 'modal' }">
    <!-- 顶部品牌与状态头 -->
    <header class="vp-header">
      <div class="vp-brand">
        <div class="vp-shield-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
            <path d="M9 12l2 2 4-4" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </div>
        <div class="vp-brand-text">
          <div class="vp-title-row">
            <h2>{{ apple ? 'Sub-Store Vault' : '后端连接中心' }}</h2>
          </div>
          <p class="vp-subtitle">
            {{ locked ? '输入启动口令以继续' : rows.length ? '选择一个后端来管理订阅。' : '添加第一个后端，开始管理订阅。' }}
          </p>
        </div>
      </div>

      <div class="vp-header-actions">
        <button
          v-if="!locked && rows.length"
          type="button"
          class="vp-icon-btn"
          :disabled="busy"
          title="测试全部后端延迟"
          @click="probe"
        >
          <svg
            :class="{ 'vp-spin': probing }"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <path d="M21 12a9 9 0 1 1-2.64-6.36" stroke-linecap="round" />
            <polyline points="21 3 21 9 15 9" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>测速</span>
        </button>

        <button
          v-if="mode === 'modal'"
          type="button"
          class="vp-close-btn"
          title="稍后配置"
          aria-label="关闭窗口"
          @click="$emit('close')"
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <line x1="18" y1="6" x2="6" y2="18" stroke-linecap="round" />
            <line x1="6" y1="6" x2="18" y2="18" stroke-linecap="round" />
          </svg>
        </button>
      </div>
    </header>

    <!-- 提示横幅 -->
    <Transition name="vp-slide">
      <div
        v-if="bannerText"
        class="vp-alert"
        :class="`is-${bannerType}`"
        role="status"
        aria-live="polite"
      >
        <span class="vp-alert-dot"></span>
        <span class="vp-alert-text">{{ bannerText }}</span>
        <button type="button" class="vp-alert-close" @click="clearMessage">×</button>
      </div>
    </Transition>

    <!-- 锁定态视图 -->
    <div v-if="locked" class="vp-card vp-lock-card">
      <div class="vp-lock-badge">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <rect x="4" y="11" width="16" height="10" rx="2" />
          <path d="M8 11V7a4 4 0 0 1 8 0v4" />
        </svg>
      </div>
      <h3>保险箱已上锁</h3>
      <p>当前连接凭证受启动口令加密保护，请输入口令解锁后自动重连后端。</p>

      <form class="vp-form" @submit.prevent="unlock">
        <div class="vp-field">
          <div class="vp-input-wrap">
            <input
              v-model="unlockPass"
              :type="showUnlockPass ? 'text' : 'password'"
              placeholder="输入启动口令..."
              autocomplete="off"
              required
            />
            <button
              type="button"
              class="vp-eye-btn"
              tabindex="-1"
              @click="showUnlockPass = !showUnlockPass"
            >
              {{ showUnlockPass ? '隐藏' : '显示' }}
            </button>
          </div>
        </div>
        <button type="submit" class="vp-btn vp-btn-primary vp-btn-block" :disabled="busy || !unlockPass">
          {{ busy ? '正在验证口令...' : '解锁并连接' }}
        </button>
      </form>
    </div>

    <!-- 已解锁主视图 -->
    <template v-else>
      <!-- 已保存的后端列表 -->
      <div v-if="rows.length" class="vp-section">
        <div class="vp-section-head">
          <span class="vp-section-title">已保存后端 ({{ rows.length }})</span>
          <button
            v-if="!showAddForm && !editing"
            type="button"
            class="vp-link-btn"
            @click="openNewForm"
          >
            + 新增后端
          </button>
        </div>

        <div class="vp-backend-list">
          <div
            v-for="row in rows"
            :key="row.id"
            class="vp-backend-card"
            :class="{
              'is-active': row.isActive,
              'is-editing': editing === row.id,
            }"
          >
            <div class="vp-backend-main">
              <div class="vp-backend-title-line">
                <span
                  class="vp-status-dot"
                  :class="probeClass(row.id, row.isActive)"
                ></span>
                <strong class="vp-backend-name">{{ row.name }}</strong>
                <span v-if="row.isActive" class="vp-badge vp-badge-active">当前连接</span>
                <span class="vp-badge" :class="row.isHttps ? 'vp-badge-https' : 'vp-badge-http'">
                  {{ row.isHttps ? 'HTTPS' : 'HTTP' }}
                </span>
                <span v-if="row.hasCertPin" class="vp-badge vp-badge-pin">证书锁定</span>
              </div>

              <div class="vp-backend-meta">
                <span>地址与路径已加密隐藏 ({{ row.maskedEndpoint }})</span>
                <template v-if="results[row.id]">
                  <span class="vp-meta-sep">·</span>
                  <span
                    class="vp-probe-tag"
                    :class="results[row.id].ok ? 'is-ok' : 'is-fail'"
                  >
                    {{
                      results[row.id].ok
                        ? `${results[row.id].latencyMs} ms` +
                          (results[row.id].version ? ` · v${results[row.id].version}` : '')
                        : results[row.id].error || '不可达'
                    }}
                  </span>
                </template>
              </div>
            </div>

            <div class="vp-backend-ops">
              <template v-if="confirmDeleteId === row.id">
                <button
                  type="button"
                  class="vp-btn vp-btn-danger vp-btn-sm"
                  :disabled="busy"
                  @click="confirmRemove(row.id)"
                >
                  确认删除
                </button>
                <button
                  type="button"
                  class="vp-btn vp-btn-ghost vp-btn-sm"
                  :disabled="busy"
                  @click="confirmDeleteId = null"
                >
                  取消
                </button>
              </template>
              <template v-else>
                <button
                  v-if="!row.isActive"
                  type="button"
                  class="vp-btn vp-btn-soft-primary vp-btn-sm"
                  :disabled="busy"
                  @click="change('switch_backend', row.id)"
                >
                  切换
                </button>
                <button
                  type="button"
                  class="vp-btn vp-btn-ghost vp-btn-sm"
                  :disabled="busy"
                  @click="edit(row)"
                >
                  编辑
                </button>
                <button
                  type="button"
                  class="vp-btn vp-btn-ghost-danger vp-btn-sm"
                  :disabled="busy"
                  @click="confirmDeleteId = row.id"
                >
                  删除
                </button>
              </template>
            </div>
          </div>
        </div>
      </div>

      <!-- 新增 / 编辑连接表单卡片 -->
      <div v-if="!rows.length || showAddForm || editing" class="vp-card vp-form-card">
        <div class="vp-card-head">
          <div>
            <h3>{{ editing ? '编辑后端配置' : rows.length ? '新增后端连接' : '添加首个 Sub-Store 后端' }}</h3>
            <p v-if="apple">
              {{ editing ? '可单独修改名称，或选择更换连接地址。' : '先为连接取名，下一步在系统安全窗口输入地址。' }}
            </p>
            <p v-else>
              支持完整地址 <code>https://域名/密钥路径</code>、局域网 <code>IP:端口/路径</code> 或粘贴 <code>?api=</code> 链接
            </p>
          </div>
          <button
            v-if="rows.length && (showAddForm || editing)"
            type="button"
            class="vp-text-btn"
            @click="resetForm"
          >
            收起
          </button>
        </div>

        <form class="vp-form" @submit.prevent="saveBackend">
          <div class="vp-field">
            <label class="vp-label">后端名称</label>
            <div class="vp-input-wrap">
              <input
                v-model.trim="name"
                type="text"
                maxlength="80"
                required
                autocomplete="off"
                placeholder="例如：主力 VPS / 家里软路由"
              />
            </div>
          </div>

          <label v-if="apple && editing" class="vp-check">
            <input v-model="replaceUrl" type="checkbox" />
            <span>更换连接地址</span>
          </label>
          <div v-else-if="!apple" class="vp-field">
            <div class="vp-label-row">
              <label class="vp-label">
                后端连接地址
                <span v-if="editing" class="vp-optional">（留空则保留原加密地址不变）</span>
              </label>
            </div>
            <div class="vp-input-wrap">
              <input
                v-model.trim="endpointUrl"
                :type="showUrl ? 'text' : 'password'"
                :required="!editing"
                autocomplete="off"
                spellcheck="false"
                :placeholder="
                  editing
                    ? '如需更换连接请输入新地址，仅改名请留空'
                    : 'https://example.com:3001/你的密钥路径'
                "
              />
              <button
                type="button"
                class="vp-eye-btn"
                tabindex="-1"
                @click="showUrl = !showUrl"
              >
                {{ showUrl ? '隐藏' : '显示' }}
              </button>
            </div>

            <div v-if="urlHint" class="vp-format-hint" :class="{ 'is-warn': urlHint.warn }">
              <span>{{ urlHint.text }}</span>
            </div>
          </div>

          <!-- 高级安全选项折叠 -->
          <div class="vp-adv-box">
            <button
              type="button"
              class="vp-adv-toggle"
              :aria-expanded="showAdvanced"
              @click="showAdvanced = !showAdvanced"
            >
              <span>高级安全与校验选项</span>
              <span class="vp-chevron" :class="{ 'is-open': showAdvanced }">▾</span>
            </button>

            <div v-if="showAdvanced" class="vp-adv-body">
              <div class="vp-field">
                <label class="vp-label">
                  HTTPS 叶证书 SHA-256 指纹锁定
                  <span class="vp-optional">（可选，防中间人抓包）</span>
                </label>
                <div class="vp-input-wrap">
                  <input
                    v-model.trim="pin"
                    type="text"
                    pattern="[0-9A-Fa-f]{64}"
                    autocomplete="off"
                    spellcheck="false"
                    placeholder="64 位十六进制 SHA-256 指纹（不锁定请留空）"
                  />
                </div>
              </div>

              <div class="vp-check-group">
                <label class="vp-check">
                  <input v-model="verifyBeforeSave" type="checkbox" />
                  <span>保存前自动握手验证后端连通性 (<code>/api/utils/env</code>)</span>
                </label>
                <label v-if="!editing" class="vp-check">
                  <input v-model="activateAfterSave" type="checkbox" />
                  <span>保存成功后立即切换至此后端</span>
                </label>
              </div>
            </div>
          </div>

          <div class="vp-submit-row">
            <button type="submit" class="vp-btn vp-btn-primary vp-btn-lg" :disabled="busy">
              <template v-if="apple && (!editing || replaceUrl)">
                {{ busy ? '正在配置连接…' : '输入地址并保存' }}
              </template>
              <template v-else>
              {{
                busy
                  ? verifyBeforeSave && endpointUrl
                    ? '正在安全握手验证...'
                    : '正在加密保存...'
                  : editing
                    ? '保存修改'
                    : '安全保存并连接'
              }}
              </template>
            </button>
            <button
              v-if="editing"
              type="button"
              class="vp-btn vp-btn-ghost vp-btn-lg"
              :disabled="busy"
              @click="resetForm"
            >
              取消编辑
            </button>
            <button
              v-else-if="mode === 'modal'"
              type="button"
              class="vp-btn vp-btn-ghost vp-btn-lg"
              :disabled="busy"
              @click="$emit('close')"
            >
              稍后配置
            </button>
          </div>
        </form>
      </div>

      <!-- 安全工具栏 -->
      <div ref="toolsCard" class="vp-tools-card vp-card">
        <div class="vp-tabs" role="tablist">
          <button
            type="button"
            role="tab"
            class="vp-tab"
            :class="{ 'is-active': activeToolTab === 'backup' }"
            :aria-selected="activeToolTab === 'backup'"
            @click="activeToolTab = 'backup'"
          >
            备份与恢复
          </button>
          <button
            type="button"
            role="tab"
            class="vp-tab"
            :class="{ 'is-active': activeToolTab === 'nutstore' }"
            :aria-selected="activeToolTab === 'nutstore'"
            @click="activeToolTab = 'nutstore'"
          >
            云同步
            <span v-if="bound && cloudState === 'online'" class="vp-dot-on"></span>
          </button>
          <button
            type="button"
            role="tab"
            class="vp-tab"
            :class="{ 'is-active': activeToolTab === 'password' }"
            :aria-selected="activeToolTab === 'password'"
            @click="activeToolTab = 'password'"
          >
            启动口令锁
            <span v-if="protectedVault" class="vp-dot-on"></span>
          </button>
        </div>

        <!-- Tab 1: 加密备份 -->
        <div v-if="activeToolTab === 'backup'" class="vp-tab-body">
          <p class="vp-tool-desc">
            <template v-if="apple">用独立口令加密备份。换设备时，选择 <code>.ssvault</code> 文件并输入同一口令即可恢复。</template>
            <template v-else>将所有后端连接加密导出为 <code>.ssvault</code> 文件（Argon2id + AES-256-GCM），用于跨电脑/手机迁移或重装系统后一键恢复。</template>
          </p>
          <div class="vp-field">
            <div class="vp-input-wrap">
              <input
                v-model="backupPass"
                :type="showBackupPass ? 'text' : 'password'"
                autocomplete="off"
                placeholder="输入备份加密 / 解密口令..."
              />
              <button
                type="button"
                class="vp-eye-btn"
                tabindex="-1"
                @click="showBackupPass = !showBackupPass"
              >
                {{ showBackupPass ? '隐藏' : '显示' }}
              </button>
            </div>
          </div>

          <div class="vp-btn-grid">
            <button
              type="button"
              class="vp-btn vp-btn-soft-primary"
              :disabled="busy || !backupPass || !rows.length"
              @click="runBackup(false)"
            >
              导出加密备份
            </button>

            <template v-if="confirmRestore && rows.length">
              <button
                type="button"
                class="vp-btn vp-btn-danger"
                :disabled="busy || !backupPass"
                @click="runBackup(true)"
              >
                确认覆盖并恢复
              </button>
            </template>
            <button
              v-else
              type="button"
              class="vp-btn vp-btn-ghost"
              :disabled="busy || !backupPass"
              @click="rows.length ? (confirmRestore = true) : runBackup(true)"
            >
              从备份文件恢复
            </button>
          </div>
          <p v-if="confirmRestore && rows.length" class="vp-micro-tip">
            提示：恢复操作将用备份文件中的后端列表替换当前列表。
            <button type="button" class="vp-inline-cancel" @click="confirmRestore = false">取消</button>
          </p>
        </div>

        <div v-else-if="activeToolTab === 'nutstore'" class="vp-tab-body">
          <p class="vp-tool-desc">
            仅同步加密的后端连接和当前选择，不包含服务器上的订阅和文件。
            {{ bound ? providerName + ' ' + cloudLabel + '。' : '首次同步时，若一端为空，将使用另一端的配置。' }}
          </p>
          <p v-if="!bindingLoaded" class="vp-tool-desc">{{ syncError ? '请重新打开应用以确认绑定状态。' : '正在读取绑定状态…' }}</p>
          <template v-else-if="!bound">
            <div class="vp-tabs" role="group" aria-label="选择云服务">
              <button v-for="(label, key) in providers" :key="key" type="button" class="vp-tab"
                :class="{ 'is-active': selectedProvider === key }" :aria-pressed="selectedProvider === key"
                :disabled="busy" @click="selectedProvider = key">{{ label }}</button>
            </div>
            <p class="vp-tool-desc">本机只能绑定一个云服务。仅在你点击同步时上传或下载配置。</p>
            <form class="vp-form" @submit.prevent="syncCloud()">
              <template v-if="selectedProvider === 'dropbox'">
                <p class="vp-tool-desc vp-dropbox-help">
                  在 dropbox.com/developers/apps 创建自己的 App folder 应用，在 Permissions 勾选并提交
                  files.metadata.read、files.content.read、files.content.write。各设备使用同一 App key，不要输入 App secret。
                </p>
                <label class="vp-input-wrap">
                  <input v-model.trim="appKey" required autocomplete="off" autocapitalize="none" spellcheck="false"
                    :disabled="busy" placeholder="Dropbox App key" aria-label="Dropbox App key" />
                </label>
                <button type="button" class="vp-btn vp-btn-soft-primary" :disabled="busy || !appKey" @click="authorizeDropbox">
                  在浏览器授权 Dropbox ↗
                </button>
                <label class="vp-input-wrap">
                  <input v-model.trim="code" type="password" required autocomplete="off" :disabled="busy || !authorized"
                    placeholder="粘贴浏览器显示的一次性授权码" aria-label="Dropbox 授权码" />
                </label>
              </template>
              <template v-else>
                <button type="button" class="vp-btn vp-btn-soft-primary" :disabled="busy" @click="authorizeNutstore">
                  打开坚果云登录与授权设置 ↗
                </button>
                <p class="vp-tool-desc">
                  登录后在「安全选项 → 第三方应用管理」添加应用密码。该密码可访问云盘文件，请为本应用单独生成，不要输入网页登录密码。
                </p>
                <label class="vp-input-wrap">
                  <input v-model.trim="account" required maxlength="320" autocomplete="off" autocapitalize="none"
                    :disabled="busy" spellcheck="false" placeholder="坚果云账号（邮箱）" aria-label="坚果云账号" />
                </label>
                <label class="vp-input-wrap">
                  <input v-model.trim="appPassword" type="password" required maxlength="512" autocomplete="off"
                    :disabled="busy" placeholder="第三方应用密码" aria-label="第三方应用密码" />
                </label>
              </template>
              <label class="vp-input-wrap">
                <input v-model="syncPass" type="password" required minlength="8" autocomplete="new-password"
                  :disabled="busy" placeholder="独立同步口令（至少 8 位）" aria-label="同步口令" />
              </label>
              <p class="vp-tool-desc">
                新建备份请自设强口令，换设备需使用同一口令。授权信息和同步口令仅在本机加密保存，遗忘后无法找回。
              </p>
              <button type="submit" class="vp-btn vp-btn-primary" :disabled="busy || !canBind">
                {{ syncing ? '正在连接…' : '绑定并同步' }}
              </button>
            </form>
          </template>
          <template v-else-if="conflict">
            <p class="vp-micro-tip" role="alert">
              两端配置不同：本机 {{ rows.length }} 条，云端 {{ conflict.count }} 条。请选择要保留的一份，另一份会被覆盖。建议先导出本机备份。
            </p>
            <div class="vp-btn-grid">
              <button type="button" class="vp-btn vp-btn-ghost" :disabled="busy" @click="syncCloud('local')">保留本机，覆盖云端</button>
              <button type="button" class="vp-btn vp-btn-ghost" :disabled="busy" @click="syncCloud('cloud')">保留云端，覆盖本机</button>
            </div>
            <button type="button" class="vp-text-btn" :disabled="busy" @click="conflict = null">暂不同步</button>
          </template>
          <template v-else>
            <button type="button" class="vp-btn vp-btn-primary" :disabled="busy" @click="syncCloud()">
              {{ syncing ? '正在同步…' : '一键同步' }}
            </button>
            <p class="vp-tool-desc">更换云服务请先解除绑定。解除绑定只清除本机授权和同步口令，不删除云端备份。
              {{ isDropbox ? '彻底撤销访问请在 Dropbox 设置 → 已关联的应用中断开连接。' : '彻底撤销访问请在坚果云删除应用密码。' }}</p>
            <div class="vp-btn-grid">
              <button v-if="!isDropbox" type="button" class="vp-btn vp-btn-ghost" :disabled="busy" @click="authorizeNutstore">管理授权 ↗</button>
              <button type="button" class="vp-btn vp-btn-ghost-danger" :disabled="busy" @click="disconnectCloud">
                {{ confirmDisconnect ? '确认清除本机授权' : '解除绑定' }}
              </button>
            </div>
            <button v-if="confirmDisconnect" type="button" class="vp-text-btn" @click="confirmDisconnect = false">取消</button>
          </template>
          <p v-if="syncMessage" class="vp-tool-desc" :class="{ 'vp-micro-tip': syncError }" role="status">{{ syncMessage }}</p>
        </div>

        <!-- 启动口令锁 -->
        <div v-else class="vp-tab-body">
          <p class="vp-tool-desc">
            {{
              protectedVault
                ? '已启用启动口令保护（窗口切出后台 5 分钟后自动锁定并擦除内存密钥）。'
                : '连接凭据由系统密钥保护。设置启动口令后，每次打开客户端都需要解锁。'
            }}
          </p>

          <div v-if="protectedVault" class="vp-field">
            <label class="vp-label">当前启动口令</label>
            <div class="vp-input-wrap">
              <input
                v-model="oldPass"
                type="password"
                autocomplete="off"
                placeholder="输入当前口令..."
              />
            </div>
          </div>

          <div class="vp-field">
            <label class="vp-label">
              {{ protectedVault ? '新启动口令（留空则关闭口令锁）' : '设置新启动口令' }}
            </label>
            <div class="vp-input-wrap">
              <input
                v-model="newPass"
                type="password"
                autocomplete="new-password"
                :placeholder="protectedVault ? '输入新口令，或留空关闭口令保护' : '输入启动口令...'"
              />
            </div>
          </div>

          <div class="vp-btn-grid">
            <button
              type="button"
              class="vp-btn vp-btn-soft-primary"
              :disabled="busy || (!newPass && !protectedVault) || (protectedVault && !oldPass)"
              @click="setPassword"
            >
              {{ protectedVault && !newPass ? '关闭启动口令' : '保存口令设置' }}
            </button>
            <button
              v-if="protectedVault"
              type="button"
              class="vp-btn vp-btn-ghost"
              :disabled="busy"
              @click="change('lock_vault')"
            >
              立即锁定保险箱
            </button>
          </div>
        </div>
      </div>
    </template>
  </section>
</template>

<script setup>
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { invoke } from 'vault-transport';
import {
  bindingLoaded, bindingReady, bound, clearBinding, cloudLabel, cloudState, conflict,
  isDropbox, providerName, providers,
  synchronize, syncing, syncMessage, syncError,
} from 'vault-nutstore';

const props = defineProps({
  openSync: Boolean,
  mode: {
    type: String,
    default: 'page', // 'page' | 'modal'
  },
  externalError: {
    type: String,
    default: '',
  },
});

defineEmits(['close']);

const apple = Boolean(window.__VAULT_APPLE__);
const replaceUrl = ref(false);
const rows = ref([]);
const name = ref('');
const endpointUrl = ref('');
const pin = ref('');
const showUrl = ref(false);
const showAdvanced = ref(false);
const verifyBeforeSave = ref(true);
const activateAfterSave = ref(true);
const showAddForm = ref(false);
const editing = ref(null);
const confirmDeleteId = ref(null);

const running = ref(false);
const busy = computed(() => running.value || syncing.value);
const probing = ref(false);
const message = ref('');
const messageType = ref('info'); // 'success' | 'error' | 'info'
const dismissedExternal = ref(false);
const results = ref({});

const locked = ref(false);
const protectedVault = ref(false);
const unlockPass = ref('');
const showUnlockPass = ref(false);

const toolsCard = ref(null);
const activeToolTab = ref(props.openSync ? 'nutstore' : 'backup');
const account = ref('');
const appPassword = ref('');
const selectedProvider = ref('nutstore');
const appKey = ref('');
const code = ref('');
const authorized = ref(false);
const syncPass = ref('');
const canBind = computed(() => syncPass.value.length >= 8 && (selectedProvider.value === 'dropbox'
  ? authorized.value && appKey.value && code.value : account.value && appPassword.value));
const confirmDisconnect = ref(false);

function resetAuthorization() {
  authorized.value = false;
  code.value = '';
}

function clearCredentials() {
  account.value = appPassword.value = syncPass.value = appKey.value = '';
  resetAuthorization();
}

watch(appKey, resetAuthorization);
watch([activeToolTab, selectedProvider], () => {
  clearCredentials();
  confirmDisconnect.value = false;
  if (!bound.value && bindingLoaded.value) {
    syncMessage.value = '';
    syncError.value = false;
  }
});

const backupPass = ref('');
const showBackupPass = ref(false);
const confirmRestore = ref(false);
const oldPass = ref('');
const newPass = ref('');

const bannerText = computed(() => {
  if (message.value) return message.value;
  if (!dismissedExternal.value && props.externalError) return props.externalError;
  return '';
});

const bannerType = computed(() => {
  if (message.value) return messageType.value;
  if (props.externalError) return 'error';
  return 'info';
});

const urlHint = computed(() => {
  const raw = endpointUrl.value.trim();
  if (!raw) return null;
  if (raw.includes('?api=') || raw.includes('&api=')) {
    return {
      warn: false,
      text: '已识别 Sub-Store 一键配置链接，保存时将自动提取 ?api= 中的后端地址',
    };
  }
  const normalized = raw.includes('://') ? raw : `http://${raw}`;
  try {
    const parsed = new URL(normalized);
    if (!['http:', 'https:'].includes(parsed.protocol)) {
      return { warn: true, text: '仅支持 http:// 或 https:// 协议' };
    }
    const hasPath = parsed.pathname && parsed.pathname !== '/';
    const protoLabel = parsed.protocol === 'https:' ? 'HTTPS 加密传输' : 'HTTP 直连传输';
    const pathLabel = hasPath ? '含独立密钥路径' : '根路径模式 (/)';
    return { warn: false, text: `格式有效：${protoLabel} · ${pathLabel}` };
  } catch {
    return { warn: true, text: '地址格式不完整，请输入如 https://域名:端口/密钥路径' };
  }
});

function setNotice(text, type = 'info') {
  message.value = String(text || '').replace(/^Error:\s*/i, '');
  messageType.value = type;
}

function clearMessage() {
  message.value = '';
  dismissedExternal.value = true;
}

function probeClass(id, isActive) {
  const r = results.value[id];
  if (!r) return isActive ? 'is-active' : 'is-idle';
  return r.ok ? 'is-ok' : 'is-fail';
}

async function run(fn, { initial = false } = {}) {
  if (running.value || (!initial && syncing.value)) return;
  running.value = true;
  message.value = '';
  try {
    await fn();
  } catch (e) {
    if (!apple || String(e) !== '已取消输入地址') setNotice(e, 'error');
  } finally {
    running.value = false;
  }
}

onMounted(async () => {
  await run(async () => {
    try {
      rows.value = await invoke('list_backends');
      protectedVault.value = await invoke('password_enabled');
      await bindingReady;
      if (!rows.value.length) {
        showAddForm.value = true;
      }
    } catch (e) {
      if (String(e).includes('保险箱已上锁')) {
        locked.value = true;
        return;
      }
      throw e;
    }
  }, { initial: true });
  if (!locked.value && rows.value.length) {
    void probeSilent();
  }
  if (props.openSync) {
    await nextTick();
    toolsCard.value?.scrollIntoView({ block: 'center' });
  }
});

async function probeSilent() {
  try {
    probing.value = true;
    const values = await invoke('probe_backends');
    results.value = Object.fromEntries(values.map((v) => [v.id, v]));
  } catch {
    // ignore background probe failure
  } finally {
    probing.value = false;
  }
}

function probe() {
  return run(async () => {
    probing.value = true;
    try {
      const values = await invoke('probe_backends');
      results.value = Object.fromEntries(values.map((v) => [v.id, v]));
      const okCount = values.filter((v) => v.ok).length;
      setNotice(
        `测速完成：${okCount}/${values.length} 个后端在线`,
        okCount === values.length ? 'success' : okCount > 0 ? 'info' : 'error',
      );
    } finally {
      probing.value = false;
    }
  });
}

function unlock() {
  return run(async () => {
    const pass = unlockPass.value;
    unlockPass.value = '';
    await invoke('unlock_vault', { password: pass });
    location.reload();
  });
}

function openNewForm() {
  editing.value = null;
  name.value = '';
  endpointUrl.value = '';
  pin.value = '';
  showUrl.value = false;
  replaceUrl.value = false;
  showAddForm.value = true;
  clearMessage();
}

function edit(row) {
  editing.value = row.id;
  showAddForm.value = true;
  name.value = row.name;
  endpointUrl.value = '';
  pin.value = '';
  showUrl.value = false;
  replaceUrl.value = false;
  if (row.hasCertPin) {
    showAdvanced.value = true;
    setNotice('该后端已启用证书指纹锁定；编辑时若留空指纹将移除证书锁定。', 'info');
  } else {
    clearMessage();
  }
}

function resetForm() {
  editing.value = null;
  name.value = '';
  endpointUrl.value = '';
  pin.value = '';
  showUrl.value = false;
  replaceUrl.value = false;
  showAddForm.value = false;
  clearMessage();
}

function saveBackend() {
  return run(async () => {
    const secretUrl = endpointUrl.value.trim();
    await invoke('add_backend', {
      name: name.value,
      url: apple ? null : secretUrl || null,
      replaceUrl: apple && replaceUrl.value,
      pin: pin.value || null,
      id: editing.value,
      verify: verifyBeforeSave.value,
      activate: editing.value ? undefined : activateAfterSave.value,
    });
    // Immediately wipe input state from WebView memory after Rust seals it
    endpointUrl.value = '';
    pin.value = '';
    localStorage.setItem('backendConfigured', 'true');
    localStorage.setItem('magicPathConfigured', 'true');
    sessionStorage.removeItem('showMagicPathDialog');
    location.reload();
  });
}

function change(command, id) {
  return run(async () => {
    await invoke(command, id ? { id } : {});
    location.reload();
  });
}

function confirmRemove(id) {
  confirmDeleteId.value = null;
  return change('delete_backend', id);
}

function runBackup(restore) {
  return run(async () => {
    const pass = backupPass.value;
    confirmRestore.value = false;
    const done = await invoke(restore ? 'import_backup' : 'export_backup', {
      password: pass,
    });
    if (done) {
      backupPass.value = '';
      if (restore) {
        localStorage.setItem('backendConfigured', 'true');
        location.reload();
      } else {
        setNotice('加密备份文件 (.ssvault) 已安全导出', 'success');
      }
    }
  });
}

function runCloud(action) {
  return run(async () => {
    confirmDisconnect.value = false;
    syncError.value = false;
    syncMessage.value = '';
    try {
      await action();
    } catch (e) {
      syncError.value = true;
      syncMessage.value = String(e);
    }
  });
}

function authorizeNutstore() {
  return runCloud(() => invoke('nutstore_authorize'));
}

function authorizeDropbox() {
  return runCloud(async () => {
    resetAuthorization();
    const key = appKey.value;
    await invoke('dropbox_authorize', { appKey: key });
    authorized.value = key === appKey.value;
  });
}

function disconnectCloud() {
  if (!confirmDisconnect.value) {
    confirmDisconnect.value = true;
    return;
  }
  return runCloud(async () => {
    await invoke('nutstore_disconnect');
    clearBinding();
    syncMessage.value = '已清除本机授权，云端备份未删除。';
  });
}

function syncCloud(side) {
  if (!bound.value && !canBind.value) return;
  return runCloud(async () => {
    const credentials = bound.value ? null : selectedProvider.value === 'dropbox'
      ? { appKey: appKey.value, code: code.value, passphrase: syncPass.value }
      : { account: account.value, appPassword: appPassword.value, passphrase: syncPass.value };
    const choice = side ? { [side]: conflict.value.token } : null;
    const result = await synchronize(credentials, choice).finally(() => {
      if (bound.value || !bindingLoaded.value) clearCredentials();
      else resetAuthorization();
    });
    if (result.action === 'conflict') return;
    if (result.action === 'downloaded') {
      if (await invoke('list_backends').then((items) => items.length)) {
        localStorage.setItem('backendConfigured', 'true');
        localStorage.setItem('magicPathConfigured', 'true');
        sessionStorage.removeItem('showMagicPathDialog');
      } else {
        localStorage.removeItem('backendConfigured');
        localStorage.removeItem('magicPathConfigured');
      }
      location.reload();
    } else {
      syncMessage.value = result.action === 'uploaded' ? `已上传加密配置到${providerName.value}。` : '两端配置一致，无需更新。';
    }
  });
}

function setPassword() {
  return run(async () => {
    const args = { old: oldPass.value, new: newPass.value };
    await invoke('set_startup_password', args);
    oldPass.value = '';
    newPass.value = '';
    protectedVault.value = Boolean(args.new);
    setNotice(
      args.new ? '启动口令已启用，下次启动将要求验证口令' : '已关闭启动口令保护',
      'success',
    );
  });
}
</script>

<style scoped>
.vp-root {
  --vp-accent: var(--primary-color, #478ef2);
  --vp-accent-end: var(--primary-color-end, #496af2);
  --vp-ok: var(--succeed-color, #22c55e);
  --vp-err: var(--danger-color, #ef4444);
  --vp-surface: var(--card-color, #ffffff);
  --vp-bg: var(--background-color, #f4f5f7);
  --vp-text-1: var(--primary-text-color, #1f2329);
  --vp-text-2: var(--second-text-color, #4e5969);
  --vp-text-3: var(--comment-text-color, #86909c);
  --vp-border: rgba(128, 136, 152, 0.18);
  --vp-input-bg: rgba(128, 136, 152, 0.08);

  max-width: 680px;
  margin: 0 auto;
  padding: 6px 2px;
  color: var(--vp-text-1);
  font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', 'PingFang SC',
    'Microsoft YaHei UI', sans-serif;
  line-height: 1.5;
  box-sizing: border-box;
}

.vp-root.is-modal {
  padding: 22px 22px 20px;
}

/* Header */
.vp-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 16px;
}

.vp-brand {
  display: flex;
  align-items: center;
  gap: 13px;
  min-width: 0;
}

.vp-shield-icon {
  flex-shrink: 0;
  width: 42px;
  height: 42px;
  border-radius: 12px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: #fff;
  background: linear-gradient(135deg, var(--vp-accent) 0%, var(--vp-accent-end) 100%);
  box-shadow: 0 6px 16px rgba(71, 142, 242, 0.28);
}

.vp-shield-icon svg {
  width: 22px;
  height: 22px;
}

.vp-title-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.vp-title-row h2 {
  margin: 0;
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.01em;
  color: var(--vp-text-1);
}

.vp-pill {
  font-size: 11px;
  font-weight: 600;
  padding: 2px 8px;
  border-radius: 999px;
}

.vp-pill-accent {
  color: var(--vp-accent);
  background: rgba(71, 142, 242, 0.13);
}

.vp-subtitle {
  margin: 3px 0 0;
  font-size: 12px;
  color: var(--vp-text-3);
}

.vp-header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.vp-icon-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 34px;
  padding: 0 11px;
  border-radius: 10px;
  border: 1px solid var(--vp-border);
  background: var(--vp-surface);
  color: var(--vp-text-2);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  transition: all 0.16s ease;
}

.vp-icon-btn:hover:not(:disabled) {
  border-color: var(--vp-accent);
  color: var(--vp-accent);
}

.vp-icon-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.vp-icon-btn svg {
  width: 14px;
  height: 14px;
}

.vp-close-btn {
  width: 34px;
  height: 34px;
  border-radius: 10px;
  border: 1px solid transparent;
  background: var(--vp-input-bg);
  color: var(--vp-text-2);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: all 0.15s ease;
}

.vp-close-btn:hover {
  background: rgba(239, 68, 68, 0.12);
  color: var(--vp-err);
}

.vp-close-btn svg {
  width: 16px;
  height: 16px;
}

@keyframes vp-rotate {
  to {
    transform: rotate(360deg);
  }
}

.vp-spin {
  animation: vp-rotate 0.85s linear infinite;
}

/* Alert Banner */
.vp-alert {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 10px 13px;
  margin-bottom: 14px;
  border-radius: 12px;
  font-size: 13px;
  border: 1px solid var(--vp-border);
  background: var(--vp-surface);
}

.vp-alert.is-error {
  border-color: rgba(239, 68, 68, 0.35);
  background: rgba(239, 68, 68, 0.09);
  color: var(--vp-err);
}

.vp-alert.is-success {
  border-color: rgba(34, 197, 94, 0.35);
  background: rgba(34, 197, 94, 0.09);
  color: var(--vp-ok);
}

.vp-alert.is-info {
  border-color: rgba(71, 142, 242, 0.3);
  background: rgba(71, 142, 242, 0.08);
  color: var(--vp-text-1);
}

.vp-alert-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
  flex-shrink: 0;
}

.vp-alert-text {
  flex: 1;
  word-break: break-word;
}

.vp-alert-close {
  border: 0;
  background: transparent;
  color: inherit;
  font-size: 17px;
  line-height: 1;
  padding: 0 2px;
  opacity: 0.7;
  cursor: pointer;
}

.vp-alert-close:hover {
  opacity: 1;
}

/* Section & Cards */
.vp-section {
  margin-bottom: 16px;
}

.vp-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 9px;
  padding: 0 2px;
}

.vp-section-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--vp-text-3);
  letter-spacing: 0.02em;
}

.vp-link-btn {
  border: 0;
  background: transparent;
  color: var(--vp-accent);
  font-size: 13px;
  font-weight: 600;
  padding: 2px 6px;
  border-radius: 6px;
  cursor: pointer;
}

.vp-link-btn:hover {
  background: rgba(71, 142, 242, 0.1);
}

.vp-card {
  background: var(--vp-surface);
  border: 1px solid var(--vp-border);
  border-radius: 16px;
  padding: 18px;
  margin-bottom: 14px;
  box-shadow: 0 2px 10px rgba(0, 0, 0, 0.03);
}

.vp-root.is-modal .vp-card {
  background: rgba(128, 136, 152, 0.05);
}

/* Backend List */
.vp-backend-list {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.vp-backend-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 13px 15px;
  border-radius: 14px;
  background: var(--vp-surface);
  border: 1px solid var(--vp-border);
  transition: all 0.16s ease;
}

.vp-root.is-modal .vp-backend-card {
  background: rgba(128, 136, 152, 0.05);
}

.vp-backend-card.is-active {
  border-color: rgba(71, 142, 242, 0.55);
  box-shadow: 0 0 0 1px rgba(71, 142, 242, 0.15);
}

.vp-backend-card.is-editing {
  border-style: dashed;
  border-color: var(--vp-accent);
}

.vp-backend-main {
  flex: 1;
  min-width: 0;
}

.vp-backend-title-line {
  display: flex;
  align-items: center;
  gap: 7px;
  flex-wrap: wrap;
}

.vp-status-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
  background: rgba(134, 144, 156, 0.5);
}

.vp-status-dot.is-active {
  background: var(--vp-accent);
  box-shadow: 0 0 0 3px rgba(71, 142, 242, 0.2);
}

.vp-status-dot.is-ok {
  background: var(--vp-ok);
  box-shadow: 0 0 0 3px rgba(34, 197, 94, 0.2);
}

.vp-status-dot.is-fail {
  background: var(--vp-err);
  box-shadow: 0 0 0 3px rgba(239, 68, 68, 0.2);
}

.vp-backend-name {
  font-size: 14.5px;
  font-weight: 600;
  color: var(--vp-text-1);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.vp-badge {
  font-size: 11px;
  font-weight: 600;
  padding: 1px 7px;
  border-radius: 6px;
  line-height: 1.5;
}

.vp-badge-active {
  color: #fff;
  background: linear-gradient(135deg, var(--vp-accent) 0%, var(--vp-accent-end) 100%);
}

.vp-badge-https {
  color: var(--vp-ok);
  background: rgba(34, 197, 94, 0.12);
}

.vp-badge-http {
  color: var(--vp-text-3);
  background: var(--vp-input-bg);
}

.vp-badge-pin {
  color: var(--vp-accent);
  background: rgba(71, 142, 242, 0.12);
}

.vp-backend-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  margin-top: 4px;
  font-size: 12px;
  color: var(--vp-text-3);
}

.vp-probe-tag.is-ok {
  color: var(--vp-ok);
  font-weight: 600;
}

.vp-probe-tag.is-fail {
  color: var(--vp-err);
  font-weight: 500;
}

.vp-backend-ops {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

/* Form Elements */
.vp-card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 14px;
}

.vp-card-head h3 {
  margin: 0;
  font-size: 15.5px;
  font-weight: 700;
  color: var(--vp-text-1);
}

.vp-card-head p {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--vp-text-3);
}

.vp-card-head code,
.vp-tool-desc code,
.vp-check code {
  padding: 1px 5px;
  border-radius: 5px;
  background: var(--vp-input-bg);
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 11.5px;
  color: var(--vp-text-2);
}

.vp-text-btn {
  border: 0;
  background: transparent;
  color: var(--vp-text-3);
  font-size: 12.5px;
  cursor: pointer;
  padding: 2px 6px;
}

.vp-text-btn:hover {
  color: var(--vp-text-1);
}

.vp-form {
  display: flex;
  flex-direction: column;
  gap: 13px;
}

.vp-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.vp-label {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--vp-text-2);
}

.vp-optional {
  font-weight: 400;
  color: var(--vp-text-3);
}

.vp-input-wrap {
  display: flex;
  align-items: center;
  border-radius: 11px;
  border: 1px solid var(--vp-border);
  background: var(--vp-input-bg);
  padding: 0 6px 0 12px;
  transition:
    border-color 0.15s ease,
    box-shadow 0.15s ease;
}

.vp-input-wrap:focus-within {
  border-color: var(--vp-accent);
  box-shadow: 0 0 0 3px rgba(71, 142, 242, 0.14);
}

.vp-input-wrap input {
  flex: 1;
  min-width: 0;
  height: 40px;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--vp-text-1);
  font-size: 13.5px;
}

.vp-input-wrap input::placeholder {
  color: var(--vp-text-3);
}

.vp-eye-btn {
  border: 0;
  background: transparent;
  color: var(--vp-text-3);
  font-size: 12px;
  font-weight: 600;
  padding: 5px 8px;
  border-radius: 7px;
  cursor: pointer;
  flex-shrink: 0;
}

.vp-eye-btn:hover {
  color: var(--vp-accent);
  background: rgba(71, 142, 242, 0.1);
}

.vp-format-hint {
  font-size: 12px;
  color: var(--vp-ok);
  padding-left: 2px;
}

.vp-format-hint.is-warn {
  color: var(--vp-err);
}

/* Advanced Collapsible */
.vp-adv-box {
  border-radius: 11px;
  border: 1px dashed var(--vp-border);
  padding: 8px 12px;
}

.vp-adv-toggle {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  border: 0;
  background: transparent;
  color: var(--vp-text-2);
  font-size: 12.5px;
  font-weight: 600;
  padding: 2px 0;
  cursor: pointer;
}

.vp-chevron {
  transition: transform 0.18s ease;
}

.vp-chevron.is-open {
  transform: rotate(180deg);
}

.vp-adv-body {
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--vp-border);
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.vp-check-group {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.vp-check {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  color: var(--vp-text-2);
  cursor: pointer;
  user-select: none;
}

.vp-check input[type='checkbox'] {
  width: 15px;
  height: 15px;
  accent-color: var(--vp-accent);
  cursor: pointer;
}

/* Buttons */
.vp-submit-row {
  display: flex;
  gap: 9px;
  flex-wrap: wrap;
  margin-top: 2px;
}

.vp-btn {
  border: 1px solid transparent;
  border-radius: 10px;
  font-size: 13px;
  font-weight: 600;
  padding: 8px 15px;
  cursor: pointer;
  transition: all 0.15s ease;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
}

.vp-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.vp-btn-sm {
  padding: 5px 11px;
  font-size: 12px;
  border-radius: 8px;
}

.vp-btn-lg {
  height: 41px;
  padding: 0 20px;
  font-size: 13.5px;
  border-radius: 11px;
}

.vp-btn-block {
  width: 100%;
  height: 41px;
}

.vp-submit-row .vp-btn-primary {
  flex: 1;
  min-width: 160px;
}

.vp-btn-primary {
  color: #fff;
  background: linear-gradient(135deg, var(--vp-accent) 0%, var(--vp-accent-end) 100%);
  box-shadow: 0 4px 12px rgba(71, 142, 242, 0.25);
}

.vp-btn-primary:hover:not(:disabled) {
  filter: brightness(1.06);
}

.vp-btn-soft-primary {
  color: var(--vp-accent);
  background: rgba(71, 142, 242, 0.12);
}

.vp-btn-soft-primary:hover:not(:disabled) {
  background: rgba(71, 142, 242, 0.2);
}

.vp-btn-ghost {
  color: var(--vp-text-2);
  background: var(--vp-input-bg);
  border-color: var(--vp-border);
}

.vp-btn-ghost:hover:not(:disabled) {
  color: var(--vp-text-1);
  border-color: rgba(128, 136, 152, 0.35);
}

.vp-btn-ghost-danger {
  color: var(--vp-text-3);
  background: transparent;
}

.vp-btn-ghost-danger:hover:not(:disabled) {
  color: var(--vp-err);
  background: rgba(239, 68, 68, 0.1);
}

.vp-btn-danger {
  color: #fff;
  background: var(--vp-err);
}

/* Lock View */
.vp-lock-card {
  text-align: center;
  padding: 28px 22px;
}

.vp-lock-badge {
  width: 48px;
  height: 48px;
  margin: 0 auto 12px;
  border-radius: 14px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--vp-accent);
  background: rgba(71, 142, 242, 0.12);
}

.vp-lock-badge svg {
  width: 24px;
  height: 24px;
}

.vp-lock-card h3 {
  margin: 0 0 6px;
  font-size: 16px;
}

.vp-lock-card p {
  margin: 0 0 18px;
  font-size: 12.5px;
  color: var(--vp-text-3);
}

/* Bottom Security Tabs */
.vp-tools-card {
  margin-bottom: 4px;
}

.vp-tabs {
  display: flex;
  gap: 6px;
  padding: 4px;
  border-radius: 11px;
  background: var(--vp-input-bg);
  margin-bottom: 14px;
}

.vp-tab {
  flex: 1;
  padding-inline: 2px;
  height: 33px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--vp-text-3);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  transition: all 0.15s ease;
}

.vp-tab.is-active {
  background: var(--vp-surface);
  color: var(--vp-text-1);
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.08);
}

.vp-dot-on {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--vp-ok);
}

.vp-tab-body {
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.vp-tool-desc {
  margin: 0;
  font-size: 12px;
  color: var(--vp-text-3);
}

.vp-dropbox-help { overflow-wrap: anywhere; }

.vp-btn-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 8px;
}

.vp-micro-tip {
  margin: 0;
  font-size: 12px;
  color: var(--vp-err);
}

.vp-inline-cancel {
  border: 0;
  background: transparent;
  color: var(--vp-text-2);
  text-decoration: underline;
  cursor: pointer;
  font-size: 12px;
}

.vp-slide-enter-active,
.vp-slide-leave-active {
  transition: all 0.18s ease;
}

.vp-slide-enter-from,
.vp-slide-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}

@media (min-width: 900px) {
  .vp-root:not(.is-modal) {
    max-width: 820px;
  }

  .vp-root:not(.is-modal) .vp-backend-list {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(340px, 1fr));
    gap: 12px;
  }
}

@media (pointer: coarse) {
  .vp-input-wrap input {
    height: 44px;
    font-size: 14px;
  }

  .vp-btn-lg,
  .vp-btn-block {
    height: 44px;
  }

  .vp-btn-sm {
    min-height: 34px;
    padding: 6px 13px;
  }

  .vp-icon-btn,
  .vp-close-btn {
    min-height: 38px;
  }
}

@media (max-width: 520px) {
  .vp-root.is-modal {
    padding: 16px 15px 16px;
  }

  .vp-card {
    padding: 15px 14px;
  }

  .vp-backend-card {
    flex-direction: column;
    align-items: stretch;
  }

  .vp-backend-ops {
    justify-content: flex-end;
    padding-top: 6px;
    border-top: 1px solid var(--vp-border);
  }
}
</style>
