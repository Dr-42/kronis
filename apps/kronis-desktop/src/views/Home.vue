<template>
  <div class="home-view">
    <error-display v-if="errorText" :errorText="errorText" @dismiss="errorText = ''" />

    <div class="panel-header">
      <div>
        <h1 class="panel-title">Timeline</h1>
        <div class="header-meta">
          contiguous 24×7 log · {{ windowDayLabel }}
        </div>
      </div>

      <div class="header-actions">
        <div class="day-nav">
          <button type="button" class="btn btn-sm" @click="shiftDay(-1)">← Prev</button>
          <button type="button" class="btn btn-sm" @click="resetToday" :disabled="dayOffset === 0">
            Today
          </button>
          <button
            type="button"
            class="btn btn-sm"
            @click="shiftDay(1)"
            :disabled="dayOffset >= 0"
          >
            Next →
          </button>
        </div>
        <button type="button" class="btn btn-primary btn-sm" @click="activeModal = 'nextBlock'">
          + Switch Block
        </button>
        <button type="button" class="btn btn-sm" @click="activeModal = 'addType'">
          + Activity Type
        </button>
      </div>
    </div>

    <div v-if="pendingInferences.length > 0" class="inference-strip card">
      <div class="inf-strip-head">
        <span class="badge badge-accent">Proposed Switch ({{ pendingInferences.length }})</span>
        <router-link to="/graph" class="inf-link">Inspect in Graph →</router-link>
      </div>
      <div class="inf-items">
        <div v-for="inf in pendingInferences.slice(0, 3)" :key="inf.id" class="inf-row">
          <div class="inf-main">
            <strong>{{ inf.label }}</strong>
            <span class="badge">{{ Math.round(inf.confidence * 100) }}%</span>
            <span v-for="ev in inf.evidence.slice(0, 4)" :key="ev" class="badge">{{ ev }}</span>
          </div>
          <div class="inf-actions">
            <button
              type="button"
              class="btn btn-green btn-sm"
              :disabled="busy"
              @click="handleResolveInference(inf.id, true)"
            >
              Accept
            </button>
            <button
              type="button"
              class="btn btn-danger btn-sm"
              :disabled="busy"
              @click="handleResolveInference(inf.id, false)"
            >
              Reject
            </button>
          </div>
        </div>
      </div>
    </div>

    <div v-if="loading" class="loading-box">Loading timeline...</div>

    <div v-else class="home-grid">
      <div class="left-col">
        <semi-clock
          class="hero-semiclock"
          data-tour="semiclock"
          :blocks="blocks"
          :activeBlock="activeBlock"
          :activityTypes="activityTypes"
          :windowStartMs="windowStartMs"
          :windowEndMs="windowEndMs"
          :highlightedType="highlightedType"
          @selectType="highlightedType = $event"
          @inspectBlock="openAdjustForBlock"
        />

        <status
          data-tour="status-card"
          :displayName="displayName"
          :activeBlock="activeBlock"
          :activityTypes="activityTypes"
          @adjustActive="activeBlock && openAdjustForBlock(activeBlock)"
        />

        <div v-if="quickTopTypes.length > 0" class="card quick-switch-card">
          <div class="quick-head">
            <span class="section-label" style="margin: 0">Frequent Tasks</span>
            <span class="quick-hint">1-tap switch · synced across devices</span>
          </div>
          <div class="quick-pills">
            <button
              v-for="t in quickTopTypes"
              :key="t.name"
              type="button"
              class="quick-pill"
              :class="{ active: activeBlock?.payload.activity_type === t.name }"
              :disabled="busy"
              @click="handleSwitchBlock({ activityType: t.name, title: '' })"
            >
              <span class="qp-icon" :style="{ color: t.color_hex }">
                <activity-icon :name="iconForType(t)" :iconPath="t.icon_path || ''" :size="14" />
              </span>
              <span>{{ t.label }}</span>
            </button>
          </div>
        </div>

        <div v-if="live" class="live-pulse-card card" data-tour="live-pulse">
          <div class="live-pulse-top">
            <div class="pulse-summary">
              <span class="pulse-dot" :class="{ live: live.hub_running }"></span>
              <span class="pulse-status-text">
                {{ live.last_device_id || live.device_name }}
              </span>
              <span v-if="live.latest_hr_bpm !== null" class="badge">
                {{ Math.round(live.latest_hr_bpm) }} bpm
              </span>
              <span v-if="live.latest_battery_pct !== null" class="badge">
                {{ Math.round(live.latest_battery_pct) }}% bat
              </span>
              <span class="badge">{{ live.context_zone }}</span>
              <span
                v-if="live.top_pattern_matches && live.top_pattern_matches.length > 0"
                class="badge badge-accent"
              >
                prior: {{ live.top_pattern_matches[0].label }} ({{ Math.round(live.top_pattern_matches[0].score * 100) }}%)
              </span>
            </div>

            <div class="pulse-actions">
              <button
                type="button"
                class="btn btn-sm"
                :aria-expanded="showInspector"
                @click="showInspector = !showInspector"
              >
                {{ showInspector ? 'Hide' : 'Inspector' }}
              </button>
              <button type="button" class="btn btn-sm" :disabled="busy" @click="runAiPass">
                Run AI Pass
              </button>
            </div>
          </div>

          <div v-if="showInspector" class="pulse-inspector">
            <span class="badge" :class="live.hub_running ? 'badge-green' : ''">
              {{ live.hub_running ? `Hub ${live.hub_addr}` : 'Hub offline' }}
            </span>
            <span class="badge">{{ live.total_events }} probe events</span>
            <span class="badge" v-if="live.latest_motion_pattern">
              motion: {{ live.latest_motion_pattern }}
            </span>
            <span class="badge">
              {{ live.digital_absent ? 'digital: absent' : `app: ${live.context_app || 'active'}` }}
            </span>
            <span class="badge" v-if="live.latest_windows_count > 0">
              {{ live.latest_windows_count }}w / {{ live.latest_clusters_count }}c
            </span>
            <span class="badge" v-if="live.active_cluster_id">
              cluster: {{ live.active_cluster_id }}
            </span>
            <span class="badge" v-if="live.ai_backend">
              ai: {{ aiRuntimeBackend || (live.ai_backend === 'system_one_http' ? 'laya/cluster' : 'pattern+rules') }}
              <template v-if="live.ai_leader_device_name">
                {{ live.is_this_device_ai_leader ? ` @ ${live.ai_leader_device_name}` : ` → ${live.ai_leader_device_name}` }}
              </template>
            </span>
          </div>
        </div>

        <micro-label-deck
          data-tour="micro-deck"
          :microLabels="microLabels"
          :activityTypes="activityTypes"
          :activeActivityType="activeBlock ? activeBlock.payload.activity_type : ''"
          :busy="busy"
          :lastFeedback="lastMicroFeedback"
          @selectLabel="handleMicroLabel"
        />
      </div>

      <div class="right-col" data-tour="time-cards">
        <div class="cards-header">
          <span class="section-label" style="margin: 0">
            Contiguous Intervals ({{ blocks.length }})
          </span>
          <button
            v-if="highlightedType"
            type="button"
            class="btn btn-sm"
            @click="highlightedType = null"
          >
            Clear Filter ×
          </button>
          <span v-else class="cards-hint">Tap Split or Adjust</span>
        </div>
        <time-cards
          :blocks="blocks"
          :activityTypes="activityTypes"
          :highlightedType="highlightedType"
          @splitBlock="openSplitModal"
          @adjustBlock="openAdjustModal"
          @startFirst="activeModal = 'nextBlock'"
        />
      </div>
    </div>

    <next-block-modal
      v-if="activeModal === 'nextBlock'"
      :activityTypes="activityTypes"
      :initialActivityType="activeBlock ? activeBlock.payload.activity_type : ''"
      @close="activeModal = null"
      @done="handleSwitchBlock"
    />

    <add-activity-type-modal
      v-if="activeModal === 'addType'"
      :activityTypes="activityTypes"
      @close="activeModal = null"
      @done="handleAddActivityType"
      @updated="handleUpdateActivityType"
      @deleted="handleDeleteActivityType"
    />

    <split-block-modal
      v-if="activeModal === 'split' && selectedBlock"
      :timeblock="selectedBlock"
      :activityTypes="activityTypes"
      @close="activeModal = null"
      @done="handleSplitBlock"
    />

    <adjust-block-modal
      v-if="activeModal === 'adjust' && selectedBlock"
      :timeblock="selectedBlock"
      :preBlock="preBlock"
      :postBlock="postBlock"
      :activityTypes="activityTypes"
      @close="activeModal = null"
      @done="handleAdjustBlock"
    />
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';
import Status from '../components/subviews/Status.vue';
import SemiClock from '../components/subviews/SemiClock.vue';
import TimeCards from '../components/subviews/TimeCards.vue';
import MicroLabelDeck from '../components/subviews/MicroLabelDeck.vue';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import NextBlockModal from '../components/modals/NextBlockModal.vue';
import AddActivityTypeModal from '../components/modals/AddActivityTypeModal.vue';
import SplitBlockModal from '../components/modals/SplitBlockModal.vue';
import AdjustBlockModal from '../components/modals/AdjustBlockModal.vue';
import ActivityIcon from '../components/common/ActivityIcon.vue';
import {
  ActivityTypeDto,
  AiRuntimeStatusDto,
  HomeStateDto,
  InferenceDto,
  LiveTelemetryDto,
  MicroLabelResultDto,
  MicroLabelSet,
  TimeBlockRecord,
  activityIcon,
  formatDayShort,
  formatError,
  startOfLocalDayMs,
} from '../types';

