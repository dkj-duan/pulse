export type ThemeMode = "auto" | "light" | "dark";
export type Locale = "zh" | "en";
export type ProfileId = "default" | "gaming" | "battery" | "debug";
export type WidgetMode = "card" | "pill" | "bar" | "ring";
export type WidgetSurface = "glass" | "frosted" | "solid";
export type WidgetTheme = "auto" | "obsidian" | "frost" | "midnight" | "emerald";
export type WidgetRadius = "sharp" | "normal" | "round";
export type DockSide = "none" | "left" | "right";
export type MemTrend = "stable" | "rising" | "leaking";
export type PriorityLevel =
  | "idle"
  | "below_normal"
  | "normal"
  | "above_normal"
  | "high"
  | "realtime";
export type SignerStatus = "verified" | "unsigned" | "unknown";
export type PageId =
  | "overview"
  | "process"
  | "services"
  | "netstat"
  | "startup"
  | "history"
  | "settings";

export interface AutoProfileConfig {
  enabled: boolean;
  fullscreenToGaming: boolean;
  batteryToSaver: boolean;
  restoreProfile: ProfileId;
}

export interface WidgetConfig {
  mode: WidgetMode;
  surface: WidgetSurface;
  themeStyle: WidgetTheme;
  accentColor: string;
  radius: WidgetRadius;
  items: string[];
  barItems: string[];
  pingHost: string;
  showSpark: boolean;
  opacity: number;
  fontScale: number;
  clickThrough: boolean;
  locked: boolean;
  dock: DockSide;
  posX: number | null;
  posY: number | null;
}

export interface AlertConfig {
  enabled: boolean;
  cpuEnabled: boolean;
  cpuPct: number;
  cpuSecs: number;
  memEnabled: boolean;
  memPct: number;
  diskEnabled: boolean;
  diskFreeGb: number;
  gpuTempEnabled: boolean;
  gpuTemp: number;
  netDailyEnabled: boolean;
  netDailyGb: number;
  procCpuEnabled: boolean;
  procCpuPct: number;
}

export interface OverviewLayout {
  hiddenCards: string[];
  compactCores: boolean;
}

export interface AppSettings {
  version: number;
  themeMode: ThemeMode;
  locale: Locale;
  sampleIntervalMs: number;
  activeProfile: ProfileId;
  selectedGpuIndex: number;
  trayDynamicIcon: boolean;
  idleDestroyMainSecs: number;
  autoProfile: AutoProfileConfig;
  updateEndpoint: string;
  overview: OverviewLayout;
  widget: WidgetConfig;
  alert: AlertConfig;
}

export interface DiskSample {
  name: string;
  mount: string;
  fs: string;
  kind: string;
  total: number;
  free: number;
  readBps: number;
  writeBps: number;
  activePct: number;
  diskInstance: string | null;
}

export interface NetSample {
  name: string;
  rxBps: number;
  txBps: number;
  totalRx: number;
  totalTx: number;
}

export interface GpuSample {
  name: string;
  util: number;
  memUsed: number;
  memTotal: number;
  temp: number;
  powerWatts: number;
  fanPct: number | null;
  source: string;
}

export interface TempSample {
  label: string;
  celsius: number;
}

export interface FanSample {
  label: string;
  rpm: number;
}

export interface BatterySample {
  percent: number;
  acOnline: boolean;
}

export interface TopProcBrief {
  pid: number;
  name: string;
  display: string | null;
  cpu: number;
  mem: number;
  diskBps: number;
  netBps: number;
}

export interface Sample {
  ts: number;
  cpuTotal: number;
  cpuCores: number[];
  cpuFreqMhz: number;
  memUsed: number;
  memTotal: number;
  swapUsed: number;
  swapTotal: number;
  diskReadBps: number;
  diskWriteBps: number;
  diskActivePct: number;
  diskSource: string;
  disks: DiskSample[];
  nets: NetSample[];
  gpu: GpuSample | null;
  gpus: GpuSample[];
  temps: TempSample[];
  fans: FanSample[];
  cpuPowerWatts: number | null;
  sensorSource: string;
  battery: BatterySample | null;
  uptimeSecs: number;
  procCount: number;
  topProcs: TopProcBrief[];
  profile: string;
}

