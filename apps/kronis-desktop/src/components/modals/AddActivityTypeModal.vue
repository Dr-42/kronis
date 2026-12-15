<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <div class="at-header">
        <h2 class="modal-title" style="margin: 0">
          {{ mode === 'create' ? 'Add Activity Type' : 'Customize Activity Type' }}
        </h2>
        <div class="mode-pills" v-if="activityTypes.length > 0">
          <button
            type="button"
            class="btn btn-sm"
            :class="mode === 'create' ? 'btn-primary' : ''"
            @click="switchMode('create')"
          >
            New
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :class="mode === 'edit' ? 'btn-primary' : ''"
            @click="switchMode('edit')"
          >
            Assign Icon
          </button>
        </div>
      </div>

      <form @submit.prevent="submit">
        <div v-if="mode === 'create'" class="form-group">
          <label for="at-name">Type Identifier</label>
          <input
            id="at-name"
            type="text"
            v-model="name"
            required
            placeholder="e.g. clinical.autopsy or study.hematology"
          />
        </div>

        <div v-else class="form-group">
          <label for="at-existing">Select Existing Blocktype</label>
          <custom-dropdown
            id="at-existing"
            v-model="selectedExistingName"
            :options="existingTypeOptions"
            @update:modelValue="loadExistingFields"
          />
        </div>

        <div class="form-group">
          <div class="icon-label-row">
            <label style="margin: 0">Material Icon</label>
            <button
              type="button"
              class="btn btn-sm"
              :class="showWebFetcher ? 'btn-primary' : ''"
              @click="showWebFetcher = !showWebFetcher"
            >
              From Web
            </button>
          </div>

          <div class="icon-preview-row">
            <span class="icon-badge" :style="{ borderColor: colorHex, color: colorHex }">
              <activity-icon :name="icon" :iconPath="iconPath" :size="18" />
            </span>
            <span class="mono icon-name-lbl">
              {{ selectedIconLabel }} ({{ icon }}<template v-if="iconPath"> · offline</template>)
            </span>
          </div>

          <div v-if="showWebFetcher" class="web-fetch-box">
            <div class="web-fetch-row">
              <input
                type="text"
                v-model="webQuery"
                placeholder="MDI slug (dna, syringe, bike) or https:// .svg URL"
                @keyup.enter.prevent="fetchWebIcon"
              />
              <button
                type="button"
                class="btn btn-sm btn-primary"
                :disabled="fetchingWeb || !webQuery.trim()"
                @click="fetchWebIcon"
              >
                {{ fetchingWeb ? 'Fetching…' : 'Download' }}
              </button>
            </div>
            <div v-if="webError" class="web-fetch-err">{{ webError }}</div>
            <div v-else class="web-fetch-hint">
              Downloads an offline SVG path copy when assigned so no runtime network is needed.
            </div>
          </div>

          <div class="icon-grid">
            <button
              v-for="opt in mergedIconOptions"
              :key="opt.id + ':' + (opt.path ? 'web' : 'builtin')"
              type="button"
              class="icon-tile"
              :class="{ active: icon === opt.id && (opt.path || '') === (iconPath || '') }"
              :style="icon === opt.id ? { borderColor: colorHex, color: colorHex } : {}"
              :title="opt.path ? `${opt.label} (offline web copy)` : opt.label"
              @click="selectIconOption(opt)"
            >
              <activity-icon :name="opt.id" :iconPath="opt.path || ''" :size="18" />
            </button>
          </div>
        </div>

        <div class="form-group">
          <label for="at-color">Color</label>
          <div class="color-row">
            <input id="at-color" type="color" v-model="colorHex" class="color-input" />
            <input type="text" v-model="colorHex" pattern="^#[0-9a-fA-F]{6}$" required />
          </div>
          <div class="preset-swatches">
            <button
              v-for="swatch in presets"
              :key="swatch"
              type="button"
              class="preset-dot"
              :style="{ background: swatch }"
              @click="colorHex = swatch"
            ></button>
          </div>
        </div>

        <div class="form-group">
          <label for="at-group">Context Group (optional)</label>
          <custom-dropdown
            id="at-group"
            v-model="contextGroup"
            :options="contextGroupOptions"
          />
        </div>

        <div class="modal-actions">
          <button type="button" class="btn" @click="$emit('close')">Cancel</button>
          <button
            type="submit"
            class="btn btn-primary"
            :disabled="mode === 'create' ? !name.trim() : !selectedExistingName"
          >
            {{ mode === 'create' ? 'Create Type' : 'Save Icon & Color' }}
          </button>
        </div>
      </form>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';
