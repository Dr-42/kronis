<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <div class="at-header">
        <h2 class="modal-title" style="margin: 0">
          {{ mode === 'create' ? 'Add Activity Type' : 'Edit Block Type' }}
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
            Edit / Fix Typo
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
            placeholder="e.g. research or study.notes"
          />
        </div>

        <template v-else>
          <div class="form-group">
            <label for="at-existing">Select Existing Blocktype</label>
            <custom-dropdown
              id="at-existing"
              v-model="selectedExistingName"
              :options="existingTypeOptions"
              @update:modelValue="loadExistingFields"
            />
          </div>
          <div class="form-group">
            <label for="at-rename">Rename Blocktype Identifier</label>
            <input
              id="at-rename"
              type="text"
              v-model="editName"
              required
              placeholder="e.g. rename typo like Cores -> Chores"
            />
          </div>
        </template>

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

          <div class="icon-search-row">
            <input
              type="text"
              v-model="iconSearch"
              placeholder="Search 7,400+ Material icons (e.g. dna, stethoscope, coffee, terminal)…"
            />
            <button
              v-if="iconSearch"
              type="button"
              class="btn btn-sm"
              @click="iconSearch = ''"
            >
              Clear
            </button>
            <span class="mono icon-search-meta">{{ searchStatusText }}</span>
          </div>

          <div class="icon-grid">
            <button
              v-for="opt in mergedIconOptions"
              :key="opt.id + ':' + (opt.path ? 'path' : 'builtin')"
              type="button"
              class="icon-tile"
              :class="{ active: icon === opt.id && (opt.path || '') === (iconPath || '') }"
              :style="icon === opt.id ? { borderColor: colorHex, color: colorHex } : {}"
              :title="opt.label + ' (' + opt.id + ')'"
              @click="selectIconOption(opt)"
            >
              <activity-icon :name="opt.id" :iconPath="opt.path || ''" :size="18" />
            </button>
            <div v-if="mergedIconOptions.length === 0" class="icon-empty-hint">
              No matching icons in catalog — try another keyword or use "From Web".
            </div>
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

        <div
          v-if="mode === 'edit' && selectedExistingName && selectedExistingName.toLowerCase() !== 'unknown' && inheritorOptions.length > 0"
          class="danger-zone"
        >
          <div class="danger-header">
            <span>Delete &amp; Reassign Entries</span>
            <button
              type="button"
              class="btn btn-sm"
              @click="showDeleteBox = !showDeleteBox"
            >
              {{ showDeleteBox ? 'Hide' : 'Delete Type…' }}
            </button>
          </div>
          <div v-if="showDeleteBox" class="danger-body">
            <p class="danger-hint">
              Mandatory: select an inheritor blocktype to receive all historical blocks, labels, and inferences from
              <code>{{ selectedExistingName }}</code>.
            </p>
            <div class="form-group" style="margin-bottom: 0.45rem">
              <label for="at-inheritor">Inheritor Blocktype (Required)</label>
              <custom-dropdown
                id="at-inheritor"
                v-model="inheritorName"
                :options="inheritorOptions"
              />
            </div>
            <button
              type="button"
              class="btn btn-sm btn-danger"
              :disabled="!inheritorName || inheritorName.toLowerCase() === selectedExistingName.toLowerCase()"
              @click="confirmDelete"
            >
              Delete "{{ selectedExistingName }}" → Inherit into "{{ inheritorName || 'Select' }}"
            </button>
          </div>
        </div>

        <div class="modal-actions">
          <button type="button" class="btn" @click="$emit('close')">Cancel</button>
          <button
            type="submit"
            class="btn btn-primary"
            :disabled="mode === 'create' ? !name.trim() : (!selectedExistingName || !editName.trim())"
          >
            {{ mode === 'create' ? 'Create Type' : 'Save Changes' }}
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
  emits: ['close', 'done', 'updated', 'deleted'],
  data() {
    return {
      mode: 'create' as 'create' | 'edit',
      name: '',
      editName: '',
      selectedExistingName: '',
      showDeleteBox: false,
      inheritorName: '',
      colorHex: '#6c63ff',
      icon: 'tag-outline',
      iconPath: '',
      contextGroup: '',
      showWebFetcher: false,
      webQuery: '',
      fetchingWeb: false,
      webError: '',
      iconSearch: '',
      cachedWebIcons: [] as CachedWebIconDto[],
      catalogIcons: [] as [string, string][],
      catalogLoaded: false,
      totalSearchHits: 0,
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
    inheritorOptions(): DropdownOption[] {
      const sel = this.selectedExistingName.trim().toLowerCase();
      return this.activityTypes
        .filter((t) => t.name.trim().toLowerCase() !== sel)
        .map((t) => ({
          value: t.name,
          label: t.label,
          meta: t.icon || activityIcon(this.activityTypes, t.name),
        }));
    },
    mergedIconOptions(): IconGridItem[] {
      const q = this.iconSearch.trim().toLowerCase().replace(/\s+/g, '-');
      const seen = new Set<string>();
      const baseList: IconGridItem[] = [];
      for (const c of this.cachedWebIcons) {
        if (!seen.has(c.id)) {
          seen.add(c.id);
          baseList.push({ id: c.id, label: c.label, path: c.path });
        }
      }
      if (this.iconPath && !seen.has(this.icon)) {
        seen.add(this.icon);
        baseList.unshift({ id: this.icon, label: this.icon, path: this.iconPath });
      }
      for (const opt of this.iconOptions) {
        if (!seen.has(opt.id)) {
          seen.add(opt.id);
          baseList.push({ id: opt.id, label: opt.label });
        }
      }

      if (!q) {
        this.totalSearchHits = baseList.length;
        return baseList;
      }

      const rawQ = this.iconSearch.trim().toLowerCase();
      const exactOrPrefix: IconGridItem[] = [];
      const substring: IconGridItem[] = [];
      const pushMatch = (item: IconGridItem) => {
        const lid = item.id.toLowerCase();
        const llbl = item.label.toLowerCase();
        if (lid === q || lid.startsWith(q) || llbl.startsWith(rawQ)) {
          exactOrPrefix.push(item);
        } else if (lid.includes(q) || llbl.includes(rawQ)) {
          substring.push(item);
        }
      };

      for (const item of baseList) {
        pushMatch(item);
      }
      for (const pair of this.catalogIcons) {
        const slug = pair[0];
        if (seen.has(slug)) continue;
        if (slug === q || slug.startsWith(q)) {
          seen.add(slug);
          exactOrPrefix.push({ id: slug, label: slug, path: pair[1] });
        } else if (slug.includes(q)) {
          seen.add(slug);
          substring.push({ id: slug, label: slug, path: pair[1] });
        }
      }

      const combined = [...exactOrPrefix, ...substring];
      this.totalSearchHits = combined.length;
      return combined.slice(0, 96);
    },
    searchStatusText(): string {
      const q = this.iconSearch.trim();
      if (!q) {
        return this.catalogLoaded ? `${this.catalogIcons.length} offline` : '31 curated';
      }
      if (this.totalSearchHits > 96) {
        return `96 / ${this.totalSearchHits}`;
      }
      return `${this.totalSearchHits} found`;
    },
    selectedIconLabel(): string {
      const found = this.mergedIconOptions.find((o) => o.id === this.icon)
        || this.cachedWebIcons.find((o) => o.id === this.icon)
        || this.iconOptions.find((o) => o.id === this.icon);
      return found?.label || this.icon || 'Tag';
    },
  },
  async mounted() {
    try {
      this.cachedWebIcons = await invoke<CachedWebIconDto[]>('list_cached_material_icons');
    } catch {
      this.cachedWebIcons = [];
    }
    try {
      const resp = await fetch('/mdi-catalog.json');
      if (resp.ok) {
        const parsed = (await resp.json()) as [string, string][];
        if (Array.isArray(parsed)) {
          this.catalogIcons = parsed;
          this.catalogLoaded = true;
        }
      }
    } catch {
      this.catalogIcons = [];
    }
  },
  methods: {
    switchMode(next: 'create' | 'edit') {
      this.mode = next;
      this.webError = '';
      this.showDeleteBox = false;
      if (next === 'edit') {
        if (!this.selectedExistingName && this.activityTypes.length > 0) {
          this.selectedExistingName = this.activityTypes[0].name;
        }
        this.loadExistingFields(this.selectedExistingName);
      } else {
        this.name = '';
        this.editName = '';
        this.inheritorName = '';
        this.colorHex = '#6c63ff';
        this.icon = 'tag-outline';
        this.iconPath = '';
        this.contextGroup = '';
      }
    },
    loadExistingFields(typeName: string) {
      const found = this.activityTypes.find((t) => t.name === typeName);
      if (!found) return;
      this.editName = found.name;
      this.colorHex = found.color_hex || '#6c63ff';
      this.icon = found.icon || activityIcon(this.activityTypes, found.name);
      this.iconPath = found.icon_path || '';
      this.contextGroup = found.context_group || '';
      if (!this.inheritorName || this.inheritorName.toLowerCase() === found.name.toLowerCase()) {
        const firstAlt = this.activityTypes.find(
          (t) => t.name.toLowerCase() !== found.name.toLowerCase()
        );
        this.inheritorName = firstAlt ? firstAlt.name : '';
      }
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
        if (!this.selectedExistingName || !this.editName.trim()) return;
        this.$emit('updated', {
          name: this.selectedExistingName,
          newName: this.editName.trim(),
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
    confirmDelete() {
      if (!this.selectedExistingName || !this.inheritorName) return;
      if (this.inheritorName.toLowerCase() === this.selectedExistingName.toLowerCase()) return;
      this.$emit('deleted', {
        name: this.selectedExistingName,
        inheritor: this.inheritorName,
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

.icon-search-row {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  margin-bottom: 0.45rem;
}

.icon-search-row input {
  flex: 1;
  min-width: 0;
}

.icon-search-meta {
  font-size: 10px;
  color: var(--text-2);
  white-space: nowrap;
}

.icon-empty-hint {
  grid-column: 1 / -1;
  font-size: 11px;
  color: var(--text-2);
  text-align: center;
  padding: 0.6rem 0.25rem;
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

.danger-zone {
  margin-top: 0.75rem;
  padding: 0.55rem 0.65rem;
  border-radius: 8px;
  border: 1px solid rgba(239, 68, 68, 0.35);
  background: rgba(239, 68, 68, 0.06);
}

.danger-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  font-weight: 600;
  color: var(--danger);
}

.danger-body {
  margin-top: 0.55rem;
}

.danger-hint {
  margin: 0 0 0.45rem;
  font-size: 11px;
  color: var(--text-2);
}

.btn-danger {
  width: 100%;
  background: rgba(239, 68, 68, 0.16);
  border-color: rgba(239, 68, 68, 0.5);
  color: #fca5a5;
}

.btn-danger:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>