export interface WidgetTick {
  ts: number;
  cpuTotal: number;
  memPct: number;
  memUsed: number;
  memTotal: number;
  gpuUtil: number | null;
  gpuTemp: number | null;
  gpuMemPct: number | null;
  gpuName: string | null;
  gpuCount: number;
  netRxBps: number;
  netTxBps: number;
  diskReadBps: number;
  diskWriteBps: number;
  diskActivePct: number;
  uptimeSecs: number;
  procCount: number;
  battery: BatterySample | null;
  profile: string;
}

export type HistoryPoint = Pick<Sample, "ts" | "cpuTotal" | "diskReadBps" | "diskWriteBps"> & {
  nets: Pick<NetSample, "name" | "rxBps" | "txBps">[];
  gpus: Pick<GpuSample, "name" | "util">[];
};

export interface ProcInfo {
  pid: number;
  parentPid: number | null;
  name: string;
  cpu: number;
  mem: number;
  path: string | null;
  diskRead: number | null;
  diskWrite: number | null;
  hasWindow: boolean;
  display: string | null;
  netRx: number;
  netTx: number;
  status: string;
  company: string | null;
  memTrend: MemTrend;
  memGrowthBytes: number;
}

export interface ConnInfo {
  protocol: string;
  local: string;
  remote: string;
  state: string;
  pid: number;
}

export interface ProcessDetail {
  pid: number;
  parentPid: number | null;
  parentName: string | null;
  name: string;
  display: string | null;
  description: string | null;
  company: string | null;
  productName: string | null;
  signerStatus: SignerStatus;
  priority: PriorityLevel;
  affinityMask: number;
  affinityMaskHex: string;
  systemAffinityMaskHex: string;
  logicalCores: number;
  memTrend: MemTrend;
  memGrowthBytes: number;
  path: string | null;
  cmd: string[];
  cwd: string | null;
  startTimeSecs: number;
  runTimeSecs: number;
  cpu: number;
  mem: number;
  virtualMem: number;
  diskRead: number | null;
  diskWrite: number | null;
  netRx: number;
  netTx: number;
  status: string;
  suspended: boolean;
  connections: ConnInfo[];
}

export interface TrimMemoryResult {
  beforeBytes: number;
  afterBytes: number;
  freedBytes: number;
}

export interface AutoProfileEvent {
  profile: ProfileId;
  reason: "fullscreen" | "battery" | "restore";
}

export interface StaticInfo {
  hostName: string;
  os: string;
  kernel: string;
  cpuBrand: string;
  physicalCores: number;
  logicalCores: number;
  appVersion: string;
  isAdmin: boolean;
}

export interface MinuteStat {
  ts: number;
  cpuAvg: number;
  cpuMax: number;
  memAvg: number;
  memMax: number;
  gpuAvg: number | null;
  gpuMax: number | null;
  netRxAvg: number;
  netTxAvg: number;
  netRxBytes: number;
  netTxBytes: number;
  diskRAvg: number;
  diskWAvg: number;
}

export interface SpikeProc {
  pid: number;
  name: string;
  cpu: number;
  mem: number;
  diskBps: number;
  netBps: number;
}

export interface SpikeSnapshot {
  ts: number;
  kind: string;
  value: number;
  summary: string;
  topProcs: SpikeProc[];
}

export interface HistorySummary {
  avgCpu: number;
  maxCpu: number;
  avgMem: number;
  maxMem: number;
  rxTotal: number;
  txTotal: number;
  minutes: number;
}

export interface StartupItem {
  id: string;
  name: string;
  command: string;
  source: string;
  enabled: boolean;
  canToggle: boolean;
}

export interface ServiceInfo {
  name: string;
  display: string;
  state: string;
  running: boolean;
  pid: number;
  startType: string;
}

export interface AlertEntry {
  ts: number;
  rule: string;
  message: string;
}

export interface DataDirInfo {
  current: string;
  default: string;
}

export interface UpdateMeta {
  version: string;
  notes: string;
  currentVersion: string;
}
