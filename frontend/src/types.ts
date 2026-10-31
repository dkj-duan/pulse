export interface DiskSample {
  name: string;
  mount: string;
  fs: string;
  kind: string;
  total: number;
  free: number;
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
}

export interface TempSample {
  label: string;
  celsius: number;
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
  disks: DiskSample[];
  nets: NetSample[];
  gpu: GpuSample | null;
  temps: TempSample[];
  battery?: { percent: number; acOnline: boolean } | null;
  uptimeSecs: number;
  procCount: number;
}

export interface ProcInfo {
  pid: number;
  parentPid: number | null;
  name: string;
  cpu: number;
  mem: number;
  path: string | null;
  diskRead: number;
  diskWrite: number;
  hasWindow: boolean;
  display?: string | null;
  netRx: number;
  netTx: number;
}

export interface StaticInfo {
  hostName: string;
  os: string;
  kernel: string;
  cpuBrand: string;
  physicalCores: number;
  logicalCores: number;
  appVersion: string;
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

export interface ConnInfo {
  protocol: string;
  local: string;
  remote: string;
  state: string;
  pid: number;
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

export interface AlertEntry {
  ts: number;
  rule: string;
  message: string;
}
