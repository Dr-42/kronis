<template>
  <div class="semiclock-card card">
    <div class="semiclock-header">
      <span class="section-label" style="margin: 0">24h Circadian Arc</span>
      <span class="sun-meta" v-if="sunHours">
        ☀ {{ sunHours.sunrise_label }} · ☾ {{ sunHours.sunset_label }}
        <span class="sun-src" v-if="sunHours.source === 'offline_fallback'">(IST fallback)</span>
      </span>
    </div>

    <div class="semiclock-body">
      <svg class="clock-svg" viewBox="0 0 220 122" aria-label="24-hour circadian time clock">
        <!-- Base 24h track -->
        <path
          :d="baseTrackPath"
          stroke="var(--border-2)"
          stroke-width="10"
          fill="none"
          stroke-linecap="butt"
        />

        <!-- Clipped contiguous blocks -->
        <path
          v-for="seg in arcSegments"
          :key="seg.key"
          :d="seg.path"
          :stroke="seg.color"
          :stroke-width="seg.isActive ? 11 : 9"
          fill="none"
          stroke-linecap="butt"
        >
          <title>{{ seg.tooltip }}</title>
        </path>

        <!-- Hour markers (00..24) -->
        <g v-for="hour in 25" :key="'h-' + (hour - 1)">
          <circle
            :cx="hourPoint(hour - 1, 74).x"
            :cy="hourPoint(hour - 1, 74).y"
            :r="(hour - 1) % 6 === 0 ? 2 : 1"
            :fill="(hour - 1) % 6 === 0 ? 'var(--text)' : 'var(--text-3)'"
          />
          <text
            v-if="(hour - 1) % 6 === 0"
            :x="hourPoint(hour - 1, 86).x"
            :y="hourPoint(hour - 1, 86).y + 2"
            text-anchor="middle"
            font-size="6.5"
            fill="var(--text-2)"
            class="mono"
          >
            {{ String(hour - 1).padStart(2, '0') }}
          </text>
        </g>

        <!-- Current time needle -->
        <g v-if="nowPointer">
          <line
            :x1="nowPointer.inner.x"
            :y1="nowPointer.inner.y"
            :x2="nowPointer.outer.x"
            :y2="nowPointer.outer.y"
            stroke="var(--accent-text)"
            stroke-width="1.6"
          />
          <circle
            :cx="nowPointer.outer.x"
            :cy="nowPointer.outer.y"
            r="2.4"
            fill="var(--accent-text)"
          />
        </g>

        <!-- Sunrise marker (inline SVG icon, zero external asset dependency) -->
        <g v-if="sunriseCoord" :transform="`translate(${sunriseCoord.x - 6}, ${sunriseCoord.y - 6})`">
          <circle cx="6" cy="6" r="6" fill="var(--surface)" stroke="var(--border-2)" stroke-width="0.6" />
          <circle cx="6" cy="7" r="2.2" fill="#f59e0b" />
          <path d="M2 8.8h8M6 2.2v1.3M3.2 4.1l.9.9M8.8 4.1l-.9.9" stroke="#f59e0b" stroke-width="0.9" stroke-linecap="round" />
          <title>Sunrise {{ sunHours?.sunrise_label }}</title>
        </g>

        <!-- Sunset marker -->
        <g v-if="sunsetCoord" :transform="`translate(${sunsetCoord.x - 6}, ${sunsetCoord.y - 6})`">
          <circle cx="6" cy="6" r="6" fill="var(--surface)" stroke="var(--border-2)" stroke-width="0.6" />
          <path d="M7.6 3.5a2.6 2.6 0 1 0 1.4 4.7 2.2 2.2 0 0 1-1.4-4.7z" fill="#fb7185" />
          <title>Sunset {{ sunHours?.sunset_label }}</title>
        </g>

        <!-- Center readout -->
        <text x="110" y="96" text-anchor="middle" font-size="9" fill="var(--text-2)" class="mono">
          {{ windowLabel }}
        </text>
      </svg>

      <div class="legend-list" v-if="legendItems.length > 0">
        <div v-for="item in legendItems" :key="item.name" class="legend-item">
          <span class="legend-swatch" :style="{ background: item.color }"></span>
          <span class="legend-name">{{ item.label }}</span>
        </div>
      </div>
      <div class="legend-empty" v-else>
        <span>No intervals in window</span>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import {
  ActivityTypeDto,
  SunHoursDto,
  TimeBlockRecord,
  activityColor,
  activityLabel,
  formatClockHm,
  formatDayShort,
} from '../../types';

