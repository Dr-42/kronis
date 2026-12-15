export type ThemeId =
  | 'void'
  | 'plasma'
  | 'moss'
  | 'dusk'
  | 'paper'
  | 'copper'
  | 'abyss'
  | 'crimson'
  | 'nordic'
  | 'olive'
  | 'phosphor'
  | 'chalk';

export interface ThemeMeta {
  id: ThemeId;
  name: string;
  bg: string;
  accent: string;
}

export const THEME_OPTIONS: ThemeMeta[] = [
  { id: 'void', name: 'Void', bg: '#0a0a0c', accent: '#6c63ff' },
  { id: 'plasma', name: 'Plasma', bg: '#08060f', accent: '#c026d3' },
  { id: 'moss', name: 'Moss', bg: '#060c08', accent: '#22c55e' },
  { id: 'dusk', name: 'Dusk', bg: '#0c0812', accent: '#f59e0b' },
  { id: 'paper', name: 'Paper', bg: '#f5f0e8', accent: '#c2410c' },
  { id: 'copper', name: 'Copper', bg: '#0d0a06', accent: '#d97706' },
  { id: 'abyss', name: 'Abyss', bg: '#050a0e', accent: '#06b6d4' },
  { id: 'crimson', name: 'Crimson', bg: '#0e0608', accent: '#e11d48' },
  { id: 'nordic', name: 'Nordic', bg: '#12161f', accent: '#60a5fa' },
  { id: 'olive', name: 'Olive', bg: '#090b06', accent: '#84cc16' },
  { id: 'phosphor', name: 'Phosphor', bg: '#050805', accent: '#10b981' },
  { id: 'chalk', name: 'Chalk', bg: '#eef2f6', accent: '#2563eb' },
];

export interface TimeBlockPayload {
  start_ms: number;
  end_ms: number | null;
  activity_type: string;
  title: string;
  source: string;
  confidence: number | null;
  evidence: string[];
}

export interface TimeBlockRecord {
  id: string;
  payload: TimeBlockPayload;
}

export interface ActivityTypeDto {
  id: string;
  name: string;
  label: string;
  color_hex: string;
  icon?: string | null;
  icon_path?: string | null;
  parent: string | null;
  context_group: string | null;
}

export interface CachedWebIconDto {
  id: string;
  label: string;
  path: string;
  source_url: string;
  downloaded_at_ms: number;
}

export interface MicroLabelSet {
  hospital: string[];
  home: string[];
  universal: string[];
}

export type InferenceBand = 'suppress' | 'propose' | 'assert';

export interface InferenceDto {
  id: string;
  label: string;
  confidence: number;
  evidence: string[];
  band: InferenceBand;
  model_version: string;
  created_at: number;
}

export interface MicroLabelDto {
  id: string;
  label: string;
  context: string;
  target_node_id: string | null;
  is_negative: boolean;
  ts_ms: number;
}

export interface LiveTelemetryDto {
  hub_running: boolean;
  hub_addr: string;
  hub_error: string | null;
  sync_running: boolean;
  sync_addr: string;
  sync_error: string | null;
  total_batches: number;
  total_events: number;
  last_batch_ms: number | null;
  last_device_id: string | null;
  latest_hr_bpm: number | null;
  latest_steps: number | null;
  latest_battery_pct: number | null;
  latest_worn: boolean | null;
  latest_motion_pattern: string | null;
  latest_windows_count: number;
  latest_clusters_count: number;
  context_zone: string;
  context_app: string | null;
  screen_locked: boolean;
  digital_absent: boolean;
  last_inference_label: string | null;
  last_inference_band: string | null;
  device_id: string;
  device_name: string;
  device_kind: string;
  priority_device_id: string | null;
  priority_device_name: string | null;
  pending_alert: BlockAlertDto | null;
  devices: DevicePresenceDto[];
  active_theme?: ThemeId | null;
  active_cluster_id?: string | null;
  ai_backend?: string | null;
  top_pattern_matches?: { label: string; score: number; support_count: number }[];
  self_ai_tier?: number;
  ai_leader_device_id?: string | null;
  ai_leader_device_name?: string | null;
  ai_leader_tier?: number | null;
  is_this_device_ai_leader?: boolean;
}

