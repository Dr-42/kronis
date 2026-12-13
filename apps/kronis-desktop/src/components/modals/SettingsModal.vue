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
        <div class="form-group" style="flex-direction: row; align-items: center; gap: 0.5rem">
          <input id="cfg-gps" type="checkbox" v-model="form.gps_tracking_enabled" style="width: auto" />
          <label for="cfg-gps" style="margin: 0">Enable Smart Workout GPS (Phone first · Watch fallback · skipped in Static Zones)</label>
        </div>
        <div class="modal-actions" style="margin-top: 0.75rem">
          <button type="submit" class="btn btn-primary" :disabled="saving">
            {{ saving ? 'Saving...' : 'Save Settings' }}
          </button>
        </div>
      </form>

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
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';
import { AppSettingsDto, ImportReportDto, formatError } from '../../types';

export default defineComponent({
  name: 'SettingsModal',
  components: { CustomDropdown },
  emits: ['close', 'saved', 'imported'],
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
      } as AppSettingsDto,
      importDir: '',
      saving: false,
      importing: false,
      importResult: '',
      localError: '',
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
  methods: {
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
      this.form = await invoke<AppSettingsDto>('get_settings');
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
  gap: 0.5rem;
}

.import-row input {
  flex: 1;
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
</style>