export default defineComponent({
  name: 'Home',
  components: {
    Status,
    SemiClock,
    TimeCards,
    MicroLabelDeck,
    ErrorDisplay,
    NextBlockModal,
    AddActivityTypeModal,
    SplitBlockModal,
    AdjustBlockModal,
    ActivityIcon,
  },
  data() {
    return {
      loading: true,
      busy: false,
      errorText: '',
      dayOffset: 0,
      showInspector: false,
      highlightedType: null as string | null,
      displayName: 'Local User',
      activeBlock: null as TimeBlockRecord | null,
      blocks: [] as TimeBlockRecord[],
      activityTypes: [] as ActivityTypeDto[],
      microLabels: { hospital: [], home: [], universal: [] } as MicroLabelSet,
      pendingInferences: [] as InferenceDto[],
      live: null as LiveTelemetryDto | null,
      aiRuntimeBackend: '',
      unlistenUpdated: null as UnlistenFn | null,
      refreshTimer: null as number | null,
      lastMicroFeedback: '',
      activeModal: null as null | 'nextBlock' | 'addType' | 'split' | 'adjust',
      selectedBlock: null as TimeBlockRecord | null,
      preBlock: null as TimeBlockRecord | null,
      postBlock: null as TimeBlockRecord | null,
    };
  },
  computed: {
    windowStartMs(): number {
      const todayStart = startOfLocalDayMs();
      return todayStart + this.dayOffset * 24 * 60 * 60 * 1000;
    },
    windowEndMs(): number {
      return this.windowStartMs + 24 * 60 * 60 * 1000;
    },
    windowDayLabel(): string {
      return formatDayShort(this.windowStartMs);
    },
    quickTopTypes(): ActivityTypeDto[] {
      return this.activityTypes.slice(0, 8);
    },
  },
  methods: {
    async refreshState() {
      try {
        const res = await invoke<HomeStateDto>('get_home_state', {
          windowStartMs: this.windowStartMs,
          windowEndMs: this.windowEndMs,
        });
        this.activeBlock = res.active_block;
        this.blocks = res.blocks;
        this.activityTypes = res.activity_types;
        this.microLabels = res.micro_labels;
        this.pendingInferences = res.pending_inferences;
        this.displayName = res.display_name || res.owner;
        this.live = res.live;
        invoke<AiRuntimeStatusDto>('get_ai_runtime_status')
          .then((ai) => {
            this.aiRuntimeBackend = ai.active_backend;
          })
          .catch(() => {});
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.loading = false;
      }
    },
    scheduleRefreshState() {
      if (document.hidden) return;
      if (this.refreshTimer !== null) {
        window.clearTimeout(this.refreshTimer);
      }
      this.refreshTimer = window.setTimeout(() => {
        this.refreshTimer = null;
        if (!document.hidden) {
          void this.refreshState();
        }
      }, 300);
    },
    onVisibilityChange() {
      if (!document.hidden) {
        this.scheduleRefreshState();
      }
    },
    async shiftDay(delta: number) {
      this.dayOffset += delta;
      await this.refreshState();
    },
    async resetToday() {
      this.dayOffset = 0;
      await this.refreshState();
    },
    async handleSwitchBlock(payload: { activityType: string; title: string }) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('switch_timeblock', {
          activityType: payload.activityType,
          title: payload.title,
          source: 'manual',
        });
        this.activeModal = null;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    iconForType(t: ActivityTypeDto): string {
      return t.icon || activityIcon(this.activityTypes, t.name);
    },
    async handleAddActivityType(payload: {
      name: string;
      colorHex: string;
      icon: string;
      iconPath?: string | null;
      contextGroup: string | null;
    }) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('add_activity_type', {
          name: payload.name,
          colorHex: payload.colorHex,
          icon: payload.icon,
          iconPath: payload.iconPath ?? null,
          contextGroup: payload.contextGroup,
        });
        this.activeModal = null;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async handleUpdateActivityType(payload: {
      name: string;
      newName?: string;
      colorHex: string;
      icon: string;
      iconPath?: string | null;
      contextGroup: string;
    }) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('update_activity_type', {
          name: payload.name,
          newName: payload.newName ?? null,
          colorHex: payload.colorHex,
          icon: payload.icon,
          iconPath: payload.iconPath ?? null,
          contextGroup: payload.contextGroup,
        });
        this.activeModal = null;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async handleDeleteActivityType(payload: { name: string; inheritor: string }) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('delete_activity_type', {
          name: payload.name,
          inheritor: payload.inheritor,
        });
        this.activeModal = null;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    openSplitModal(block: TimeBlockRecord) {
      this.selectedBlock = block;
      this.activeModal = 'split';
    },
    async handleSplitBlock(payload: {
      nodeId: string;
      splitMs: number;
      beforeType: string;
      beforeTitle: string;
      afterType: string;
      afterTitle: string;
    }) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('split_timeblock', {
          nodeId: payload.nodeId,
          splitMs: payload.splitMs,
          beforeType: payload.beforeType,
          beforeTitle: payload.beforeTitle,
          afterType: payload.afterType,
          afterTitle: payload.afterTitle,
        });
        this.activeModal = null;
        this.selectedBlock = null;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    openAdjustModal(payload: {
      card: TimeBlockRecord;
      pre: TimeBlockRecord | null;
      post: TimeBlockRecord | null;
    }) {
      this.selectedBlock = payload.card;
      this.preBlock = payload.pre;
      this.postBlock = payload.post;
      this.activeModal = 'adjust';
    },
    openAdjustForBlock(block: TimeBlockRecord) {
      const sorted = [...this.blocks].sort((a, b) => a.payload.start_ms - b.payload.start_ms);
      const idx = sorted.findIndex((b) => b.id === block.id);
      this.selectedBlock = block;
      this.preBlock = idx > 0 ? sorted[idx - 1] : null;
      this.postBlock = idx >= 0 && idx + 1 < sorted.length ? sorted[idx + 1] : null;
      this.activeModal = 'adjust';
    },
    async handleAdjustBlock(payload: {
      nodeId: string;
      newStartMs: number;
      newEndMs: number | null;
      activityType: string;
      title: string;
      snapNeighbors: boolean;
    }) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('adjust_timeblock', {
          nodeId: payload.nodeId,
          newStartMs: payload.newStartMs,
          newEndMs: payload.newEndMs,
          activityType: payload.activityType,
          title: payload.title,
          snapNeighbors: payload.snapNeighbors,
        });
        this.activeModal = null;
        this.selectedBlock = null;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async handleMicroLabel(payload: { label: string; context: string; isNegative: boolean }) {
      this.busy = true;
      this.errorText = '';
      try {
        const res = await invoke<MicroLabelResultDto>('record_micro_label', {
          label: payload.label,
          context: payload.context,
          targetNodeId: this.activeBlock ? this.activeBlock.id : null,
          isNegative: payload.isNegative,
        });
        this.lastMicroFeedback = res.is_negative
          ? `Flagged negative: ${payload.label}`
          : `Logged: ${payload.label}`;
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async handleResolveInference(nodeId: string, accept: boolean) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('resolve_inference', { nodeId, accept });
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async runAiPass() {
      this.busy = true;
      this.errorText = '';
      try {
        this.live = await invoke<LiveTelemetryDto>('run_ai_pass_now');
        await this.refreshState();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
  },
  async mounted() {
    await this.refreshState();
    this.unlistenUpdated = await listen('kronis-updated', () => {
      this.scheduleRefreshState();
    });
    document.addEventListener('visibilitychange', this.onVisibilityChange);
  },
  beforeUnmount() {
    if (this.refreshTimer !== null) {
      window.clearTimeout(this.refreshTimer);
      this.refreshTimer = null;
    }
    document.removeEventListener('visibilitychange', this.onVisibilityChange);
    if (this.unlistenUpdated) {
      this.unlistenUpdated();
      this.unlistenUpdated = null;
    }
  },
});
</script>

<style scoped>
.home-view {
  padding: clamp(0.85rem, 2.2vw, 1.45rem);
  padding-bottom: 2rem;
  width: 100%;
}

.header-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.day-nav {
  display: inline-flex;
  gap: 0.3rem;
}

.btn-sm {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}

.live-pulse-card {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
  padding: 0.65rem 0.9rem;
}

.live-pulse-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.pulse-summary {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.45rem;
}

.pulse-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--text-3);
  flex-shrink: 0;
}

.pulse-dot.live {
  background: var(--green);
  box-shadow: 0 0 8px var(--green);
}

.pulse-status-text {
  font-size: 12px;
  font-weight: 600;
  color: var(--text);
}

.pulse-actions {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}

.pulse-inspector {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  padding-top: 0.5rem;
  border-top: 1px dashed var(--border);
}

.timeline-ribbon-host {
  margin-bottom: 0.95rem;
}

.inference-strip {
  margin-bottom: 1rem;
  border-color: var(--accent-dim);
}

.inf-strip-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.55rem;
}

.inf-link {
  font-size: 11px;
  color: var(--accent-text);
  text-decoration: none;
}

.inf-items {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.inf-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
  padding: 0.45rem 0.6rem;
  background: var(--surface-2);
  border-radius: 6px;
}

.inf-main {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.4rem;
  font-size: 12px;
}

.inf-actions {
  display: flex;
  gap: 0.4rem;
}

.loading-box {
  padding: 3rem;
  text-align: center;
  color: var(--text-2);
}

.home-grid {
  display: grid;
  grid-template-columns: minmax(340px, 1.05fr) minmax(360px, 1fr);
  gap: 1.1rem;
  align-items: start;
}

@media (min-width: 1560px) {
  .home-grid {
    grid-template-columns: minmax(420px, 1fr) minmax(480px, 1.25fr);
  }
}

.left-col,
.right-col {
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
}

.cards-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.cards-hint {
  font-size: 10px;
  color: var(--text-3);
}

@media (max-width: 960px) {
  .home-grid {
    grid-template-columns: 1fr;
  }

  .quick-pill {
    padding: 0.44rem 0.72rem;
    min-height: 36px;
  }
}

.quick-switch-card {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}

.quick-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.quick-hint {
  font-size: 10px;
  color: var(--text-3);
}

.quick-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
}

.quick-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.32rem 0.6rem;
  border-radius: 999px;
  border: 1px solid var(--border-2);
  background: var(--surface-2);
  color: var(--text-2);
  font-family: inherit;
  font-size: 11px;
  cursor: pointer;
  transition: border-color 0.14s, color 0.14s, background 0.14s;
}

.quick-pill:hover:not(:disabled) {
  border-color: var(--text-2);
  color: var(--text);
}

.quick-pill.active {
  border-color: var(--accent);
  background: var(--accent-dim);
  color: var(--accent-text);
}

.qp-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
</style>