export interface DevicePresenceDto {
  device_id: string;
  device_name: string;
  device_kind: string;
  last_active_ms: number;
  is_self: boolean;
  is_priority: boolean;
  sync_addr: string | null;
  ai_tier?: number;
  is_ai_leader?: boolean;
}

export interface BlockAlertDto {
  inference_id: string;
  label: string;
  title: string;
  from_label: string | null;
  confidence: number;
  band: string;
  evidence: string[];
  priority_device_id: string | null;
  priority_device_name: string | null;
  priority_device_kind: string | null;
  priority_last_active_ms: number | null;
  is_this_device_priority: boolean;
  created_at_ms: number;
  first_seen_local_ms: number;
}

export interface HomeStateDto {
  active_block: TimeBlockRecord | null;
  blocks: TimeBlockRecord[];
  activity_types: ActivityTypeDto[];
  micro_labels: MicroLabelSet;
  pending_inferences: InferenceDto[];
  recent_micro_labels: MicroLabelDto[];
  owner: string;
  space: string;
  display_name: string;
  live: LiveTelemetryDto;
}

export interface SplitResultDto {
  before: TimeBlockRecord;
  after: TimeBlockRecord;
}

export interface MicroLabelResultDto {
  micro_label_id: string;
  switched_block: TimeBlockRecord | null;
  is_negative: boolean;
}

export interface ResolveInferenceDto {
  resolved_node_id: string;
  accepted: boolean;
  switched_block: TimeBlockRecord | null;
  micro_label_id: string;
}

export interface ActivityDuration {
  activity_type: string;
  duration_ms: number;
  percentage: number;
}

export interface DailyBucket {
  day_utc: string;
  activity_type: string;
  duration_ms: number;
}

export interface AnalysisSummary {
  start_ms: number;
  end_ms: number;
  total_ms: number;
  breakdown: ActivityDuration[];
  daily_trends: DailyBucket[];
}

export interface GraphNode {
  id: string;
  kind: string;
  space: string;
  owner: string;
  created_at: number;
  updated_at: number;
  deleted: boolean;
  payload: Record<string, unknown>;
}

export interface GraphEdge {
  id: string;
  kind: string;
  src: string;
  dst: string;
  space: string;
  owner: string;
  created_at: number;
  updated_at: number;
  deleted: boolean;
  payload: Record<string, unknown>;
}

export interface TypeRegistryEntry {
  kind: string;
  category: 'node' | 'edge';
  version: number;
  payload_schema: Record<string, unknown>;
  constraints: Record<string, unknown>;
  ui: Record<string, unknown>;
  space: string;
  owner: string;
  updated_at: number;
  deleted: boolean;
}

export interface GraphSnapshotDto {
  nodes: GraphNode[];
  edges: GraphEdge[];
  registry: TypeRegistryEntry[];
  crsqlite_loaded: boolean;
  space: string;
  owner: string;
}

export interface ImportReportDto {
  block_types_imported: number;
  time_blocks_imported: number;
  midnight_stitches: number;
}

export interface MeshPeerDto {
  id: string;
  label: string;
  addr: string;
  added_at_ms: number;
  pubkey_hex?: string | null;
}

export interface MeshConfigDto {
  hub_addr: string;
  peers: MeshPeerDto[];
  trusted_pubkeys: string[];
  require_signed_hub?: boolean;
}

export interface PairingInvitePayloadDto {
  v: number;
  node_id: string;
  pubkey_hex: string;
  device_name: string;
  device_kind: string;
  owner: string;
  space: string;
  addrs: string[];
  hub_addrs: string[];
  issued_at_ms: number;
  expires_at_ms: number;
  signature: string;
}

