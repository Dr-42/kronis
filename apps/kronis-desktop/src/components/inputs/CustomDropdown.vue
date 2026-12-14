<template>
  <div class="kronis-dropdown" ref="root">
    <button
      :id="id || undefined"
      type="button"
      class="dropdown-trigger"
      :class="{ open: isOpen }"
      :disabled="disabled"
      aria-haspopup="listbox"
      :aria-expanded="isOpen"
      @click="toggle"
      @keydown.esc.stop.prevent="close"
    >
      <span class="dropdown-left">
        <span
          v-if="selectedOption?.color"
          class="color-indicator"
          :style="{ backgroundColor: selectedOption.color }"
        ></span>
        <span class="dropdown-label" :class="{ placeholder: !selectedOption }">
          {{ selectedOption ? selectedOption.label : placeholder }}
        </span>
      </span>
      <span class="dropdown-arrow" :class="{ flipped: isOpen }">&#9662;</span>
    </button>

    <teleport to="body">
      <div
        v-if="isOpen"
        ref="menu"
        class="kronis-dropdown-menu"
        role="listbox"
        :style="menuStyle"
      >
        <div v-if="options.length > 8" class="dropdown-search-wrap" @click.stop>
          <input
            ref="searchInput"
            v-model="searchQuery"
            type="text"
            class="dropdown-search"
            placeholder="Filter tasks..."
            @keydown.esc.stop.prevent="close"
          />
        </div>
        <button
          v-for="opt in filteredOptions"
          :key="String(opt.value)"
          type="button"
          role="option"
          class="kronis-dropdown-item"
          :class="{ active: opt.value === modelValue }"
          :aria-selected="opt.value === modelValue"
          @click="select(opt)"
        >
          <span
            v-if="opt.color"
            class="color-indicator"
            :style="{ backgroundColor: opt.color }"
          ></span>
          <span class="item-label">{{ opt.label }}</span>
          <span v-if="opt.meta" class="item-meta">{{ opt.meta }}</span>
        </button>
        <div v-if="filteredOptions.length === 0" class="dropdown-empty">No matching options</div>
      </div>
    </teleport>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';

export interface DropdownOption {
  value: string;
  label: string;
  color?: string;
  meta?: string;
}

