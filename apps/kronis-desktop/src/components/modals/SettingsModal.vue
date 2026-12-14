<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <h2 class="modal-title">Settings &amp; Import</h2>
      <form @submit.prevent="submitSettings">
        <div class="form-group">
          <label for="cfg-display-name">Display Name</label>
          <input id="cfg-display-name" type="text" v-model="form.display_name" required />
        </div>
        <div class="form-group">
          <label for="cfg-owner">Owner Handle</label>
          <input id="cfg-owner" type="text" v-model="form.owner" required />
        </div>
        <div class="form-group">
          <label for="cfg-space">Active Space</label>
          <input id="cfg-space" type="text" v-model="form.space" required />
        </div>
        <div class="form-group">
          <label for="cfg-hub">Telemetry Hub Address (:11210)</label>
          <input id="cfg-hub" type="text" v-model="form.telemetry_hub_addr" required />
        </div>
        <div class="form-group">
          <label for="cfg-zone">Location Zone (Context Hint)</label>
          <custom-dropdown
            id="cfg-zone"
            v-model="form.location_zone"
            :options="zoneOptions"
          />
        </div>
        <div class="form-group">
          <label for="cfg-weight">Body Weight (kg, for kcal estimation)</label>
          <input id="cfg-weight" type="number" min="30" max="250" step="0.5" v-model.number="form.body_weight_kg" />
        </div>
        <div class="form-group checkbox-row">
          <input id="cfg-gps" type="checkbox" v-model="form.gps_tracking_enabled" />
          <label for="cfg-gps">Enable Smart Workout GPS (Phone first · Watch fallback · skipped in Static Zones)</label>
        </div>
        <div class="divider"></div>
        <div class="form-group">
          <label for="cfg-ai-backend">AI Decision Backend</label>
          <custom-dropdown
            id="cfg-ai-backend"
            v-model="form.ai_backend"
            :options="aiBackendOptions"
          />
        </div>
        <div v-if="form.ai_backend === 'system_one_http'" class="form-group">
          <label for="cfg-sys1-url">System-1 Endpoint URL (Laya / OpenJev)</label>
          <input
            id="cfg-sys1-url"
            type="text"
            v-model="form.system_one_url"
            placeholder="http://127.0.0.1:8090/v1/systemone"
          />
        </div>
        <div v-if="form.ai_backend === 'system_one_http'" class="form-group">
          <label for="cfg-sys1-model">Model Tag (optional)</label>
          <input
            id="cfg-sys1-model"
            type="text"
            v-model="form.system_one_model"
            placeholder="laya-onnx"
          />
        </div>
        <div class="form-group">
          <label for="cfg-watch-menu">Watch App 1-Tap Menu Mode (synced)</label>
          <custom-dropdown
            id="cfg-watch-menu"
            v-model="form.watch_menu_mode"
            :options="watchMenuOptions"
          />
        </div>
        <div class="modal-actions" style="margin-top: 0.75rem">
          <button type="submit" class="btn btn-primary" :disabled="saving">
            {{ saving ? 'Saving...' : 'Save Settings' }}
          </button>
        </div>
      </form>

      <div class="divider"></div>

      <div ref="securitySection" class="security-section">
        <div class="security-head">
          <div>
            <div class="section-label">App Lock Security</div>
            <p class="import-hint" style="margin: 0.2rem 0 0 0">
              Stored locally per device (does not sync across devices).
            </p>
          </div>
          <span class="badge badge-accent">{{ lockState.mode.toUpperCase() }}</span>
        </div>

        <div class="lock-mode-pills">
          <button
            v-for="opt in lockModeOptions"
            :key="opt.id"
            type="button"
            class="btn btn-sm"
            :class="selectedLockMode === opt.id ? 'btn-primary' : ''"
            :disabled="opt.id === 'biometrics' && !effectiveBiometricsAvailable"
            @click="selectLockMode(opt.id)"
          >
            {{ opt.label }}
          </button>
        </div>

        <p v-if="!effectiveBiometricsAvailable" class="import-hint" style="margin-top: 0.35rem">
          {{ lockState.biometrics_label }}
        </p>

        <div
          v-if="lockState.mode === 'password' || lockState.mode === 'pattern'"
          class="lock-config-box"
        >
          <p class="import-hint" style="margin: 0">
            Verify current {{ lockState.mode }} before modifying app lock:
          </p>
          <input
            v-if="lockState.mode === 'password'"
            type="password"
            v-model="currentLockSecret"
            placeholder="Current device password"
            autocomplete="current-password"
          />
          <pattern-pad
            v-else
            hint="Draw current unlock pattern"
            @update="currentLockSecret = $event"
          />
        </div>

        <div v-if="selectedLockMode === 'none'" class="lock-config-box">
          <p class="import-hint" style="margin: 0">
            App opens immediately without asking for credentials on this device.
          </p>
          <button
            v-if="lockState.mode !== 'none'"
            type="button"
            class="btn btn-danger btn-sm"
            :disabled="lockSaving"
            @click="saveLockConfig('none', null)"
          >
            {{ lockSaving ? 'Saving...' : 'Disable App Lock' }}
          </button>
        </div>

        <div v-else-if="selectedLockMode === 'password'" class="lock-config-box">
          <input
            type="password"
            v-model="newLockPassword"
            placeholder="New password (min 6 chars)"
            autocomplete="new-password"
          />
          <input
            type="password"
            v-model="confirmLockPassword"
            placeholder="Confirm password"
            autocomplete="new-password"
          />
          <button
            type="button"
            class="btn btn-primary btn-sm"
            :disabled="lockSaving || newLockPassword.length < 6"
            @click="savePasswordLock"
          >
            {{ lockSaving ? 'Saving...' : 'Enable Password Lock' }}
          </button>
        </div>

        <div v-else-if="selectedLockMode === 'pattern'" class="lock-config-box">
          <pattern-pad
            hint="Draw new unlock pattern (4+ dots)"
            @update="newLockPattern = $event"
          />
          <button
            type="button"
            class="btn btn-primary btn-sm"
            :disabled="lockSaving || !patternReady"
            @click="saveLockConfig('pattern', newLockPattern)"
          >
            {{ lockSaving ? 'Saving...' : 'Enable Pattern Lock' }}
          </button>
        </div>

        <div v-else-if="selectedLockMode === 'biometrics'" class="lock-config-box">
          <p class="import-hint" style="margin: 0">
            Uses {{ lockState.biometrics_label }} before opening Kronis on this device.
          </p>
          <button
            type="button"
            class="btn btn-primary btn-sm"
            :disabled="lockSaving || !effectiveBiometricsAvailable"
            @click="saveLockConfig('biometrics', null)"
          >
            {{ lockSaving ? 'Saving...' : 'Enable Biometric Lock' }}
          </button>
        </div>

        <p v-if="lockNotice" class="import-result">{{ lockNotice }}</p>
        <p v-if="lockError" class="import-error">{{ lockError }}</p>
      </div>

      <div class="divider"></div>

      <details class="legacy-details">
        <summary class="section-label" style="cursor: pointer">Optional: Import Legacy time-scheduler Data</summary>
        <p class="import-hint" style="margin-top: 0.5rem">
          Points to a directory containing <code>blocktypes.json</code> and
          <code>timeblocks/*.json</code>. Midnight splits are stitched automatically.
        </p>
        <div class="import-row">
          <input
            type="text"
            v-model="importDir"
            placeholder="/home/spandan/.local/share/time-scheduler"
          />
          <button
            type="button"
            class="btn"
            :disabled="importing || !importDir.trim()"
            @click="runImport"
          >
            {{ importing ? 'Importing...' : 'Import' }}
          </button>
        </div>
        <p v-if="importResult" class="import-result">{{ importResult }}</p>
        <p v-if="localError" class="import-error">{{ localError }}</p>
      </details>

      <div class="modal-actions">
        <button type="button" class="btn" @click="$emit('close')">Close</button>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, type PropType } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';
import PatternPad from '../security/PatternPad.vue';
import {
  AppSettingsDto,
  DeviceLockMode,
  DeviceLockStateDto,
  ImportReportDto,
  formatError,
} from '../../types';

export default defineComponent({
  name: 'SettingsModal',
  components: { CustomDropdown, PatternPad },
  props: {
    initialSection: {
      type: String as PropType<'general' | 'security'>,
      default: 'general',
    },
  },
  emits: ['close', 'saved', 'imported', 'lockUpdated'],
  data() {
    return {
      form: {
        owner: 'dr42',
        space: 'private',
        display_name: 'Dr-42',
        telemetry_hub_addr: '0.0.0.0:11210',
        location_zone: 'desk',
        gps_tracking_enabled: true,
        body_weight_kg: 70,
        static_zones: [],
        ai_backend: 'system_one_http',
        system_one_url: 'http://127.0.0.1:8090/v1/systemone',
        system_one_model: 'laya-onnx',
        watch_menu_mode: 'grid',
      } as AppSettingsDto,
      importDir: '',
      saving: false,
      importing: false,
      importResult: '',
      localError: '',
      lockState: {
        mode: 'none',
        locked: false,
        biometrics_available: false,
        biometrics_label: 'Checking device biometrics...',
        updated_at_ms: 0,
        retry_after_sec: 0,
        display_name: 'Dr-42',
        avatar_url: null,
      } as DeviceLockStateDto,
      selectedLockMode: 'none' as DeviceLockMode,
      currentLockSecret: '',
      newLockPassword: '',
      confirmLockPassword: '',
      newLockPattern: '',
      lockSaving: false,
      lockNotice: '',
      lockError: '',
      lockModeOptions: [
        { id: 'none', label: 'None' },
        { id: 'password', label: 'Password' },
        { id: 'pattern', label: 'Pattern' },
        { id: 'biometrics', label: 'Biometrics' },
      ] as { id: DeviceLockMode; label: string }[],
      aiBackendOptions: [
        { value: 'system_one_http', label: 'system_one_http (default)', meta: 'Stage-1 clusters + Laya ONNX System-1' },
        { value: 'pattern_fusion', label: 'pattern_fusion', meta: 'Offline Stage-1 clusters + rule fallback' },
      ] as DropdownOption[],
      watchMenuOptions: [
        { value: 'grid', label: 'grid (2-col color tiles)', meta: 'Compact 2xN colored pills · fast scan' },
        { value: 'wheel', label: 'wheel (Focus dial + step)', meta: 'Large single card + Prev/Next · zero mis-taps' },
        { value: 'list', label: 'list (Full color rows)', meta: 'Full titles + usage count badges' },
      ] as DropdownOption[],
      zoneOptions: [
        { value: 'home', label: 'home', meta: 'Static · GPS off' },
        { value: 'desk', label: 'desk', meta: 'Coding / Reading' },
        { value: 'home_couch', label: 'home_couch', meta: 'Physical book' },
        { value: 'cytology_lab', label: 'cytology_lab', meta: 'Microscopy' },
        { value: 'hospital', label: 'hospital', meta: 'Rounds / Clinical' },
        { value: 'gym', label: 'gym', meta: 'Workout' },
        { value: 'workshop', label: 'workshop', meta: 'Woodworking' },
      ] as DropdownOption[],
    };
  },
  computed: {
    effectiveBiometricsAvailable(): boolean {
      const bridge = window.KronisAndroidSecurity;
      if (bridge && typeof bridge.isBiometricAvailable === 'function') {
        try {
          return Boolean(bridge.isBiometricAvailable());
        } catch {
          return this.lockState.biometrics_available;
        }
      }
      return this.lockState.biometrics_available;
    },
    patternReady(): boolean {
      const parts = this.newLockPattern.split('-').filter(Boolean);
      return parts.length >= 4;
    },
  },
  methods: {
    selectLockMode(mode: DeviceLockMode) {
      this.selectedLockMode = mode;
      this.lockNotice = '';
      this.lockError = '';
    },
    async savePasswordLock() {
      if (this.newLockPassword.length < 6) {
        this.lockError = 'Password must be at least 6 characters';
        return;
      }
      if (this.newLockPassword !== this.confirmLockPassword) {
        this.lockError = 'Passwords do not match';
        return;
      }
      await this.saveLockConfig('password', this.newLockPassword);
    },
    async saveLockConfig(mode: DeviceLockMode, secret: string | null) {
      this.lockSaving = true;
      this.lockNotice = '';
      this.lockError = '';
      try {
        const next = await invoke<DeviceLockStateDto>('configure_device_lock', {
          mode,
          secret,
          currentSecret: this.currentLockSecret || null,
        });
        this.lockState = next;
        this.selectedLockMode = next.mode;
        this.currentLockSecret = '';
        this.newLockPassword = '';
        this.confirmLockPassword = '';
        this.lockNotice =
          next.mode === 'none'
            ? 'App lock disabled on this device.'
            : `Enabled ${next.mode} lock for this device.`;
        this.$emit('lockUpdated', next);
      } catch (e) {
        this.lockError = formatError(e);
      } finally {
        this.lockSaving = false;
      }
    },
    async submitSettings() {
      this.saving = true;
      this.localError = '';
      try {
        const saved = await invoke<AppSettingsDto>('save_settings', {
          settings: this.form,
        });
        this.$emit('saved', saved);
      } catch (e) {
        this.localError = formatError(e);
      } finally {
        this.saving = false;
      }
    },
    async runImport() {
      this.importing = true;
      this.localError = '';
      this.importResult = '';
      try {
        const report = await invoke<ImportReportDto>('import_legacy_data', {
          dataDir: this.importDir.trim(),
        });
        this.importResult = `Imported ${report.block_types_imported} types, ${report.time_blocks_imported} contiguous blocks (${report.midnight_stitches} midnight stitches).`;
        this.$emit('imported', report);
      } catch (e) {
        this.localError = formatError(e);
      } finally {
        this.importing = false;
      }
    },
  },
  async mounted() {
    try {
      const [loaded, lock] = await Promise.all([
        invoke<AppSettingsDto>('get_settings'),
        invoke<DeviceLockStateDto>('get_device_lock_state'),
      ]);
      this.form = {
        ...loaded,
        ai_backend: loaded.ai_backend || 'system_one_http',
        system_one_url: loaded.system_one_url || 'http://127.0.0.1:8090/v1/systemone',
        system_one_model: loaded.system_one_model || 'laya-onnx',
        watch_menu_mode: loaded.watch_menu_mode || 'grid',
      };
      this.lockState = lock;
      this.selectedLockMode = lock.mode;
      if (this.initialSection === 'security') {
        this.$nextTick(() => {
          const el = this.$refs.securitySection as HTMLElement | undefined;
          el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
        });
      }
    } catch (e) {
      this.localError = formatError(e);
    }
  },
});
</script>

<style scoped>
.divider {
  height: 1px;
  background: var(--border);
  margin: 1.15rem 0;
}

.import-hint {
  font-size: 11px;
  color: var(--text-2);
  margin-bottom: 0.6rem;
}

.import-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.import-row input {
  flex: 1 1 200px;
  min-width: 0;
}

.checkbox-row {
  flex-direction: row;
  align-items: flex-start;
  gap: 0.55rem;
}

.checkbox-row input[type="checkbox"] {
  width: auto;
  margin-top: 0.15rem;
  flex-shrink: 0;
}

.checkbox-row label {
  margin: 0;
  flex: 1;
  min-width: 0;
  text-transform: none;
  letter-spacing: normal;
  font-size: 12px;
  line-height: 1.4;
}

.form-group,
.legacy-details {
  min-width: 0;
  max-width: 100%;
}

.import-result {
  margin-top: 0.5rem;
  font-size: 11px;
  color: var(--green);
}

.import-error {
  margin-top: 0.5rem;
  font-size: 11px;
  color: var(--red);
}

.security-section {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.security-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.5rem;
}

.lock-mode-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
}

.lock-config-box {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  padding: 0.75rem;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--surface-2);
}
</style>