interface ArcSegment {
  key: string;
  path: string;
  color: string;
  isActive: boolean;
  tooltip: string;
}

export default defineComponent({
  name: 'SemiClock',
  props: {
    blocks: {
      type: Array as PropType<TimeBlockRecord[]>,
      required: true,
    },
    activeBlock: {
      type: Object as PropType<TimeBlockRecord | null>,
      default: null,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
    windowStartMs: {
      type: Number,
      required: true,
    },
    windowEndMs: {
      type: Number,
      required: true,
    },
  },
  data() {
    return {
      sunHours: null as SunHoursDto | null,
      nowMs: Date.now(),
      timerId: null as number | null,
    };
  },
  computed: {
    cx(): number {
      return 110;
    },
    cy(): number {
      return 106;
    },
    arcRadius(): number {
      return 62;
    },
    baseTrackPath(): string {
      return this.buildArcPath(0, 180, this.arcRadius);
    },
    windowLabel(): string {
      return formatDayShort(this.windowStartMs);
    },
    combinedBlocks(): TimeBlockRecord[] {
      const seen = new Set<string>();
      const out: TimeBlockRecord[] = [];
      for (const b of this.blocks) {
        if (!seen.has(b.id)) {
          seen.add(b.id);
          out.push(b);
        }
      }
      if (this.activeBlock && !seen.has(this.activeBlock.id)) {
        out.push(this.activeBlock);
      }
      return out;
    },
    arcSegments(): ArcSegment[] {
      const span = Math.max(1, this.windowEndMs - this.windowStartMs);
      const segments: ArcSegment[] = [];

      for (const b of this.combinedBlocks) {
        const rawEnd = b.payload.end_ms ?? this.nowMs;
        const clippedStart = Math.max(b.payload.start_ms, this.windowStartMs);
        const clippedEnd = Math.min(rawEnd, this.windowEndMs);
        if (clippedEnd <= clippedStart) {
          continue;
        }
        const startRatio = (clippedStart - this.windowStartMs) / span;
        const endRatio = (clippedEnd - this.windowStartMs) / span;
        const startDeg = Math.max(0, Math.min(180, startRatio * 180));
        const endDeg = Math.max(startDeg + 0.35, Math.min(180, endRatio * 180));
        const color = activityColor(this.activityTypes, b.payload.activity_type);
        const label = activityLabel(this.activityTypes, b.payload.activity_type);
        const path = this.buildArcPath(startDeg, endDeg, this.arcRadius);
        const endTxt = b.payload.end_ms === null ? 'now' : formatClockHm(b.payload.end_ms);
        segments.push({
          key: b.id,
          path,
          color,
          isActive: b.payload.end_ms === null,
          tooltip: `${b.payload.title || label} (${label}) · ${formatClockHm(b.payload.start_ms)}–${endTxt}`,
        });
      }

      return segments;
    },
    sunriseCoord(): { x: number; y: number } | null {
      if (!this.sunHours) return null;
      const frac = this.hourFractionInDay(this.sunHours.sunrise_ms);
      return this.hourPoint(frac, 97);
    },
    sunsetCoord(): { x: number; y: number } | null {
      if (!this.sunHours) return null;
      const frac = this.hourFractionInDay(this.sunHours.sunset_ms);
      return this.hourPoint(frac, 97);
    },
    nowPointer(): { inner: { x: number; y: number }; outer: { x: number; y: number } } | null {
      if (this.nowMs < this.windowStartMs || this.nowMs > this.windowEndMs) {
        return null;
      }
      const span = Math.max(1, this.windowEndMs - this.windowStartMs);
      const deg = ((this.nowMs - this.windowStartMs) / span) * 180;
      return {
        inner: this.polarToCartesian(this.cx, this.cy, 51, deg),
        outer: this.polarToCartesian(this.cx, this.cy, 72, deg),
      };
    },
    legendItems(): { name: string; label: string; color: string }[] {
      const seen = new Set<string>();
      const items: { name: string; label: string; color: string }[] = [];
      for (const b of this.combinedBlocks) {
        const name = b.payload.activity_type;
        if (seen.has(name)) continue;
        seen.add(name);
        items.push({
          name,
          label: activityLabel(this.activityTypes, name),
          color: activityColor(this.activityTypes, name),
        });
      }
      return items;
    },
  },
  methods: {
    polarToCartesian(cx: number, cy: number, radius: number, angleDeg: number) {
      const rad = ((angleDeg - 180) * Math.PI) / 180.0;
      return {
        x: cx + radius * Math.cos(rad),
        y: cy + radius * Math.sin(rad),
      };
    },
    hourPoint(hour: number, radius: number) {
      const clamped = Math.max(0, Math.min(24, hour));
      return this.polarToCartesian(this.cx, this.cy, radius, (clamped / 24) * 180);
    },
    hourFractionInDay(ms: number): number {
      const d = new Date(ms);
      return d.getHours() + d.getMinutes() / 60 + d.getSeconds() / 3600;
    },
    buildArcPath(startDeg: number, endDeg: number, radius: number): string {
      const start = this.polarToCartesian(this.cx, this.cy, radius, startDeg);
      const end = this.polarToCartesian(this.cx, this.cy, radius, endDeg);
      const largeArcFlag = endDeg - startDeg <= 180 ? '0' : '1';
      return `M ${start.x.toFixed(2)} ${start.y.toFixed(2)} A ${radius} ${radius} 0 ${largeArcFlag} 1 ${end.x.toFixed(2)} ${end.y.toFixed(2)}`;
    },
    async loadSunHours() {
      try {
        this.sunHours = await invoke<SunHoursDto>('get_sun_hours');
      } catch (e) {
        console.warn('Sun hours fallback:', e);
      }
    },
  },
  async mounted() {
    this.timerId = window.setInterval(() => {
      this.nowMs = Date.now();
    }, 30 * 1000);
    await this.loadSunHours();
  },
  beforeUnmount() {
    if (this.timerId !== null) {
      window.clearInterval(this.timerId);
    }
  },
});
</script>

<style scoped>
.semiclock-card {
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.semiclock-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.sun-meta {
  font-size: 11px;
  color: var(--text-2);
}

.sun-src {
  color: var(--text-3);
  font-size: 10px;
}

.semiclock-body {
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(98px, 1fr);
  gap: 0.65rem;
  align-items: center;
}

.clock-svg {
  width: 100%;
  max-height: 210px;
}

.legend-list {
  display: flex;
  flex-direction: column;
  gap: 0.32rem;
  max-height: 175px;
  overflow-y: auto;
  padding-right: 0.25rem;
}

.legend-item {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  font-size: 11px;
  color: var(--text-2);
}

.legend-swatch {
  width: 10px;
  height: 10px;
  border-radius: 3px;
  flex-shrink: 0;
}

.legend-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.legend-empty {
  font-size: 11px;
  color: var(--text-3);
  font-style: italic;
}

@media (max-width: 480px) {
  .semiclock-body {
    grid-template-columns: minmax(0, 1.35fr) minmax(88px, 1fr);
    gap: 0.45rem;
  }

  .legend-item {
    font-size: 10px;
    gap: 0.3rem;
  }

  .legend-swatch {
    width: 8px;
    height: 8px;
  }
}
</style>