import ActivityIcon, { MATERIAL_ICON_OPTIONS } from '../common/ActivityIcon.vue';
import { ActivityTypeDto, CachedWebIconDto, activityIcon, formatError } from '../../types';

interface IconGridItem {
  id: string;
  label: string;
  path?: string;
}

export default defineComponent({
  name: 'AddActivityTypeModal',
  components: { CustomDropdown, ActivityIcon },
  props: {
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      default: () => [],
    },
  },
  emits: ['close', 'done', 'updated'],
  data() {
    return {
      mode: 'create' as 'create' | 'edit',
      name: '',
      selectedExistingName: '',
      colorHex: '#6c63ff',
      icon: 'tag-outline',
      iconPath: '',
      contextGroup: '',
      showWebFetcher: false,
      webQuery: '',
      fetchingWeb: false,
      webError: '',
      cachedWebIcons: [] as CachedWebIconDto[],
      iconOptions: MATERIAL_ICON_OPTIONS,
      presets: [
        '#6c63ff',
        '#ef4444',
        '#f59e0b',
        '#22c55e',
        '#06b6d4',
        '#ec4899',
        '#a855f7',
        '#b0483d',
      ],
      contextGroupOptions: [
        { value: '', label: 'General' },
        { value: 'hospital', label: 'Hospital' },
        { value: 'home', label: 'Home' },
      ] as DropdownOption[],
    };
  },
  computed: {
    existingTypeOptions(): DropdownOption[] {
      return this.activityTypes.map((t) => ({
        value: t.name,
        label: t.label,
        meta: t.icon || activityIcon(this.activityTypes, t.name),
      }));
    },
    mergedIconOptions(): IconGridItem[] {
      const seen = new Set<string>();
      const out: IconGridItem[] = [];
      for (const c of this.cachedWebIcons) {
        if (!seen.has(c.id)) {
          seen.add(c.id);
          out.push({ id: c.id, label: c.label, path: c.path });
        }
      }
      if (this.iconPath && !seen.has(this.icon)) {
        seen.add(this.icon);
        out.unshift({ id: this.icon, label: this.icon, path: this.iconPath });
      }
      for (const opt of this.iconOptions) {
        if (!seen.has(opt.id)) {
          seen.add(opt.id);
          out.push({ id: opt.id, label: opt.label });
        }
      }
      return out;
    },
    selectedIconLabel(): string {
      return this.mergedIconOptions.find((o) => o.id === this.icon)?.label || this.icon || 'Tag';
    },
  },
  async mounted() {
    try {
      this.cachedWebIcons = await invoke<CachedWebIconDto[]>('list_cached_material_icons');
    } catch {
      this.cachedWebIcons = [];
    }
  },
  methods: {
    switchMode(next: 'create' | 'edit') {
      this.mode = next;
      this.webError = '';
      if (next === 'edit') {
        if (!this.selectedExistingName && this.activityTypes.length > 0) {
          this.selectedExistingName = this.activityTypes[0].name;
        }
        this.loadExistingFields(this.selectedExistingName);
      } else {
        this.name = '';
        this.colorHex = '#6c63ff';
        this.icon = 'tag-outline';
        this.iconPath = '';
        this.contextGroup = '';
      }
    },
    loadExistingFields(typeName: string) {
      const found = this.activityTypes.find((t) => t.name === typeName);
      if (!found) return;
      this.colorHex = found.color_hex || '#6c63ff';
      this.icon = found.icon || activityIcon(this.activityTypes, found.name);
      this.iconPath = found.icon_path || '';
      this.contextGroup = found.context_group || '';
    },
    selectIconOption(opt: IconGridItem) {
      this.icon = opt.id;
      this.iconPath = opt.path || '';
      this.webError = '';
    },
    async fetchWebIcon(): Promise<boolean> {
      const q = this.webQuery.trim();
      if (!q || this.fetchingWeb) return false;
      this.fetchingWeb = true;
      this.webError = '';
      try {
        const fetched = await invoke<CachedWebIconDto>('fetch_material_icon_from_web', {
          queryOrUrl: q,
        });
        this.icon = fetched.id;
        this.iconPath = fetched.path;
        if (!this.cachedWebIcons.some((c) => c.id === fetched.id)) {
          this.cachedWebIcons = [fetched, ...this.cachedWebIcons];
        }
        return true;
      } catch (e) {
        this.webError = formatError(e);
        return false;
      } finally {
        this.fetchingWeb = false;
      }
    },
    async submit() {
      if (this.showWebFetcher && this.webQuery.trim() && !this.iconPath) {
        const ok = await this.fetchWebIcon();
        if (!ok) return;
      }
      if (this.mode === 'edit') {
        if (!this.selectedExistingName) return;
        this.$emit('updated', {
          name: this.selectedExistingName,
          colorHex: this.colorHex,
          icon: this.icon,
          iconPath: this.iconPath || null,
          contextGroup: this.contextGroup,
        });
        return;
      }
      const clean = this.name.trim();
      if (!clean) return;
      this.$emit('done', {
        name: clean,
        colorHex: this.colorHex,
        icon: this.icon,
        iconPath: this.iconPath || null,
        contextGroup: this.contextGroup || null,
      });
    },
  },
});
</script>

