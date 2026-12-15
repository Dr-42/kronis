<template>
  <div class="graph-view">
    <error-display v-if="errorText" :errorText="errorText" @dismiss="errorText = ''" />

    <div class="panel-header">
      <div>
        <h1 class="panel-title">Knowledge Graph</h1>
        <div class="header-meta">
          {{ nodes.length }} nodes · {{ edges.length }} edges · {{ registry.length }} registry types
        </div>
      </div>

      <div class="header-actions">
        <span class="badge" :class="crsqliteLoaded ? 'badge-green' : ''">
          {{ crsqliteLoaded ? 'cr-sqlite CRDT' : 'SQLite local' }}
        </span>
        <button type="button" class="btn btn-sm" @click="loadAll">Refresh</button>
      </div>
    </div>

    <!-- Pending ActivityInference Review Queue -->
    <section class="card queue-card">
      <div class="queue-header">
        <span class="section-label" style="margin: 0">
          Pending ActivityInference Queue ({{ pendingInferences.length }})
        </span>
        <span class="queue-sub">Every proposal carries its evidence array</span>
      </div>

      <div v-if="pendingInferences.length === 0" class="empty-msg">
        No pending ActivityInference proposals in the queue.
      </div>

      <div v-else class="queue-list">
        <div v-for="inf in pendingInferences" :key="inf.id" class="inf-card">
          <div class="inf-top">
            <div class="inf-title-group">
              <strong class="inf-label">{{ inf.label }}</strong>
              <span class="badge badge-accent">{{ inf.band }}</span>
              <span class="badge">{{ Math.round(inf.confidence * 100) }}% conf</span>
              <span class="badge">{{ inf.model_version }}</span>
            </div>
            <div class="inf-btns">
              <button
                type="button"
                class="btn btn-green btn-sm"
                :disabled="busy"
                @click="resolveInf(inf.id, true)"
              >
                Accept
              </button>
              <button
                type="button"
                class="btn btn-danger btn-sm"
                :disabled="busy"
                @click="resolveInf(inf.id, false)"
              >
                Reject
              </button>
            </div>
          </div>
          <div class="evidence-row">
            <span class="ev-label">evidence:</span>
            <span v-for="ev in inf.evidence" :key="ev" class="badge">{{ ev }}</span>
            <span v-if="inf.evidence.length === 0" class="empty-inline">none</span>
          </div>
        </div>
      </div>
    </section>

    <!-- Interactive SVG Graph Visualizer -->
    <section class="card viz-section">
      <div class="viz-toolbar">
        <div class="filter-group">
          <label for="kind-filter">Kind</label>
          <div style="min-width: 220px">
            <custom-dropdown
              id="kind-filter"
              v-model="selectedKind"
              :options="kindDropdownOptions"
            />
          </div>
        </div>
        <span class="viz-note">Showing {{ positionedNodes.length }} nodes · click a node to inspect</span>
      </div>

      <div class="viz-split">
        <svg class="graph-svg" viewBox="0 0 680 380">
          <!-- Edges -->
          <g>
            <line
              v-for="edge in visibleEdges"
              :key="edge.id"
              :x1="edge.x1"
              :y1="edge.y1"
              :x2="edge.x2"
              :y2="edge.y2"
              :stroke="isEdgeHighlighted(edge) ? 'var(--accent-text)' : 'var(--border-2)'"
              :stroke-width="isEdgeHighlighted(edge) ? 1.8 : 1"
              :stroke-opacity="isEdgeHighlighted(edge) ? 0.95 : 0.45"
            >
              <title>{{ edge.kind }} ({{ edge.src.slice(0, 8) }} → {{ edge.dst.slice(0, 8) }})</title>
            </line>
          </g>

          <!-- Nodes -->
          <g
            v-for="n in positionedNodes"
            :key="n.node.id"
            class="svg-node"
            @click="selectedNodeId = n.node.id"
          >
            <circle
              :cx="n.x"
              :cy="n.y"
              :r="selectedNodeId === n.node.id ? 10 : 7"
              :fill="n.color"
              :stroke="selectedNodeId === n.node.id ? '#ffffff' : 'var(--bg)'"
              stroke-width="1.8"
            />
            <text
              :x="n.x"
              :y="n.y + 16"
              text-anchor="middle"
              font-size="8.5"
              fill="var(--text-2)"
              class="mono"
            >
              {{ shortNodeCaption(n.node) }}
            </text>
            <title>{{ n.node.kind }}: {{ n.node.id }}</title>
          </g>
        </svg>

        <div class="inspector">
          <div class="section-label">Node Inspector</div>
          <div v-if="selectedNode" class="inspector-body">
            <div class="ins-row">
              <span class="badge badge-accent">{{ selectedNode.kind }}</span>
              <span class="ins-id mono">{{ selectedNode.id }}</span>
            </div>
            <div class="ins-meta">
              owner: {{ selectedNode.owner }} · space: {{ selectedNode.space }}
            </div>
            <div class="ins-meta">
              updated: {{ formatTimestamp(selectedNode.updated_at) }}
            </div>
            <pre class="payload-pre">{{ JSON.stringify(selectedNode.payload, null, 2) }}</pre>

            <div class="section-label" style="margin-top: 0.75rem">
              Connected Edges ({{ selectedNodeEdges.length }})
            </div>
            <div v-for="e in selectedNodeEdges" :key="e.id" class="edge-chip">
              <span class="badge">{{ e.kind }}</span>
              <span class="mono">{{ e.src.slice(0, 8) }} → {{ e.dst.slice(0, 8) }}</span>
            </div>
          </div>
          <div v-else class="empty-msg">Click any node in the graph or table below.</div>
        </div>
      </div>
    </section>

    <!-- Node / Edge / Registry Tables -->
    <section class="card table-section">
      <div class="table-tabs">
        <div class="tab-pills">
          <button
            type="button"
            class="btn btn-sm"
            :class="{ 'btn-primary': activeTab === 'nodes' }"
            @click="activeTab = 'nodes'"
          >
            Nodes ({{ filteredNodes.length }})
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :class="{ 'btn-primary': activeTab === 'edges' }"
            @click="activeTab = 'edges'"
          >
            Edges ({{ edges.length }})
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :class="{ 'btn-primary': activeTab === 'registry' }"
            @click="activeTab = 'registry'"
          >
            Type Registry ({{ registry.length }})
          </button>
        </div>

        <input
          type="text"
          v-model="searchQuery"
          placeholder="Filter by kind, id, or payload..."
          class="search-input"
        />
      </div>

      <div class="table-scroll" v-if="activeTab === 'nodes'">
        <table class="data-table">
          <thead>
            <tr>
              <th>Kind</th>
              <th>ID</th>
              <th>Summary</th>
              <th>Updated</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="n in searchedNodes.slice(0, 120)"
              :key="n.id"
              :class="{ selected: selectedNodeId === n.id }"
              @click="selectedNodeId = n.id"
            >
              <td><span class="badge">{{ n.kind }}</span></td>
              <td class="mono">{{ n.id.slice(0, 13) }}…</td>
              <td>{{ shortNodeCaption(n) }}</td>
              <td class="mono">{{ formatTimestamp(n.updated_at) }}</td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="table-scroll" v-else-if="activeTab === 'edges'">
        <table class="data-table">
          <thead>
            <tr>
              <th>Kind</th>
              <th>Source</th>
              <th>Target</th>
              <th>Updated</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="e in edges.slice(0, 120)" :key="e.id">
              <td><span class="badge">{{ e.kind }}</span></td>
              <td class="mono">{{ e.src.slice(0, 13) }}…</td>
              <td class="mono">{{ e.dst.slice(0, 13) }}…</td>
              <td class="mono">{{ formatTimestamp(e.updated_at) }}</td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="table-scroll" v-else>
        <table class="data-table">
          <thead>
            <tr>
              <th>Category</th>
              <th>Kind</th>
              <th>Version</th>
              <th>Space</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in registry" :key="r.category + '-' + r.kind">
              <td><span class="badge">{{ r.category }}</span></td>
              <td class="mono">{{ r.kind }}</td>
              <td class="mono">v{{ r.version }}</td>
              <td class="mono">{{ r.space }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import CustomDropdown, { DropdownOption } from '../components/inputs/CustomDropdown.vue';
import {
  GraphEdge,
  GraphNode,
  GraphSnapshotDto,
  HomeStateDto,
  InferenceDto,
  TypeRegistryEntry,
  endOfLocalDayMs,
  formatClockHms,
  formatDayShort,
  formatError,
  startOfLocalDayMs,
} from '../types';

interface PositionedNode {
  node: GraphNode;
  x: number;
  y: number;
  color: string;
}

interface PositionedEdge {
  id: string;
  kind: string;
  src: string;
  dst: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

export default defineComponent({
  name: 'Graph',
  components: { ErrorDisplay, CustomDropdown },
  data() {
    return {
      nodes: [] as GraphNode[],
      edges: [] as GraphEdge[],
      registry: [] as TypeRegistryEntry[],
      pendingInferences: [] as InferenceDto[],
      crsqliteLoaded: false,
      selectedKind: 'ALL',
      selectedNodeId: null as string | null,
      activeTab: 'nodes' as 'nodes' | 'edges' | 'registry',
      searchQuery: '',
      busy: false,
      errorText: '',
      unlistenUpdated: null as UnlistenFn | null,
    };
  },
  computed: {
    distinctKinds(): string[] {
      const set = new Set(this.nodes.map((n) => n.kind));
      return Array.from(set).sort();
    },
    kindDropdownOptions(): DropdownOption[] {
      return [
        { value: 'ALL', label: `All Kinds (${this.nodes.length})` },
        ...this.distinctKinds.map((k) => ({
          value: k,
          label: k,
          color: this.kindColorMap[k],
        })),
      ];
    },
    filteredNodes(): GraphNode[] {
      if (this.selectedKind === 'ALL') {
        return this.nodes;
      }
      return this.nodes.filter((n) => n.kind === this.selectedKind);
    },
    searchedNodes(): GraphNode[] {
      const q = this.searchQuery.trim().toLowerCase();
      if (!q) return this.filteredNodes;
      return this.filteredNodes.filter(
        (n) =>
          n.kind.toLowerCase().includes(q) ||
          n.id.toLowerCase().includes(q) ||
          JSON.stringify(n.payload).toLowerCase().includes(q),
      );
    },
    kindColorMap(): Record<string, string> {
      const map: Record<string, string> = {};
      for (const entry of this.registry) {
        if (entry.category === 'node' && typeof entry.ui?.color === 'string') {
          map[entry.kind] = entry.ui.color;
        }
      }
      return map;
    },
    positionedNodes(): PositionedNode[] {
      const subset = this.filteredNodes.slice(0, 60);
      const count = subset.length;
      if (count === 0) return [];
      const cx = 340;
      const cy = 190;
      return subset.map((node, idx) => {
        const ring = idx % 2 === 0 ? 135 : 78;
        const angle = (idx / count) * Math.PI * 2 - Math.PI / 2;
        return {
          node,
          x: Math.round((cx + ring * Math.cos(angle) * 1.45) * 10) / 10,
          y: Math.round((cy + ring * Math.sin(angle) * 0.95) * 10) / 10,
          color: this.kindColorMap[node.kind] || '#6c63ff',
        };
      });
    },
    visibleEdges(): PositionedEdge[] {
      const byId = new Map<string, PositionedNode>();
      for (const pn of this.positionedNodes) {
        byId.set(pn.node.id, pn);
      }
      const out: PositionedEdge[] = [];
      for (const e of this.edges) {
        const s = byId.get(e.src);
        const d = byId.get(e.dst);
        if (s && d) {
          out.push({
            id: e.id,
            kind: e.kind,
            src: e.src,
            dst: e.dst,
            x1: s.x,
            y1: s.y,
            x2: d.x,
            y2: d.y,
          });
        }
      }
      return out;
    },
    selectedNode(): GraphNode | null {
      if (!this.selectedNodeId) return null;
      return this.nodes.find((n) => n.id === this.selectedNodeId) || null;
    },
    selectedNodeEdges(): GraphEdge[] {
      if (!this.selectedNodeId) return [];
      return this.edges.filter(
        (e) => e.src === this.selectedNodeId || e.dst === this.selectedNodeId,
      );
    },
  },
  methods: {
    async loadAll() {
      this.errorText = '';
      try {
        const [snap, home] = await Promise.all([
          invoke<GraphSnapshotDto>('get_graph_snapshot'),
          invoke<HomeStateDto>('get_home_state', {
            windowStartMs: startOfLocalDayMs(),
            windowEndMs: endOfLocalDayMs(),
          }),
        ]);
        this.nodes = snap.nodes;
        this.edges = snap.edges;
        this.registry = snap.registry;
        this.crsqliteLoaded = snap.crsqlite_loaded;
        this.pendingInferences = home.pending_inferences;
        if (!this.selectedNodeId && snap.nodes.length > 0) {
          this.selectedNodeId = snap.nodes[0].id;
        }
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
    async resolveInf(nodeId: string, accept: boolean) {
      this.busy = true;
      this.errorText = '';
      try {
        await invoke('resolve_inference', { nodeId, accept });
        await this.loadAll();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    isEdgeHighlighted(edge: PositionedEdge): boolean {
      if (!this.selectedNodeId) return false;
      return edge.src === this.selectedNodeId || edge.dst === this.selectedNodeId;
    },
    shortNodeCaption(node: GraphNode): string {
      const p = node.payload;
      const raw =
        (typeof p.title === 'string' && p.title) ||
        (typeof p.label === 'string' && p.label) ||
        (typeof p.name === 'string' && p.name) ||
        node.kind;
      return raw.length > 16 ? raw.slice(0, 15) + '…' : raw;
    },
    formatTimestamp(ms: number): string {
      return `${formatDayShort(ms)} ${formatClockHms(ms)}`;
    },
  },
  async mounted() {
    await this.loadAll();
    this.unlistenUpdated = await listen('kronis-updated', async () => {
      await this.loadAll();
    });
  },
  beforeUnmount() {
    if (this.unlistenUpdated) {
      this.unlistenUpdated();
      this.unlistenUpdated = null;
    }
  },
});
</script>

<style scoped>
.graph-view {
  padding: clamp(0.85rem, 2.2vw, 1.45rem);
  padding-bottom: 2rem;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.btn-sm {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}

.queue-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 0.65rem;
}

.queue-sub {
  font-size: 11px;
  color: var(--text-3);
}

.queue-list {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}

.inf-card {
  padding: 0.65rem 0.8rem;
  background: var(--surface-2);
  border: 1px solid var(--border-2);
  border-radius: 6px;
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.inf-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.inf-title-group {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.4rem;
}

.inf-btns {
  display: flex;
  gap: 0.4rem;
}

.evidence-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.35rem;
  font-size: 11px;
}

.ev-label {
  color: var(--text-3);
}

.viz-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.75rem;
  margin-bottom: 0.75rem;
}

.filter-group {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.filter-group label {
  font-size: 11px;
  color: var(--text-2);
}

.viz-note {
  font-size: 11px;
  color: var(--text-3);
}

.viz-split {
  display: grid;
  grid-template-columns: minmax(320px, 1.5fr) minmax(240px, 1fr);
  gap: 0.85rem;
}

.graph-svg {
  width: 100%;
  height: 360px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 6px;
}

.svg-node {
  cursor: pointer;
}

.inspector {
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.75rem;
  max-height: 360px;
  overflow-y: auto;
}

.ins-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex-wrap: wrap;
  margin-bottom: 0.35rem;
}

.ins-id {
  font-size: 10px;
  color: var(--text-3);
  word-break: break-all;
}

.ins-meta {
  font-size: 11px;
  color: var(--text-2);
  margin-bottom: 0.25rem;
}

.payload-pre {
  margin-top: 0.45rem;
  padding: 0.55rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 5px;
  font-size: 11px;
  color: var(--text);
  overflow-x: auto;
}

.edge-chip {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  font-size: 11px;
  margin-top: 0.3rem;
}

.table-tabs {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin-bottom: 0.75rem;
}

.tab-pills {
  display: flex;
  gap: 0.4rem;
}

.search-input {
  min-width: 220px;
}

.table-scroll {
  max-height: 320px;
  overflow: auto;
}

.data-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 11px;
}

.data-table th,
.data-table td {
  text-align: left;
  padding: 0.45rem 0.6rem;
  border-bottom: 1px solid var(--border);
}

.data-table th {
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--text-2);
}

.data-table tbody tr {
  cursor: pointer;
}

.data-table tbody tr:hover,
.data-table tbody tr.selected {
  background: var(--surface-2);
}

.empty-msg {
  font-size: 11px;
  color: var(--text-3);
  font-style: italic;
}

@media (max-width: 900px) {
  .viz-split {
    grid-template-columns: 1fr;
  }
}
</style>