export default defineComponent({
  name: 'CustomDropdown',
  props: {
    id: {
      type: String,
      default: '',
    },
    options: {
      type: Array as PropType<DropdownOption[]>,
      required: true,
    },
    modelValue: {
      type: String,
      default: '',
    },
    placeholder: {
      type: String,
      default: 'Select an option',
    },
    disabled: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['update:modelValue'],
  data() {
    return {
      isOpen: false,
      searchQuery: '',
      menuTop: 0,
      menuLeft: 0,
      menuWidth: 200,
      maxHeight: 240,
      openAbove: false,
    };
  },
  computed: {
    selectedOption(): DropdownOption | undefined {
      return this.options.find((opt) => opt.value === this.modelValue);
    },
    filteredOptions(): DropdownOption[] {
      const q = this.searchQuery.trim().toLowerCase();
      if (!q) return this.options;
      return this.options.filter(
        (opt) =>
          opt.label.toLowerCase().includes(q) ||
          (opt.meta ? opt.meta.toLowerCase().includes(q) : false)
      );
    },
    menuStyle(): Record<string, string> {
      return {
        top: `${this.menuTop}px`,
        left: `${this.menuLeft}px`,
        width: `${this.menuWidth}px`,
        maxHeight: `${this.maxHeight}px`,
        transform: this.openAbove ? 'translateY(-100%)' : 'translateY(0)',
      };
    },
  },
  methods: {
    toggle() {
      if (this.disabled) return;
      if (this.isOpen) {
        this.close();
        return;
      }
      this.reposition();
      this.searchQuery = '';
      this.isOpen = true;
      document.addEventListener('pointerdown', this.handleOutsidePointer, true);
      document.addEventListener('keydown', this.handleKeydown);
      window.addEventListener('resize', this.handleResize);
      window.visualViewport?.addEventListener('resize', this.handleResize);
      window.addEventListener('scroll', this.handleScroll, true);
      this.$nextTick(() => {
        if (!window.matchMedia('(pointer: coarse)').matches) {
          const input = this.$refs.searchInput as HTMLInputElement | undefined;
          input?.focus();
        }
      });
    },
    close() {
      if (!this.isOpen) return;
      this.isOpen = false;
      this.searchQuery = '';
      document.removeEventListener('pointerdown', this.handleOutsidePointer, true);
      document.removeEventListener('keydown', this.handleKeydown);
      window.removeEventListener('resize', this.handleResize);
      window.visualViewport?.removeEventListener('resize', this.handleResize);
      window.removeEventListener('scroll', this.handleScroll, true);
    },
    select(opt: DropdownOption) {
      this.$emit('update:modelValue', opt.value);
      this.close();
    },
    handleResize() {
      if (!this.isOpen) return;
      this.reposition();
    },
    reposition() {
      const root = this.$refs.root as HTMLElement | undefined;
      if (!root) return;
      const rect = root.getBoundingClientRect();
      const viewportHeight = window.visualViewport?.height ?? window.innerHeight;
      const spaceBelow = viewportHeight - rect.bottom - 12;
      const spaceAbove = rect.top - 12;
      const flip = spaceBelow < 180 && spaceAbove > spaceBelow;
      this.openAbove = flip;
      this.menuLeft = rect.left;
      this.menuWidth = rect.width;
      if (flip) {
        this.menuTop = rect.top - 4;
        this.maxHeight = Math.max(120, Math.min(240, spaceAbove));
      } else {
        this.menuTop = rect.bottom + 4;
        this.maxHeight = Math.max(120, Math.min(240, spaceBelow));
      }
    },
    handleOutsidePointer(ev: PointerEvent) {
      const target = ev.target as Node | null;
      if (!target) return;
      const root = this.$refs.root as HTMLElement | undefined;
      const menu = this.$refs.menu as HTMLElement | undefined;
      if (root?.contains(target) || menu?.contains(target)) {
        return;
      }
      this.close();
    },
    handleScroll(ev: Event) {
      const menu = this.$refs.menu as HTMLElement | undefined;
      const target = ev.target as Node | null;
      if (menu && target && menu.contains(target)) {
        return;
      }
      const searchInput = this.$refs.searchInput as HTMLInputElement | undefined;
      if (searchInput && document.activeElement === searchInput) {
        this.reposition();
        return;
      }
      this.close();
    },
    handleKeydown(ev: KeyboardEvent) {
      if (ev.key === 'Escape') {
        this.close();
      }
    },
  },
  beforeUnmount() {
    this.close();
  },
});
</script>

<style scoped>
.kronis-dropdown {
  position: relative;
  width: 100%;
}

.dropdown-trigger {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  background: var(--surface-2);
  color: var(--text);
  border: 1px solid var(--border-2);
  border-radius: 6px;
  padding: 0.52rem 0.7rem;
  font-family: "Azeret Mono", ui-monospace, monospace;
  font-size: 12px;
  cursor: pointer;
  text-align: left;
  transition: border-color 0.15s, background 0.15s;
}

.dropdown-trigger:hover:not(:disabled),
.dropdown-trigger.open {
  border-color: var(--accent);
}

.dropdown-trigger:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.dropdown-left {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
  flex: 1;
}

.dropdown-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.dropdown-label.placeholder {
  color: var(--text-2);
}

.dropdown-arrow {
  font-size: 11px;
  color: var(--text-2);
  transition: transform 0.15s ease;
  flex-shrink: 0;
}

.dropdown-arrow.flipped {
  transform: rotate(180deg);
}

.color-indicator {
  width: 10px;
  height: 10px;
  border-radius: 3px;
  flex-shrink: 0;
  border: 1px solid rgba(255, 255, 255, 0.16);
}
</style>

<style>
.kronis-dropdown-menu {
  position: fixed;
  z-index: 600;
  background: var(--surface);
  color: var(--text);
  border: 1px solid var(--accent);
  border-radius: 6px;
  overflow-y: auto;
  padding: 0.25rem;
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  font-family: "Azeret Mono", ui-monospace, monospace;
}

.kronis-dropdown-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.48rem 0.6rem;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
  transition: background 0.12s, color 0.12s;
}

.kronis-dropdown-item:hover {
  background: var(--surface-2);
  color: var(--accent-text);
}

.kronis-dropdown-item.active {
  background: var(--accent-dim);
  color: var(--accent-text);
}

.kronis-dropdown-item .color-indicator {
  width: 10px;
  height: 10px;
  border-radius: 3px;
  flex-shrink: 0;
}

.kronis-dropdown-item .item-label {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.kronis-dropdown-item .item-meta {
  font-size: 10px;
  color: var(--text-2);
  flex-shrink: 0;
}

.dropdown-search-wrap {
  position: sticky;
  top: 0;
  background: var(--surface);
  padding: 0.2rem 0.2rem 0.3rem;
  border-bottom: 1px solid var(--border);
  margin-bottom: 0.2rem;
  z-index: 2;
}

.dropdown-search {
  width: 100%;
  padding: 0.35rem 0.5rem;
  font-size: 11px;
  font-family: inherit;
  background: var(--surface-2);
  color: var(--text);
  border: 1px solid var(--border-2);
  border-radius: 4px;
  outline: none;
}

.dropdown-search:focus {
  border-color: var(--accent);
}

.dropdown-empty {
  padding: 0.6rem;
  font-size: 11px;
  color: var(--text-2);
  text-align: center;
}
</style>