export interface PairingInviteDto {
  invite_uri: string;
  payload: PairingInvitePayloadDto;
}

export interface AcceptPairingResultDto {
  paired_label: string;
  paired_addr: string;
  hub_addr: string | null;
  pubkey_hex: string;
  synced: boolean;
  applied_changes: number;
  sync_error: string | null;
}

export interface AiRuntimeStatusDto {
  platform: string;
  native_laya_supported: boolean;
  model_ready: boolean;
  ort_dylib_ready: boolean;
  engine_ready: boolean;
  active_backend: string;
  model_dir: string | null;
  ort_dylib_path: string | null;
  target_model_dir: string;
  model_repo_url: string;
  estimated_download_bytes: number;
  download_in_progress: boolean;
  system_one_enabled: boolean;
  system_one_url: string;
}

export interface LayaDownloadProgressDto {
  file: string;
  file_index: number;
  total_files: number;
  downloaded_bytes: number;
  total_bytes: number;
  progress_pct: number;
  done: boolean;
  error: string | null;
}

export interface ActivityPackEntryDto {
  name: string;
  color_hex: string;
  icon: string | null;
  icon_path: string | null;
  parent: string | null;
  context_group: string | null;
}

export interface OntologyPackDto {
  id: string;
  name: string;
  description: string;
  activity_types: ActivityPackEntryDto[];
}

export interface PackApplyReportDto {
  added: number;
  updated: number;
  removed_unused: number;
  preserved_in_use: number;
}

export interface ApplyOntologyPackResultDto {
  pack_id: string;
  pack_name: string;
  report: PackApplyReportDto;
}

export interface MeshInfoDto {
  node_id: string;
  pubkey_hex: string;
  owner: string;
  space: string;
  crsqlite_loaded: boolean;
  db_version: number | null;
  site_id_hex: string | null;
  db_path: string;
  config: MeshConfigDto;
  live: LiveTelemetryDto;
}

export interface SyncPeerResultDto {
  peer_addr: string;
  applied_changes: number;
  max_db_version: number;
  peer_pubkey: string;
}

export interface StaticSafeZone {
  name: string;
  lat: number;
  lon: number;
  radius_m: number;
}

export interface AppSettingsDto {
  owner: string;
  space: string;
  display_name: string;
  telemetry_hub_addr: string;
  location_zone: string;
  gps_tracking_enabled?: boolean;
  body_weight_kg?: number;
  static_zones?: StaticSafeZone[];
  ai_backend?: string;
  system_one_url?: string | null;
  system_one_model?: string | null;
  watch_menu_mode?: 'grid' | 'wheel' | 'list' | string;
  oauth_client_id?: string | null;
  oauth_client_secret?: string | null;
  oauth_client_secret_configured?: boolean;
  onboarding_completed?: boolean;
  selected_pack_id?: string | null;
}

export interface AccountSummaryDto {
  user_hash: string;
  email: string | null;
  display_name: string | null;
  avatar_url: string | null;
  auth_provider: string;
  space_id: string;
  created_at_ms: number;
  is_active: boolean;
}

export interface AuthStateDto {
  logged_in: boolean;
  active_user_hash: string | null;
  active_owner: string;
  active_space: string;
  active_email: string | null;
  active_display_name: string;
  active_avatar_url: string | null;
  session_token: string | null;
  oauth_client_id_configured: boolean;
  oauth_client_id: string | null;
  accounts: AccountSummaryDto[];
  pending_auth: {
    redirect_uri: string;
    state: string;
    started_at_ms: number;
  } | null;
}

export type DeviceLockMode = 'none' | 'password' | 'pattern' | 'biometrics';

export interface DeviceLockStateDto {
  mode: DeviceLockMode;
  locked: boolean;
  biometrics_available: boolean;
  biometrics_label: string;
  updated_at_ms: number;
  retry_after_sec: number;
  display_name: string;
  avatar_url: string | null;
}