<style scoped>
.at-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  flex-wrap: wrap;
  margin-bottom: 0.85rem;
}

.mode-pills {
  display: flex;
  gap: 0.35rem;
}

.icon-label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin-bottom: 0.4rem;
}

.web-fetch-box {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
  padding: 0.5rem;
  margin-bottom: 0.5rem;
  border-radius: 8px;
  border: 1px solid var(--border-2);
  background: var(--surface-2);
}

.web-fetch-row {
  display: flex;
  gap: 0.4rem;
  align-items: center;
}

.web-fetch-row input {
  flex: 1;
  min-width: 0;
}

.web-fetch-hint {
  font-size: 10.5px;
  color: var(--text-2);
}

.web-fetch-err {
  font-size: 11px;
  color: var(--red);
}

.icon-preview-row {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  margin-bottom: 0.4rem;
}

.icon-badge {
  width: 30px;
  height: 30px;
  border-radius: 8px;
  border: 1px solid var(--border-2);
  background: var(--surface-2);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.icon-name-lbl {
  font-size: 11px;
  color: var(--text-2);
}

.icon-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(36px, 1fr));
  gap: 0.35rem;
  max-height: 165px;
  overflow-y: auto;
  padding: 0.45rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--surface-2);
}

.icon-tile {
  height: 34px;
  border-radius: 7px;
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text-2);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: border-color 120ms ease, color 120ms ease, background 120ms ease;
}

.icon-tile:hover {
  border-color: var(--accent);
  color: var(--text);
}

.icon-tile.active {
  background: rgba(124, 108, 255, 0.14);
}

.color-row {
  display: flex;
  gap: 0.5rem;
  align-items: center;
}

.color-input {
  width: 44px;
  height: 36px;
  padding: 2px;
  border: 1px solid var(--border-2);
  border-radius: 6px;
  background: var(--surface-2);
  cursor: pointer;
}

.preset-swatches {
  display: flex;
  gap: 0.45rem;
  margin-top: 0.35rem;
}

.preset-dot {
  width: 20px;
  height: 20px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.25);
  cursor: pointer;
}
</style>
