<template>
  <div class="modal-backdrop">
    <div class="modal-box wizard-box">
      <div class="wizard-top">
        <div>
          <h2 class="modal-title" style="margin: 0">Welcome to Kronis</h2>
          <p class="wiz-sub">
            Local-first Exocortex · Step {{ step }} of 4
          </p>
        </div>
        <button type="button" class="btn btn-sm" :disabled="busy" @click="skipWizard">
          Skip
        </button>
      </div>

      <div class="wiz-steps">
        <button
          v-for="n in 4"
          :key="n"
          type="button"
          class="wiz-step-dot"
          :class="{ active: step === n, done: step > n }"
          @click="step = n"
        >
          {{ n }}. {{ stepTitles[n - 1] }}
        </button>
      </div>

      <p v-if="errorText" class="wiz-err">{{ errorText }}</p>

      <!-- Step 1: Identity & Theme -->
      <div v-if="step === 1" class="wiz-body">
        <div class="form-group">
          <label for="wiz-display-name">Display Name</label>
          <input
            id="wiz-display-name"
            type="text"
            v-model="displayName"
            placeholder="Your Name"
          />
        </div>

        <div class="form-group">
          <label for="wiz-owner">Profile Handle</label>
          <input
            id="wiz-owner"
            type="text"
            v-model="ownerHandle"
            placeholder="local"
          />
          <span class="wiz-hint">
            Used for local CRDT authorship. You can also connect Google OAuth in Mesh or Account anytime.
          </span>
        </div>

        <div class="form-group">
          <label>Theme Palette</label>
          <div class="wiz-themes">
            <button
              v-for="t in themes"
              :key="t.id"
              type="button"
              class="wiz-theme-btn"
              :class="{ active: selectedTheme === t.id }"
              @click="previewTheme(t.id)"
            >
              <span
                class="wiz-swatch"
                :style="{ background: `linear-gradient(135deg, ${t.bg} 50%, ${t.accent} 50%)` }"
              ></span>
              <span>{{ t.name }}</span>
            </button>
          </div>
        </div>
      </div>

      <!-- Step 2: Activity Pack & Context -->
      <div v-else-if="step === 2" class="wiz-body">
        <div class="form-group">
          <label>Choose Your Starter Activity Pack</label>
          <div class="pack-grid">
            <button
              v-for="p in packs"
              :key="p.id"
              type="button"
              class="pack-card"
              :class="{ active: selectedPackId === p.id }"
              @click="selectedPackId = p.id"
            >
              <div class="pack-head">
                <strong>{{ p.name }}</strong>
                <span class="badge">{{ p.activity_types.length }} types</span>
              </div>
              <p class="pack-desc">{{ p.description }}</p>
              <div class="pack-chips">
                <span
                  v-for="act in p.activity_types.slice(0, 6)"
                  :key="act.name"
                  class="pack-chip"
                  :style="{ borderColor: act.color_hex }"
                >
                  <span class="chip-dot" :style="{ background: act.color_hex }"></span>
                  {{ act.name }}
                </span>
              </div>
            </button>
          </div>
        </div>

        <div class="wiz-row-2">
          <div class="form-group">
            <label for="wiz-zone">Primary Context Zone</label>
            <custom-dropdown id="wiz-zone" v-model="locationZone" :options="zoneOptions" />
          </div>
          <div class="form-group">
            <label for="wiz-weight">Body Weight (kg)</label>
            <input
              id="wiz-weight"
              type="number"
              min="30"
              max="250"
              step="0.5"
              v-model.number="bodyWeightKg"
            />
          </div>
        </div>

        <div class="wiz-zone-box">
          <div class="pack-head">
            <strong style="font-size: 12px">Optional Home Static Zone (GPS Battery Saver)</strong>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="gpsBusy"
              @click="captureHomeGps"
            >
              {{ gpsBusy ? 'Checking GPS...' : 'Use Current GPS' }}
            </button>
          </div>
          <p class="wiz-hint" style="margin: 0.25rem 0">
            Suppresses workout GPS polling when at home (saving watch/phone battery).
          </p>
          <div v-if="homeLat !== null && homeLon !== null" class="wiz-hint" style="color: var(--green)">
            Home pin set: {{ homeLat.toFixed(4) }}, {{ homeLon.toFixed(4) }} (radius 180m)
          </div>
        </div>
      </div>

      <!-- Step 3: Local AI Engine -->
      <div v-else-if="step === 3" class="wiz-body">
        <div class="pack-grid">
          <button
            type="button"
            class="pack-card"
            :class="{ active: aiChoice === 'offline' }"
            @click="aiChoice = 'offline'"
          >
            <div class="pack-head">
              <strong>Cluster + Rules Engine (Instant, 0 MB)</strong>
              <span class="badge badge-green">OFFLINE</span>
            </div>
            <p class="pack-desc">
              Runs immediately on any laptop or phone using persistent behavioral clustering, active-app context, and editable fusion rules. Zero downloads required.
            </p>
          </button>

          <button
            type="button"
            class="pack-card"
            :class="{ active: aiChoice === 'laya' }"
            @click="aiChoice = 'laya'"
          >
            <div class="pack-head">
              <strong>Native Laya ONNX System-1 (~1.6 GB)</strong>
              <span class="badge badge-accent">
                {{ aiStatus?.engine_ready ? 'READY' : 'DESKTOP' }}
              </span>
            </div>
            <p class="pack-desc">
              Calibrated neural activity switcher running in pure Rust ONNX Runtime. Best on Linux/desktop workstation nodes; mesh devices automatically elect this node as AI leader.
            </p>
          </button>
        </div>

        <div v-if="aiChoice === 'laya' && aiStatus" class="wiz-zone-box" style="margin-top: 0.65rem">
          <div class="pack-head">
            <span class="wiz-hint" style="margin: 0">
              Model: <strong>{{ aiStatus.model_ready ? 'Installed' : 'Not downloaded yet' }}</strong> ·
              ORT lib: <strong>{{ aiStatus.ort_dylib_ready ? 'Found' : 'Not found' }}</strong>
            </span>
            <button
              v-if="aiStatus.native_laya_supported && !aiStatus.model_ready"
              type="button"
              class="btn btn-primary btn-sm"
              :disabled="downloadingModel"
              @click="downloadLayaNow"
            >
              {{ downloadingModel ? 'Downloading...' : 'Download Laya ONNX' }}
            </button>
          </div>

          <div v-if="downloadProgress && downloadingModel" class="laya-progress-wrap">
            <div class="laya-progress-track">
              <div class="laya-progress-fill" :style="{ width: `${downloadProgress.progress_pct.toFixed(1)}%` }"></div>
            </div>
            <span class="wiz-hint">
              {{ downloadProgress.file }} ({{ downloadProgress.progress_pct.toFixed(1) }}%)
            </span>
          </div>
          <p v-if="modelNotice" class="wiz-hint" style="color: var(--green); margin: 0.35rem 0 0 0">
            {{ modelNotice }}
          </p>
        </div>
      </div>

      <!-- Step 4: Pair Devices -->
      <div v-else class="wiz-body">
        <div class="wiz-zone-box">
          <div class="pack-head">
            <strong style="font-size: 12px">Pair Laptop, Phone, or Wear OS Companion (Optional)</strong>
            <button type="button" class="btn btn-sm" :disabled="pairingBusy" @click="generateInvite">
              Generate Invite
            </button>
          </div>
          <p class="wiz-hint" style="margin: 0.25rem 0 0.55rem 0">
            Paste a <code>kronis://pair?...</code> invite from an existing Kronis node, or generate an invite from this device to copy into another device.
          </p>

          <div v-if="inviteUri" class="form-group" style="margin-bottom: 0.55rem">
            <input
              type="text"
              readonly
              :value="inviteUri"
              class="mono"
              @focus="($event.target as HTMLInputElement).select()"
            />
          </div>

          <div class="wiz-pair-row">
            <input
              type="text"
              v-model="pairInput"
              placeholder="Paste kronis://pair?... invite from another device"
            />
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="pairingBusy || !pairInput.trim()"
              @click="acceptInvite"
            >
              Pair
            </button>
          </div>
          <p v-if="pairNotice" class="wiz-hint" style="color: var(--green); margin-top: 0.35rem">
            {{ pairNotice }}
          </p>
        </div>

        <div class="wiz-zone-box" style="margin-top: 0.65rem">
          <strong style="font-size: 12px">Background Tips</strong>
          <ul class="wiz-tips">
            <li>Linux Desktop: enable <code>kronis-daemon.service</code> (`systemctl --user enable --now kronis-daemon`) for 24/7 telemetry &amp; Plasma widget updates.</li>
            <li>Wear OS Watch: companion auto-discovers this device on LAN (<code>:11210</code>) or routes via Bluetooth through your Android phone outdoors.</li>
          </ul>
        </div>

        <label class="wiz-tour-toggle">
          <input type="checkbox" v-model="startTourAfter" />
          <span>Show step-by-step animated &ldquo;How to Use&rdquo; walkthrough after launch</span>
        </label>
      </div>

      <div class="modal-actions wizard-footer">
        <button
          v-if="step > 1"
          type="button"
          class="btn"
          :disabled="busy"
          @click="step -= 1"
        >
          ← Back
        </button>
        <div style="flex: 1"></div>
        <button
          v-if="step < 4"
          type="button"
          class="btn btn-primary"
          @click="step += 1"
        >
          Continue →
        </button>
        <button
          v-else
          type="button"
          class="btn btn-primary"
          :disabled="busy"
          @click="finishWizard"
        >
          {{ busy ? 'Launching...' : 'Launch Kronis' }}
        </button>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';