export interface StartOAuthResultDto {
  auth_url: string;
  redirect_uri: string;
  state: string;
  browser_opened: boolean;
}

export interface DailyHealthSummaryPayload {
  date: string;
  steps: number;
  distance_m: number;
  active_kcal: number;
  avg_hr_bpm: number | null;
  min_hr_bpm: number | null;
  max_hr_bpm: number | null;
  hr_sample_count: number;
  active_minutes: number;
}

export interface RoutePoint {
  ts_ms: number;
  lat: number;
  lon: number;
  ele_m: number | null;
  hr_bpm: number | null;
  speed_mps: number | null;
}

export interface WorkoutSessionPayload {
  activity_type: string;
  title: string;
  start_ms: number;
  end_ms: number | null;
  steps: number;
  distance_m: number;
  calories_kcal: number;
  avg_hr_bpm: number | null;
  max_hr_bpm: number | null;
  elevation_gain_m: number;
  avg_pace_sec_per_km: number | null;
  gps_source: string;
  static_zone_suppressed: string | null;
}

export interface WorkoutWithRouteDto {
  session_id: string;
  timeblock_id: string | null;
  payload: WorkoutSessionPayload;
  points: RoutePoint[];
}

export interface FitnessSnapshotDto {
  today: DailyHealthSummaryPayload;
  daily_history: DailyHealthSummaryPayload[];
  workouts: WorkoutWithRouteDto[];
}

export interface HrSeriesPointDto {
  ts_ms: number;
  label: string;
  avg_bpm: number;
  min_bpm: number;
  max_bpm: number;
  samples: number;
}

export interface HrZoneDto {
  key: string;
  label: string;
  range: string;
  color: string;
  count: number;
  percentage: number;
}

export interface CircadianHourDto {
  hour: number;
  label: string;
  avg_hr_bpm: number | null;
  hr_samples: number;
  steps_est: number;
  motion_intensity: number;
}

export interface ActivityPhysiologyDto {
  activity_type: string;
  duration_ms: number;
  avg_hr_bpm: number | null;
  min_hr_bpm: number | null;
  max_hr_bpm: number | null;
  hr_samples: number;
  steps_est: number;
  avg_motion: number | null;
}

export interface HealthPhysioSummaryDto {
  hr_samples_total: number;
  mean_hr_bpm: number | null;
  resting_hr_p10: number | null;
  min_hr_bpm: number | null;
  max_hr_bpm: number | null;
  avg_battery_pct: number | null;
  worn_pct: number | null;
  steps_from_telemetry: number;
  telemetry_events_scanned: number;
}

export interface HealthTelemetrySeriesDto {
  start_ms: number;
  end_ms: number;
  hr_series: HrSeriesPointDto[];
  hr_zones: HrZoneDto[];
  hourly_circadian: CircadianHourDto[];
  activity_physiology: ActivityPhysiologyDto[];
  summary: HealthPhysioSummaryDto;
}

export interface SunHoursDto {
  sunrise_ms: number;
  sunset_ms: number;
  sunrise_label: string;
  sunset_label: string;
  source: string;
}

