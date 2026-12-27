import { invoke } from '@tauri-apps/api/core';

export type Text = { tr: string; en: string };
export type Rule = {
  id: string; group: string; name: Text; about: Text; risk: 'low' | 'medium' | 'high';
  admin: boolean; default: boolean; skip_if_running: string[];
};
export type RuleReport = {
  id: string; files: number; bytes: number; blocked_by: string | null; denied: boolean; sample: { path: string; size: number }[];
};
export type Scan = { time: number; reports: RuleReport[] };
export type CleanReport = { files: number; bytes: number; skipped: number; not_run: [string, string][]; recycled: string[] };
export type Finding = { id: string; severity: 'good' | 'info' | 'advice' | 'warning'; count: number; bytes: number; points: number };
export type Tweak = { id: string; group: string; recommended: boolean; admin: boolean; applied: boolean; available: boolean };
export type StartupItem = {
  id: string; name: string; source: string; command: string; exe: string | null; missing: boolean; enabled: boolean; admin: boolean;
};
export type Update = { id: string; name: string; current: string; available: string };
export type SmartReport = { score: number; findings: Finding[]; junk: Scan; privacy: Tweak[]; startup: StartupItem[]; updates: Update[] | null };
export type StartType = 'boot' | 'system' | 'auto' | 'auto_delayed' | 'manual' | 'disabled';
export type Service = {
  name: string; display: string; description: string; start: StartType; running: boolean; path: string; windows: boolean; locked: boolean;
};
export type Volume = { mount: string; label: string; kind: string; total: number; free: number };
export type Sample = {
  cpu_name: string; cpu: number | null; cpu_mhz: number; mem_total: number; mem_used: number;
  gpus: { name: string; vram_total: number; vram_used: number | null; usage: number | null }[];
  disk_active: number | null; disk_read: number | null; disk_write: number | null;
  net_down: number; net_up: number; volumes: Volume[]; uptime: number; processes: number;
};
export type Process = { pid: number; started: number; name: string; path: string | null; cpu: number; memory: number; locked: boolean };
export type Program = {
  id: string; name: string; publisher: string; version: string; size: number; installed: string;
  location: string | null; store: boolean; machine: boolean;
};
export type Leftover = { path: string; registry: boolean; size: number; sure: boolean; admin: boolean };
export type Child = { name: string; path: string; size: number; files: number; dir: boolean };
export type View = { path: string; size: number; files: number; children: Child[] };
export type LargeFile = { size: number; modified: number; path: string };
export type FileType = { ext: string; size: number; files: number };
export type DiskReport = { view: View; largest: LargeFile[]; types: FileType[]; denied: number };
export type Group = { id: string; size: number; files: { path: string; modified: number }[] };
export type Artifact = { path: string; kind: string; size: number; used: number };
export type Profile = 'balanced' | 'gaming' | 'work' | 'battery';
export type ProfileState = { profile: Profile; since: number; automatic: boolean };
export type Tool = 'dism_check' | 'dism_scan' | 'dism_restore' | 'sfc' | 'chkdsk_scan' | 'component_cleanup' | 'flush_dns' | 'winsock_reset';
export type RepairReport = { code: number; ok: boolean; reboot: boolean; lines: string[] };
export type Entry = {
  id: string; time: number; kind: string; status: 'done' | 'partial' | 'failed' | 'undone'; target: string;
  items: number; bytes: number; detail: string[]; undo: { type: string } | null;
};
export type Schedule = {
  enabled: boolean; frequency: 'daily' | 'weekly' | 'monthly'; weekday: number; day: number; hour: number; minute: number; rules: string[];
};
export type Settings = {
  language: 'system' | 'tr' | 'en'; theme: 'system' | 'light' | 'dark'; mode: 'easy' | 'expert';
  protected: string[]; recycle_junk: boolean; schedule: Schedule;
  automation: { game_detect: boolean; games: string[]; battery_saver: boolean };
  gaming: { best_power: boolean; game_mode: boolean; no_recording: boolean; mute_notifications: boolean; close: string[] };
  tray: boolean; start_with_windows: boolean; autostart_offered: boolean; check_updates: boolean;
  screenshots: { enabled: boolean; shortcut: Shortcut; text_enabled: boolean; text_shortcut: Shortcut; folder: string | null; save_copies: boolean };
};
/** `vk` is the Windows key code, the same number as `keyCode` in the browser. */
export type Shortcut = { ctrl: boolean; alt: boolean; shift: boolean; win: boolean; vk: number };
export type Password = { id: string; name: string; username: string; shortcut: Shortcut; with_username: boolean; enter: boolean };
export type Area = { x: number; y: number; width: number; height: number };
export type ShotScene = { width: number; height: number; windows: Area[]; turkish: boolean; read: boolean };
export type ShotAction = 'copy' | 'save' | 'text';
export type Info = { version: string; elevated: boolean; turkish: boolean; settings: Settings; schedulable: string[] };
export type ApiError = { code: string; detail?: string };
export type Progress = { job: string; percent: number | null; message: string; items: number; bytes: number };