import {
  AcceptPairingResultDto,
  AiRuntimeStatusDto,
  AppSettingsDto,
  LayaDownloadProgressDto,
  OntologyPackDto,
  PairingInviteDto,
  THEME_OPTIONS,
  ThemeId,
  formatError,
} from '../../types';

export default defineComponent({
  name: 'WelcomeWizardModal',
  components: { CustomDropdown },
  emits: ['completed', 'themePreview'],
  data() {
    return {
      step: 1,
      stepTitles: ['Profile', 'Activity Pack', 'AI Engine', 'Devices'],
      themes: THEME_OPTIONS,
      displayName: 'Local User',
      ownerHandle: 'local',
      selectedTheme: 'void' as ThemeId,
      packs: [] as OntologyPackDto[],
      selectedPackId: 'general',
      locationZone: 'desk',
      bodyWeightKg: 70,
      homeLat: null as number | null,
      homeLon: null as number | null,
      gpsBusy: false,
      aiChoice: 'offline' as 'offline' | 'laya',
      aiStatus: null as AiRuntimeStatusDto | null,
      downloadingModel: false,
      downloadProgress: null as LayaDownloadProgressDto | null,
      modelNotice: '',
      unlistenDownload: null as UnlistenFn | null,
      inviteUri: '',
      pairInput: '',
      pairingBusy: false,
      pairNotice: '',
      startTourAfter: true,
      busy: false,
      errorText: '',
      zoneOptions: [
        { value: 'desk', label: 'desk', meta: 'Work / Computer' },
        { value: 'home', label: 'home', meta: 'Static · GPS off' },
        { value: 'work', label: 'work', meta: 'Workplace' },
        { value: 'study', label: 'study', meta: 'Study / Library' },
        { value: 'hospital', label: 'hospital', meta: 'Clinical / Rounds' },
        { value: 'gym', label: 'gym', meta: 'Workout' },
      ] as DropdownOption[],
    };
  },
  methods: {
    async previewTheme(themeId: ThemeId) {
      this.selectedTheme = themeId;
      this.$emit('themePreview', themeId);
    },
    async captureHomeGps() {
      this.gpsBusy = true;
      this.errorText = '';
      try {
        const [lat, lon] = await invoke<[number, number]>('get_device_gps_fix');
        this.homeLat = lat;
        this.homeLon = lon;
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.gpsBusy = false;
      }
    },
    async downloadLayaNow() {
      this.downloadingModel = true;
      this.errorText = '';
      this.modelNotice = '';
      try {
        this.aiStatus = await invoke<AiRuntimeStatusDto>('download_laya_model');
        this.modelNotice = this.aiStatus.engine_ready
          ? 'Laya ONNX downloaded and active.'
          : 'Laya ONNX model files downloaded into models/laya-onnx.';
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.downloadingModel = false;
      }
    },
    async generateInvite() {
      this.pairingBusy = true;
      this.errorText = '';
      try {
        const res = await invoke<PairingInviteDto>('create_pairing_invite', { ttlMinutes: 30 });
        this.inviteUri = res.invite_uri;
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.pairingBusy = false;
      }
    },
    async acceptInvite() {
      if (!this.pairInput.trim()) return;
      this.pairingBusy = true;
      this.errorText = '';
      this.pairNotice = '';
      try {
        const res = await invoke<AcceptPairingResultDto>('accept_pairing_invite', {
          inviteInput: this.pairInput.trim(),
          customLabel: null,
        });
        this.pairInput = '';
        this.pairNotice = `Paired with ${res.paired_label} (${res.paired_addr}).`;
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.pairingBusy = false;
      }
    },
    async skipWizard() {
      this.busy = true;
      this.errorText = '';
      try {
        const saved = await invoke<AppSettingsDto>('complete_onboarding', { input: {} });
        this.$emit('completed', { settings: saved, startTour: false });
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async finishWizard() {
      this.busy = true;
      this.errorText = '';
      try {
        const saved = await invoke<AppSettingsDto>('complete_onboarding', {
          input: {
            display_name: this.displayName.trim() || 'Local User',
            owner: this.ownerHandle.trim() || 'local',
            theme_id: this.selectedTheme,
            pack_id: this.selectedPackId,
            location_zone: this.locationZone,
            body_weight_kg: this.bodyWeightKg,
            gps_tracking_enabled: true,
            ai_backend: this.aiChoice === 'laya' ? 'system_one_http' : 'pattern_fusion',
            static_home_zone:
              this.homeLat !== null && this.homeLon !== null
                ? {
                    name: 'Home',
                    lat: this.homeLat,
                    lon: this.homeLon,
                    radius_m: 180,
                    disable_gps: true,
                  }
                : null,
          },
        });
        this.$emit('completed', { settings: saved, startTour: this.startTourAfter });
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
  },
  async mounted() {
    this.unlistenDownload = await listen<LayaDownloadProgressDto>('kronis-laya-download', (ev) => {
      this.downloadProgress = ev.payload;
    });
    try {
      const [settings, theme, packs, ai] = await Promise.all([
        invoke<AppSettingsDto>('get_settings'),
        invoke<ThemeId>('get_theme'),
        invoke<OntologyPackDto[]>('list_ontology_packs'),
        invoke<AiRuntimeStatusDto>('get_ai_runtime_status'),
      ]);
      this.displayName = settings.display_name || 'Local User';
      this.ownerHandle = settings.owner || 'local';
      this.selectedTheme = theme || 'void';
      this.locationZone = settings.location_zone || 'desk';
      this.bodyWeightKg = settings.body_weight_kg || 70;
      this.packs = packs;
      this.selectedPackId = settings.selected_pack_id || packs[0]?.id || 'general';
      this.aiStatus = ai;
      this.aiChoice = ai.engine_ready ? 'laya' : 'offline';
    } catch (e) {
      this.errorText = formatError(e);
    }
  },
  beforeUnmount() {
    if (this.unlistenDownload) {
      this.unlistenDownload();
      this.unlistenDownload = null;
    }
  },
});
</script>

<style scoped>
.wizard-box {
  max-width: 680px;
  width: min(94vw, 680px);
}

.wizard-top {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 0.85rem;
}

.wiz-sub {
  margin: 0.2rem 0 0 0;
  font-size: 12px;
  color: var(--text-3);
}

.wiz-steps {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 0.35rem;
  margin-bottom: 1rem;
}

.wiz-step-dot {
  padding: 0.42rem 0.5rem;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text-3);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  text-align: center;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.wiz-step-dot.active {
  border-color: var(--accent);
  background: var(--accent-dim);
  color: var(--accent-text);
}

.wiz-step-dot.done {
  color: var(--green);
}

.wiz-body {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.wiz-hint {
  font-size: 11px;
  color: var(--text-3);
  line-height: 1.4;
}

.wiz-err {
  margin: 0 0 0.75rem 0;
  padding: 0.55rem 0.75rem;
  border-radius: 6px;
  background: rgba(239, 68, 68, 0.14);
  color: var(--red);
  font-size: 12px;
}

.wiz-themes {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.45rem;
}

.wiz-theme-btn {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0.45rem 0.6rem;
  border-radius: 7px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text);
  font-size: 12px;
  cursor: pointer;
}

.wiz-theme-btn.active {
  border-color: var(--accent);
  background: var(--accent-dim);
}

.wiz-swatch {
  width: 16px;
  height: 16px;
  border-radius: 4px;
  border: 1px solid var(--border-2);
  flex-shrink: 0;
}

.pack-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.55rem;
}

.pack-card {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  text-align: left;
  padding: 0.75rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;
}

.pack-card.active {
  border-color: var(--accent);
  box-shadow: 0 0 0 1px var(--accent);
}

.pack-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.pack-desc {
  margin: 0;
  font-size: 11px;
  color: var(--text-2);
  line-height: 1.4;
}

.pack-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
}

.pack-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.12rem 0.4rem;
  border-radius: 999px;
  border: 1px solid var(--border);
  font-size: 10px;
  color: var(--text-2);
}

.chip-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.wiz-row-2 {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.65rem;
}

.wiz-zone-box {
  padding: 0.75rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--surface-2);
}

.wiz-pair-row {
  display: flex;
  gap: 0.5rem;
}

.wiz-pair-row input {
  flex: 1 1 auto;
  min-width: 0;
}

.wiz-tips {
  margin: 0.4rem 0 0 1rem;
  padding: 0;
  font-size: 11px;
  color: var(--text-2);
  line-height: 1.5;
}

.wiz-tour-toggle {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  font-size: 12px;
  color: var(--text-2);
  cursor: pointer;
}

.wiz-tour-toggle input[type='checkbox'] {
  accent-color: var(--accent);
  width: 15px;
  height: 15px;
  flex-shrink: 0;
}

.laya-progress-wrap {
  margin-top: 0.5rem;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.laya-progress-track {
  width: 100%;
  height: 6px;
  border-radius: 999px;
  background: var(--surface);
  border: 1px solid var(--border);
  overflow: hidden;
}

.laya-progress-fill {
  height: 100%;
  background: var(--accent);
}

.wizard-footer {
  margin-top: 1.1rem;
  align-items: center;
}

@media (max-width: 600px) {
  .wiz-steps,
  .pack-grid,
  .wiz-themes,
  .wiz-row-2 {
    grid-template-columns: 1fr;
  }
}
</style>