export function startOfLocalDayMs(date: Date = new Date()): number {
  const d = new Date(date.getTime());
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

export function endOfLocalDayMs(date: Date = new Date()): number {
  return startOfLocalDayMs(date) + 24 * 60 * 60 * 1000;
}

export function formatDurationMs(ms: number): string {
  const clamped = Math.max(0, Math.floor(ms));
  const totalSecs = Math.floor(clamped / 1000);
  const hours = Math.floor(totalSecs / 3600);
  const mins = Math.floor((totalSecs % 3600) / 60);
  const secs = totalSecs % 60;
  if (hours === 0 && mins === 0) {
    return `${secs}s`;
  }
  if (hours === 0) {
    return `${mins}m ${secs.toString().padStart(2, '0')}s`;
  }
  return `${hours}h ${mins.toString().padStart(2, '0')}m ${secs.toString().padStart(2, '0')}s`;
}

export function formatClockHm(ms: number): string {
  const d = new Date(ms);
  const hh = d.getHours().toString().padStart(2, '0');
  const mm = d.getMinutes().toString().padStart(2, '0');
  return `${hh}:${mm}`;
}

export function formatClockHms(ms: number): string {
  const d = new Date(ms);
  const hh = d.getHours().toString().padStart(2, '0');
  const mm = d.getMinutes().toString().padStart(2, '0');
  const ss = d.getSeconds().toString().padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

export function formatDayShort(ms: number): string {
  const d = new Date(ms);
  const y = d.getFullYear();
  const m = (d.getMonth() + 1).toString().padStart(2, '0');
  const day = d.getDate().toString().padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export function toDatetimeLocalValue(ms: number): string {
  const d = new Date(ms);
  const y = d.getFullYear();
  const m = (d.getMonth() + 1).toString().padStart(2, '0');
  const day = d.getDate().toString().padStart(2, '0');
  const hh = d.getHours().toString().padStart(2, '0');
  const mm = d.getMinutes().toString().padStart(2, '0');
  const ss = d.getSeconds().toString().padStart(2, '0');
  return `${y}-${m}-${day}T${hh}:${mm}:${ss}`;
}

export function activityColor(activityTypes: ActivityTypeDto[], name: string): string {
  const found = activityTypes.find((t) => t.name === name);
  return found ? found.color_hex : '#64748b';
}

export function activityIcon(activityTypes: ActivityTypeDto[], name: string): string {
  const found = activityTypes.find((t) => t.name === name);
  if (found?.icon) {
    return found.icon;
  }
  const fallbackMap: Record<string, string> = {
    'clinical.rounds': 'stethoscope',
    'clinical.opd': 'hospital-building',
    'clinical.ot': 'heart-pulse',
    'clinical.fnac': 'flask',
    'clinical.microscopy': 'microscope',
    'clinical.teaching': 'school',
    'clinical.admin': 'clipboard-check-outline',
    'clinical.documentation': 'file-document-outline',
    'study.pathology': 'flask',
    'study.exam': 'brain',
    'study.anki': 'notebook',
    'study.pdf': 'book-open-page-variant',
    'study.video': 'video',
    'study.recall': 'lightbulb-outline',
    'reading.physical': 'book-open-variant',
    'reading.digital': 'laptop',
    'reading.fiction': 'book-open-variant',
    'reading.reference': 'notebook',
    coding: 'code-tags',
    writing: 'file-document-outline',
    email: 'email-outline',
    meeting: 'account-group',
    'admin.general': 'briefcase',
    'admin.academic': 'school',
    'break.meal': 'food-apple',
    'break.rest': 'coffee',
    'break.walk': 'walk',
    commute: 'car',
    workout: 'dumbbell',
    woodworking: 'hammer-wrench',
    sleep: 'sleep',
  };
  return fallbackMap[name] || 'tag-outline';
}

export function activityIconPath(activityTypes: ActivityTypeDto[], name: string): string | null {
  const found = activityTypes.find((t) => t.name === name);
  return found?.icon_path || null;
}

export function activityLabel(activityTypes: ActivityTypeDto[], name: string): string {
  const found = activityTypes.find((t) => t.name === name);
  if (found) {
    return found.label;
  }
  return name
    .split('.')
    .map((part) => (part.length > 0 ? part[0].toUpperCase() + part.slice(1) : ''))
    .join(' · ');
}

export function formatError(err: unknown): string {
  if (typeof err === 'string') {
    return err;
  }
  if (err && typeof err === 'object' && 'message' in err) {
    return String((err as { message: unknown }).message);
  }
  return JSON.stringify(err);
}
