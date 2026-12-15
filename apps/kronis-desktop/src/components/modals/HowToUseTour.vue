<template>
  <div v-if="activeStep" class="tour-root">
    <!-- Intercepts stray background clicks during the tour without closing accidentally -->
    <div class="tour-shield" aria-hidden="true"></div>

    <!-- Animated CSS bounding-box spotlight -->
    <div
      class="tour-spotlight"
      :class="{ ready: boxReady }"
      :style="spotlightStyle"
      aria-hidden="true"
    >
      <span class="tour-corner tl"></span>
      <span class="tour-corner tr"></span>
      <span class="tour-corner bl"></span>
      <span class="tour-corner br"></span>
    </div>

    <!-- Floating step-by-step coach card -->
    <section
      ref="tourCard"
      class="tour-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="tour-step-title"
      :style="cardStyle"
    >
      <div class="tour-card-head">
        <span class="tour-step-badge">
          Step {{ currentIndex + 1 }} of {{ resolvedSteps.length }}
        </span>
        <button
          type="button"
          class="tour-close-btn"
          aria-label="Close How to Use tour"
          @click="closeTour"
        >
          ×
        </button>
      </div>

      <div :key="activeStep.id" class="tour-copy-anim">
        <h3 id="tour-step-title" class="tour-title">{{ activeStep.title }}</h3>
        <p class="tour-desc">{{ activeStep.description }}</p>
      </div>

      <div class="tour-dots" role="tablist" aria-label="Tour steps">
        <button
          v-for="(s, idx) in resolvedSteps"
          :key="s.id"
          type="button"
          class="tour-dot"
          :class="{ active: idx === currentIndex, done: idx < currentIndex }"
          :aria-label="`Go to step ${idx + 1}: ${s.title}`"
          @click="goToStep(idx)"
        ></button>
      </div>

      <div class="tour-actions">
        <button
          v-if="currentIndex > 0"
          type="button"
          class="btn btn-sm"
          @click="prevStep"
        >
          ← Back
        </button>
        <button
          v-else
          type="button"
          class="btn btn-sm tour-skip-btn"
          @click="closeTour"
        >
          Skip
        </button>

        <div style="flex: 1"></div>

        <button
          v-if="currentIndex > 0"
          type="button"
          class="btn btn-sm tour-skip-btn"
          @click="closeTour"
        >
          Skip
        </button>

        <button
          ref="nextBtn"
          type="button"
          class="btn btn-primary btn-sm"
          @click="nextStep"
        >
          {{ currentIndex + 1 >= resolvedSteps.length ? 'Finish ✓' : 'Next →' }}
        </button>
      </div>
    </section>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';

export interface TourStepSpec {
  id: string;
  selector: string;
  title: string;
  description: string;
  requiresAside?: boolean;
}

const DEFAULT_STEPS: TourStepSpec[] = [
  {
    id: 'semiclock',
    selector: '[data-tour="semiclock"]',
    title: '24-Hour Continuum Clock',
    description:
      'Your entire day wraps around this dial with sunrise/sunset markers and activity colors. Tap any arc segment to inspect or edit it.',
  },
  {
    id: 'status',
    selector: '[data-tour="status-card"]',
    title: 'Live Activity Timer',
    description:
      'Tracks your active TimeBlock in real time. Tap "+ Switch Block" above or any 1-tap Frequent Task below to switch without gaps.',
  },
  {
    id: 'timecards',
    selector: '[data-tour="time-cards"]',
    title: 'Contiguous Timeline Cards',
    description:
      'Blocks stay strictly contiguous (end = next start). Right-click or tap Split / Adjust on any card to trim times or re-tag.',
  },
  {
    id: 'pulse',
    selector: '[data-tour="live-pulse"]',
    title: 'Passive Context & Local AI',
    description:
      'Displays active device context, optional Wear OS heart rate, and your local AI backend. Open Inspector for cluster & model details.',
  },
  {
    id: 'microdeck',
    selector: '[data-tour="micro-deck"]',
    title: '1-Tap Tags & AI Corrections',
    description:
      'Record quick context labels or press "Wrong label" when a suggestion misses — feedback updates your local AI priors immediately.',
  },
  {
    id: 'bottomnav',
    selector: '[data-tour="bottom-nav"]',
    title: 'Workspace Switcher',
    description:
      'Move cleanly between Now, History, Trends, Health & Workouts, Knowledge Graph (AI proposals), and Device Mesh / Pairing.',
  },
  {
    id: 'sidebar',
    selector: '[data-tour="sidebar-prefs"]',
    title: 'Preferences, Accounts & Replay',
    description:
      'Configure Settings, Themes, App Lock, Laya ONNX, Google or local accounts, or replay onboarding and this tour anytime.',
    requiresAside: true,
  },
];