export const api = {
  info: () => invoke<Info>('app_info'),
  saveSettings: (settings: Settings) => invoke<Settings>('settings_set', { settings }),
  cancel: (job: string) => invoke<void>('cancel', { job }),
  rules: () => invoke<Rule[]>('rules'),
  smartScan: () => invoke<SmartReport>('smart_scan'),
  junkScan: (ids: string[]) => invoke<Scan>('junk_scan', { ids }),
  clean: (ids: string[], scannedAt: number) => invoke<CleanReport>('clean', { ids, scannedAt }),
  startup: () => invoke<StartupItem[]>('startup_list'),
  startupIcons: () => invoke<Record<string, string>>('startup_icons'),
  setStartup: (id: string, enabled: boolean) => invoke<void>('startup_set', { id, enabled }),
  services: () => invoke<Service[]>('services_list'),
  serviceIcons: () => invoke<Record<string, string>>('services_icons'),
  setServiceStart: (name: string, start: StartType) => invoke<void>('service_start', { name, start }),
  runService: (name: string, run: boolean) => invoke<void>('service_run', { name, run }),
  sample: () => invoke<Sample>('monitor_sample'),
  processes: () => invoke<Process[]>('processes'),
  endProcess: (pid: number, started: number) => invoke<void>('process_end', { pid, started }),
  volumes: () => invoke<Volume[]>('volumes'),
  programs: () => invoke<Program[]>('apps_list'),
  programIcons: (ids: string[]) => invoke<Record<string, string>>('apps_icons', { ids }),
  iconsByName: (names: string[]) => invoke<Record<string, string>>('apps_icons_by_name', { names }),
  uninstall: (id: string) => invoke<{ removed: boolean; leftovers: Leftover[] }>('app_uninstall', { id }),
  removeLeftovers: (paths: string[]) => invoke<CleanReport>('leftovers_remove', { paths }),
  analyze: (root: string) => invoke<DiskReport>('disk_analyze', { root }),
  diskView: (path: string) => invoke<View>('disk_view', { path }),
  recycleLarge: (paths: string[]) => invoke<CleanReport>('disk_recycle', { paths }),
  findDupes: (roots: string[], minSize: number) => invoke<Group[]>('dupes_find', { roots, minSize }),
  removeDupes: (paths: string[]) => invoke<CleanReport>('dupes_remove', { paths }),
  devScan: (root: string) => invoke<Artifact[]>('dev_scan', { root }),
  devRemove: (paths: string[]) => invoke<CleanReport>('dev_remove', { paths }),
  reveal: (path: string) => invoke<void>('reveal', { path }),
  openPage: (page: 'security' | 'windows_update' | 'storage' | 'recycle_bin' | 'keyboard' | 'project') => invoke<void>('open_page', { page }),
  tweaks: () => invoke<Tweak[]>('tweaks_list'),
  applyTweaks: (ids: string[]) => invoke<[string, ApiError][]>('tweaks_apply', { ids }),
  revertTweak: (id: string) => invoke<void>('tweak_revert', { id }),
  profile: () => invoke<ProfileState | null>('profile_get'),
  setProfile: (profile: Profile) => invoke<ProfileState | null>('profile_set', { profile }),
  repair: (tool: Tool) => invoke<RepairReport>('repair_run', { tool }),
  updates: () => invoke<Update[]>('updates_list'),
  updateApp: (id: string, name: string) => invoke<void>('update_app', { id, name }),
  passwords: () => invoke<{ items: Password[]; refused: string[] }>('passwords_list'),
  passwordSecret: (id: string) => invoke<string>('password_secret', { id }),
  /** `secret: null` keeps the stored password. */
  savePassword: (item: Password & { secret: string | null }) => invoke<void>('password_save', { item }),
  removePassword: (id: string) => invoke<void>('password_remove', { id }),
  /** While a shortcut is being chosen, pressing one that exists reports it instead of running it. */
  recordShortcut: (on: boolean) => invoke<void>('shortcut_record', { on }),
  shotInfo: () => invoke<{ folder: string; refused: string[]; rival: string | null; powertoys: boolean }>('shot_info'),
  shotTake: () => invoke<void>('shot_take'),
  shotScene: () => invoke<ShotScene>('shot_scene'),
  shotPixels: () => invoke<ArrayBuffer>('shot_pixels'),
  shotReady: () => invoke<void>('shot_ready'),
  shotClose: () => invoke<void>('shot_close'),
  shotCopyText: (text: string) => invoke<void>('shot_copy_text', { text }),
  shotFinish: (action: ShotAction, width: number, height: number, pixels: Uint8ClampedArray) =>
    invoke<void>('shot_finish', new Uint8Array(pixels.buffer), { headers: { action, width: String(width), height: String(height) } }),
  history: () => invoke<Entry[]>('history_list'),
  undo: (id: string) => invoke<{ failed: string[] }>('history_undo', { id }),
  clearHistory: () => invoke<void>('history_clear'),
  restorePoint: () => invoke<void>('restore_point'),
  checkSelf: () => invoke<{ version: string; notes: string } | null>('self_update_check'),
  installSelf: () => invoke<void>('self_update_install'),
};
