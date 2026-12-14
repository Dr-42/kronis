<template>
  <div class="pattern-wrap">
    <svg
      ref="padSvg"
      class="pattern-svg"
      viewBox="0 0 240 240"
      role="application"
      aria-label="3 by 3 pattern lock grid"
      @pointerdown.prevent="onPointerDown"
      @pointermove.prevent="onPointerMove"
      @pointerup.prevent="finishStroke"
      @pointercancel.prevent="finishStroke"
    >
      <polyline
        v-if="polylinePoints"
        :points="polylinePoints"
        fill="none"
        class="pattern-line"
        :class="{ error: errorState }"
      />
      <line
        v-if="drawing && activeDots.length > 0 && pointerPos"
        :x1="dotCenter(activeDots[activeDots.length - 1]).x"
        :y1="dotCenter(activeDots[activeDots.length - 1]).y"
        :x2="pointerPos.x"
        :y2="pointerPos.y"
        class="pattern-line pattern-line-tail"
        :class="{ error: errorState }"
      />

      <g v-for="idx in 9" :key="idx - 1">
        <circle
          :cx="dotCenter(idx - 1).x"
          :cy="dotCenter(idx - 1).y"
          r="24"
          class="dot-hitbox"
        />
        <circle
          :cx="dotCenter(idx - 1).x"
          :cy="dotCenter(idx - 1).y"
          r="15"
          class="dot-ring"
          :class="{
            active: activeDots.includes(idx - 1),
            error: errorState && activeDots.includes(idx - 1),
          }"
        />
        <circle
          :cx="dotCenter(idx - 1).x"
          :cy="dotCenter(idx - 1).y"
          :r="activeDots.includes(idx - 1) ? 7 : 5"
          class="dot-core"
          :class="{
            active: activeDots.includes(idx - 1),
            error: errorState && activeDots.includes(idx - 1),
          }"
        />
      </g>
    </svg>

    <div class="pattern-footer">
      <span class="pattern-hint">
        {{
          activeDots.length > 0
            ? `${activeDots.length} dot${activeDots.length === 1 ? '' : 's'} connected`
            : hint
        }}
      </span>
      <button
        v-if="activeDots.length > 0 && showClear"
        type="button"
        class="btn btn-sm"
        @click="clearPattern"
      >
        Clear
      </button>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';

const GRID_CENTERS = [48, 120, 192];