export default defineComponent({
  name: 'HowToUseTour',
  emits: ['close', 'requestAside'],
  data() {
    return {
      currentIndex: 0,
      boxReady: false,
      boxRect: { x: 24, y: 24, w: 320, h: 160 },
      cardPos: { x: 24, y: 200 },
      resizeObs: null as ResizeObserver | null,
      rafId: 0,
      resolvedSteps: [] as TourStepSpec[],
    };
  },
  computed: {
    activeStep(): TourStepSpec | null {
      return this.resolvedSteps[this.currentIndex] ?? null;
    },
    spotlightStyle(): Record<string, string> {
      return {
        transform: `translate3d(${Math.round(this.boxRect.x)}px, ${Math.round(this.boxRect.y)}px, 0)`,
        width: `${Math.round(this.boxRect.w)}px`,
        height: `${Math.round(this.boxRect.h)}px`,
        opacity: this.boxReady ? '1' : '0',
      };
    },
    cardStyle(): Record<string, string> {
      return {
        transform: `translate3d(${Math.round(this.cardPos.x)}px, ${Math.round(this.cardPos.y)}px, 0)`,
      };
    },
  },
  methods: {
    rebuildAvailableSteps() {
      const steps = DEFAULT_STEPS.filter((s) => {
        if (s.requiresAside) return true;
        const el = document.querySelector(s.selector) as HTMLElement | null;
        return Boolean(el);
      });
      this.resolvedSteps = steps.length > 0 ? steps : DEFAULT_STEPS;
    },
    syncAsideForStep(step: TourStepSpec | null) {
      this.$emit('requestAside', Boolean(step?.requiresAside));
    },
    measureCurrentStep(scrollTarget = true) {
      const step = this.activeStep;
      if (!step) return;
      const el = document.querySelector(step.selector) as HTMLElement | null;
      if (!el) {
        this.boxReady = false;
        return;
      }

      if (scrollTarget) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center', inline: 'nearest' });
      }

      const updateGeometry = () => {
        const rect = el.getBoundingClientRect();
        if (rect.width < 4 || rect.height < 4) return;
        const pad = 6;
        const vw = window.innerWidth;
        const vh = window.innerHeight;
        const x = Math.max(4, rect.left - pad);
        const y = Math.max(4, rect.top - pad);
        const maxW = vw - x - 4;
        const maxH = vh - y - 4;
        const w = Math.min(rect.width + pad * 2, maxW);
        const h = Math.min(rect.height + pad * 2, maxH);

        this.boxRect = { x, y, w, h };
        this.boxReady = true;
        this.placeCard(x, y, w, h);
      };

      updateGeometry();
      if (scrollTarget) {
        window.setTimeout(updateGeometry, 240);
      }
    },
    placeCard(bx: number, by: number, bw: number, bh: number) {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const cardEl = this.$refs.tourCard as HTMLElement | undefined;
      const cardW = cardEl ? Math.min(cardEl.offsetWidth || 320, vw - 24) : Math.min(320, vw - 24);
      const cardH = cardEl ? cardEl.offsetHeight || 190 : 190;
      const gap = 14;
      const margin = 12;

      let cx = Math.min(Math.max(margin, bx), vw - cardW - margin);
      let cy = by + bh + gap;

      const spaceBelow = vh - (by + bh + gap) - margin;
      const spaceAbove = by - gap - margin;
      const spaceRight = vw - (bx + bw + gap) - margin;
      const spaceLeft = bx - gap - margin;

      if (spaceBelow >= cardH) {
        cy = by + bh + gap;
      } else if (spaceAbove >= cardH) {
        cy = by - cardH - gap;
      } else if (spaceRight >= cardW) {
        cx = bx + bw + gap;
        cy = Math.min(Math.max(margin, by), vh - cardH - margin);
      } else if (spaceLeft >= cardW) {
        cx = bx - cardW - gap;
        cy = Math.min(Math.max(margin, by), vh - cardH - margin);
      } else {
        cy = Math.max(margin, vh - cardH - margin);
      }

      this.cardPos = {
        x: Math.min(Math.max(margin, cx), Math.max(margin, vw - cardW - margin)),
        y: Math.min(Math.max(margin, cy), Math.max(margin, vh - cardH - margin)),
      };
    },
    goToStep(idx: number) {
      if (idx < 0 || idx >= this.resolvedSteps.length) return;
      this.currentIndex = idx;
      this.syncAsideForStep(this.activeStep);
      this.$nextTick(() => {
        window.setTimeout(() => {
          this.measureCurrentStep(true);
          const btn = this.$refs.nextBtn as HTMLButtonElement | undefined;
          btn?.focus({ preventScroll: true });
        }, this.activeStep?.requiresAside ? 230 : 40);
      });
    },
    nextStep() {
      if (this.currentIndex + 1 >= this.resolvedSteps.length) {
        this.closeTour();
      } else {
        this.goToStep(this.currentIndex + 1);
      }
    },
    prevStep() {
      if (this.currentIndex > 0) {
        this.goToStep(this.currentIndex - 1);
      }
    },
    closeTour() {
      this.$emit('requestAside', false);
      this.$emit('close');
    },
    onViewportChange() {
      if (this.rafId) cancelAnimationFrame(this.rafId);
      this.rafId = requestAnimationFrame(() => this.measureCurrentStep(false));
    },
    onKeydown(ev: KeyboardEvent) {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        this.closeTour();
      } else if (ev.key === 'ArrowRight') {
        ev.preventDefault();
        this.nextStep();
      } else if (ev.key === 'ArrowLeft') {
        ev.preventDefault();
        this.prevStep();
      }
    },
  },
  mounted() {
    this.rebuildAvailableSteps();
    this.syncAsideForStep(this.activeStep);
    window.addEventListener('resize', this.onViewportChange, { passive: true });
    window.addEventListener('scroll', this.onViewportChange, { passive: true, capture: true });
    document.addEventListener('keydown', this.onKeydown);

    if (typeof ResizeObserver !== 'undefined') {
      this.resizeObs = new ResizeObserver(() => this.onViewportChange());
      this.resizeObs.observe(document.body);
    }

    this.$nextTick(() => {
      window.setTimeout(() => {
        this.measureCurrentStep(true);
        const btn = this.$refs.nextBtn as HTMLButtonElement | undefined;
        btn?.focus({ preventScroll: true });
      }, 90);
    });
  },
  beforeUnmount() {
    if (this.rafId) cancelAnimationFrame(this.rafId);
    this.resizeObs?.disconnect();
    window.removeEventListener('resize', this.onViewportChange);
    window.removeEventListener('scroll', this.onViewportChange, true);
    document.removeEventListener('keydown', this.onKeydown);
    this.$emit('requestAside', false);
  },
});
</script>