export default defineComponent({
  name: 'PatternPad',
  props: {
    hint: {
      type: String,
      default: 'Drag across at least 4 dots',
    },
    showClear: {
      type: Boolean,
      default: true,
    },
    autoClearOnComplete: {
      type: Boolean,
      default: false,
    },
    errorState: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['update', 'complete'],
  data() {
    return {
      drawing: false,
      activeDots: [] as number[],
      pointerPos: null as { x: number; y: number } | null,
    };
  },
  computed: {
    polylinePoints(): string {
      if (this.activeDots.length < 2) return '';
      return this.activeDots
        .map((idx) => {
          const pt = this.dotCenter(idx);
          return `${pt.x},${pt.y}`;
        })
        .join(' ');
    },
  },
  methods: {
    dotCenter(idx: number): { x: number; y: number } {
      const col = idx % 3;
      const row = Math.floor(idx / 3);
      return { x: GRID_CENTERS[col], y: GRID_CENTERS[row] };
    },
    svgCoords(ev: PointerEvent): { x: number; y: number } | null {
      const el = this.$refs.padSvg as SVGSVGElement | undefined;
      if (!el) return null;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return null;
      return {
        x: ((ev.clientX - rect.left) / rect.width) * 240,
        y: ((ev.clientY - rect.top) / rect.height) * 240,
      };
    },
    hitDot(pt: { x: number; y: number }): number | null {
      for (let i = 0; i < 9; i += 1) {
        const c = this.dotCenter(i);
        const dx = pt.x - c.x;
        const dy = pt.y - c.y;
        if (dx * dx + dy * dy <= 27 * 27) {
          return i;
        }
      }
      return null;
    },
    pushDotWithIntermediate(nextIdx: number) {
      if (this.activeDots.includes(nextIdx)) return;
      if (this.activeDots.length > 0) {
        const prev = this.activeDots[this.activeDots.length - 1];
        const prevRow = Math.floor(prev / 3);
        const prevCol = prev % 3;
        const nextRow = Math.floor(nextIdx / 3);
        const nextCol = nextIdx % 3;
        const dRow = nextRow - prevRow;
        const dCol = nextCol - prevCol;
        // Standard Android pattern rule: include skipped midpoint dot if straight line passes through it
        if (
          (Math.abs(dRow) === 2 && dCol === 0) ||
          (Math.abs(dCol) === 2 && dRow === 0) ||
          (Math.abs(dRow) === 2 && Math.abs(dCol) === 2)
        ) {
          const midIdx = (prevRow + dRow / 2) * 3 + (prevCol + dCol / 2);
          if (!this.activeDots.includes(midIdx)) {
            this.activeDots.push(midIdx);
          }
        }
      }
      this.activeDots.push(nextIdx);
      this.$emit('update', this.activeDots.join('-'));
    },
    onPointerDown(ev: PointerEvent) {
      const el = this.$refs.padSvg as SVGSVGElement | undefined;
      if (el && el.setPointerCapture) {
        try {
          el.setPointerCapture(ev.pointerId);
        } catch {
          // Ignore if synthetic pointer event has no active pointer
        }
      }
      this.drawing = true;
      this.activeDots = [];
      const pt = this.svgCoords(ev);
      this.pointerPos = pt;
      if (pt) {
        const hit = this.hitDot(pt);
        if (hit !== null) {
          this.pushDotWithIntermediate(hit);
        }
      }
      this.$emit('update', this.activeDots.join('-'));
    },
    onPointerMove(ev: PointerEvent) {
      if (!this.drawing) return;
      const pt = this.svgCoords(ev);
      if (!pt) return;
      this.pointerPos = pt;
      const hit = this.hitDot(pt);
      if (hit !== null) {
        this.pushDotWithIntermediate(hit);
      }
    },
    finishStroke(ev: PointerEvent) {
      if (!this.drawing) return;
      this.drawing = false;
      this.pointerPos = null;
      const el = this.$refs.padSvg as SVGSVGElement | undefined;
      if (el && el.releasePointerCapture) {
        try {
          el.releasePointerCapture(ev.pointerId);
        } catch {
          // Ignore
        }
      }
      const seq = this.activeDots.join('-');
      this.$emit('update', seq);
      if (this.activeDots.length >= 4) {
        this.$emit('complete', seq);
      }
      if (this.autoClearOnComplete) {
        setTimeout(() => {
          this.activeDots = [];
          this.$emit('update', '');
        }, 260);
      }
    },
    clearPattern() {
      this.drawing = false;
      this.pointerPos = null;
      this.activeDots = [];
      this.$emit('update', '');
    },
  },
});
</script>

<style scoped>
.pattern-wrap {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.45rem;
}

.pattern-svg {
  width: min(210px, 100%);
  height: auto;
  aspect-ratio: 1 / 1;
  touch-action: none;
  user-select: none;
  border-radius: 14px;
  background: var(--surface-2);
  border: 1px solid var(--border);
  cursor: pointer;
}

.dot-hitbox {
  fill: transparent;
}

.dot-ring {
  fill: transparent;
  stroke: transparent;
  stroke-width: 2;
  transition: stroke 120ms ease, fill 120ms ease;
}

.dot-ring.active {
  fill: rgba(124, 108, 255, 0.14);
  stroke: var(--accent);
}

.dot-ring.error {
  fill: rgba(255, 100, 120, 0.16);
  stroke: var(--red);
}

.dot-core {
  fill: var(--text-3);
  transition: fill 120ms ease;
}

.dot-core.active {
  fill: var(--accent);
}

.dot-core.error {
  fill: var(--red);
}

.pattern-line {
  stroke: var(--accent);
  stroke-width: 5;
  stroke-linecap: round;
  stroke-linejoin: round;
  opacity: 0.85;
}

.pattern-line-tail {
  opacity: 0.45;
  stroke-dasharray: 5 5;
}

.pattern-line.error {
  stroke: var(--red);
}

.pattern-footer {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 0.6rem;
  min-height: 24px;
}

.pattern-hint {
  font-size: 11px;
  color: var(--text-2);
}
</style>