<style scoped>
.tour-root {
  position: fixed;
  inset: 0;
  z-index: 300;
  pointer-events: none;
}

.tour-shield {
  position: fixed;
  inset: 0;
  pointer-events: auto;
  background: transparent;
}

.tour-spotlight {
  position: fixed;
  top: 0;
  left: 0;
  border-radius: 11px;
  border: 2px solid var(--accent);
  box-shadow:
    0 0 0 9999px rgba(5, 8, 15, 0.72),
    0 0 0 1px rgba(255, 255, 255, 0.12),
    0 0 26px rgba(124, 108, 255, 0.36);
  pointer-events: none;
  z-index: 301;
}

@media (prefers-reduced-motion: no-preference) {
  .tour-spotlight {
    transition:
      transform 0.34s cubic-bezier(0.22, 1, 0.36, 1),
      width 0.34s cubic-bezier(0.22, 1, 0.36, 1),
      height 0.34s cubic-bezier(0.22, 1, 0.36, 1),
      opacity 0.2s ease;
  }

  .tour-card {
    transition: transform 0.34s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .tour-corner {
    animation: tour-corner-pulse 2.2s ease-in-out infinite;
  }

  .tour-copy-anim {
    animation: tour-copy-in 0.22s ease-out;
  }
}

@keyframes tour-corner-pulse {
  0%,
  100% {
    opacity: 0.95;
    transform: scale(1);
  }
  50% {
    opacity: 0.5;
    transform: scale(1.08);
  }
}

@keyframes tour-copy-in {
  from {
    opacity: 0;
    transform: translateY(4px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.tour-corner {
  position: absolute;
  width: 14px;
  height: 14px;
  border-color: var(--accent-text);
  border-style: solid;
  border-width: 0;
}

.tour-corner.tl {
  top: -5px;
  left: -5px;
  border-top-width: 3px;
  border-left-width: 3px;
  border-top-left-radius: 6px;
}

.tour-corner.tr {
  top: -5px;
  right: -5px;
  border-top-width: 3px;
  border-right-width: 3px;
  border-top-right-radius: 6px;
}

.tour-corner.bl {
  bottom: -5px;
  left: -5px;
  border-bottom-width: 3px;
  border-left-width: 3px;
  border-bottom-left-radius: 6px;
}

.tour-corner.br {
  bottom: -5px;
  right: -5px;
  border-bottom-width: 3px;
  border-right-width: 3px;
  border-bottom-right-radius: 6px;
}

.tour-card {
  position: fixed;
  top: 0;
  left: 0;
  width: min(330px, calc(100vw - 24px));
  padding: 0.95rem 1rem;
  border-radius: 12px;
  border: 1px solid var(--accent);
  background: var(--surface);
  color: var(--text);
  box-shadow: 0 18px 44px rgba(0, 0, 0, 0.55);
  pointer-events: auto;
  z-index: 302;
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.tour-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.tour-step-badge {
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  padding: 0.16rem 0.5rem;
  border-radius: 999px;
  background: var(--accent-dim);
  color: var(--accent-text);
}

.tour-close-btn {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text-2);
  font-size: 16px;
  line-height: 1;
  cursor: pointer;
}

.tour-close-btn:hover {
  color: var(--text);
  border-color: var(--border-2);
}

.tour-title {
  margin: 0 0 0.25rem 0;
  font-size: 15px;
  font-weight: 700;
  color: var(--text);
}

.tour-desc {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.48;
  color: var(--text-2);
}

.tour-dots {
  display: flex;
  align-items: center;
  gap: 5px;
}

.tour-dot {
  height: 6px;
  width: 14px;
  padding: 0;
  border: none;
  border-radius: 999px;
  background: var(--border-2);
  cursor: pointer;
  transition: width 0.2s ease, background 0.2s ease;
}

.tour-dot.active {
  width: 24px;
  background: var(--accent);
}

.tour-dot.done {
  background: var(--green);
}

.tour-actions {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}

.tour-skip-btn {
  color: var(--text-3);
}
</style>
