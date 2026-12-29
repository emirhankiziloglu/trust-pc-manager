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
export type CatalogApp = { id: string; name: string; group: string };
export type ControlPanel = 'network' | 'sound' | 'power' | 'mouse' | 'programs' | 'system' | 'time' | 'printers' | 'all';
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
export type Preset = 'balanced' | 'competitive' | 'maximum' | 'open_world' | 'streaming' | 'battery_saver' | 'custom';
export type GameRef = { id: string; name: string };
export type ProfileState = { profile: Profile; since: number; automatic: boolean; preset: Preset; game: GameRef | null; notes: string[] };
export type Game = { id: string; name: string; source: 'steam' | 'epic' | 'gog' | 'ea' | 'ubisoft' | 'battle_net' | 'riot' | 'xbox' | 'manual'; dir: string; exe: string | null };
export type ScreenMode = { width: number; height: number; hz: number };
export type Wish = { screen: string | null; make_main: boolean; mode: ScreenMode | null; hdr: boolean | null; sound: string | null };
export type GameSettings = { off: boolean; preset: Preset | null; wish: Wish };
export type Screen = { id: string; name: string; primary: boolean; mode: ScreenMode; modes: ScreenMode[]; hdr: boolean | null };
export type SoundDevice = { id: string; name: string; current: boolean };
export type Step = { kind: string; name: string; before: string; after: string };
export type Access = 'ready' | 'sign_in_again' | 'needs_permission';
export type BoosterStatus = { access: Access; unfinished: number; two_kinds_of_cores: boolean };
export type Reading = {
  cpu: number | null; cpu_core: number | null; cpu_mhz: number | null; cpu_held_back: boolean | null; mem_used: number; mem_total: number;
  gpu: number | null; gpu_name: string; gpu_temp: number | null; gpu_mhz: number | null; gpu_power: number | null; gpu_limit: 'heat' | 'power' | null;
  vram_used: number | null; vram_total: number; vram_game: number | null;
};
export type Live = {
  games: (GameRef & { since: number })[]; counting: 'off' | 'on' | 'helper';
  now: { fps: number | null; low1: number | null; times: number[]; kernel: boolean };
  reading: Reading | null; others_cpu: number | null; quiet: number; paused: number;
  net_game: [number, number] | null; net_others: [number, number] | null;
  bench: { id: string; run: number; runs: number; boosted: boolean; waiting: boolean; settling: boolean; left: number } | null;
  bench_error: string | null;
};
export type Why = 'windows' | 'anti_cheat' | 'launcher' | 'voice_or_stream' | 'sound' | 'game' | 'in_front' | 'keep_list';
export type Background = { name: string; path: string; cpu: number; memory: number; processes: number; protected: Why | null; quiet: boolean; paused: boolean };
export type Stats = {
  frames: number; seconds: number; avg_fps: number; low1: number | null; low01: number | null; p95_ms: number; p99_ms: number; worst_ms: number;
  stutters: number; stutter_time: number;
};
export type Session = {
  id: string; game: GameRef; start: number; preset: Preset | null; method: 'direct3d' | 'kernel' | 'imported'; stats: Stats; displayed: Stats | null;
  around: { cpu: number | null; cpu_core: number | null; gpu: number | null; gpu_temp: number | null; mem: number | null; vram: number | null; others_cpu: number | null };
  refresh: number | null; bench: { id: string; boosted: boolean } | null; incomplete: boolean;
};
export type Point = { at: number; fps: number | null; worst_ms: number | null; cpu: number | null; gpu: number | null; gpu_temp: number | null; vram: number | null };
export type Verdict = 'better' | 'worse' | 'no_difference' | 'too_few_runs';
export type Difference = { metric: 'avg_fps' | 'low1' | 'low01' | 'p99_ms'; before: number; after: number; change: number; spread: number; verdict: Verdict };
export type Bench = { id: string; game: GameRef; start: number; runs: number; verdict: Verdict; capped: boolean; differences: Difference[]; sessions: Session[] };
export type Overview = { sessions: Session[]; benches: Bench[]; slower: Record<string, number> };
export type Advice = { id: string; value: number; game: string | null; screen: string | null };
export type Opened = { session: Session; points: Point[]; limiter: 'gpu' | 'cpu' | 'cap' | 'unclear'; advice: Advice[] };
export type Link = { sent: number; lost: number; ping: number | null; jitter: number | null; worst: number | null };
export type Restored = { restored: number; changed_since: string[]; failed: [string, string][] };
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
  gaming: {
    best_power: boolean; save_power: boolean; game_mode: boolean; no_recording: boolean; mute_notifications: boolean; max_refresh: boolean; background: boolean;
    quiet: { priority: boolean; eco: boolean; memory: boolean; disk: boolean; cores: boolean }; close: string[]; suspend: string[];
  };
  booster: {
    preset: Preset; games: Record<string, GameSettings>; manual: { name: string; exe: string }[]; keep: string[]; always: string[];
    measure: boolean; overlay: boolean; ping_host: string;
  };
  tray: boolean; start_with_windows: boolean; autostart_offered: boolean; check_updates: boolean;
  screenshots: { enabled: boolean; shortcut: Shortcut; text_enabled: boolean; text_shortcut: Shortcut; folder: string | null; save_copies: boolean };
  colors: {
    enabled: boolean; shortcut: Shortcut; open_editor: boolean; left: ColorClick; middle: ColorClick; right: ColorClick;
    format: string; show_name: boolean; change_cursor: boolean; editor_on_top: boolean; formats: ColorFormat[];
  };
};
/** `vk` is the Windows key code, the same number as `keyCode` in the browser. */
export type Shortcut = { ctrl: boolean; alt: boolean; shift: boolean; win: boolean; vk: number };
export type Password = { id: string; name: string; username: string; shortcut: Shortcut; with_username: boolean; enter: boolean };
export type Area = { x: number; y: number; width: number; height: number };
export type ShotScene = { width: number; height: number; windows: Area[]; turkish: boolean; read: boolean };
export type ShotAction = 'copy' | 'save' | 'text';
export type ColorClick = 'edit' | 'copy' | 'close';
export type ColorFormat = { name: string; template: string; shown: boolean };
/** Colours are written `#rrggbb`. */
export type ColorScene = { history: string[]; formats: ColorFormat[]; turkish: boolean; theme: Settings['theme'] };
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
  uninstall: (id: string) => invoke<{ removed: boolean; leftovers: Leftover[]; untouched: string | null }>('app_uninstall', { id }),
  removeLeftovers: (paths: string[]) => invoke<CleanReport>('leftovers_remove', { paths }),
  analyze: (root: string) => invoke<DiskReport>('disk_analyze', { root }),
  diskView: (path: string) => invoke<View>('disk_view', { path }),
  recycleLarge: (paths: string[]) => invoke<CleanReport>('disk_recycle', { paths }),
  findDupes: (roots: string[], minSize: number) => invoke<Group[]>('dupes_find', { roots, minSize }),
  removeDupes: (paths: string[]) => invoke<CleanReport>('dupes_remove', { paths }),
  devScan: (root: string) => invoke<Artifact[]>('dev_scan', { root }),
  devRemove: (paths: string[]) => invoke<CleanReport>('dev_remove', { paths }),
  reveal: (path: string) => invoke<void>('reveal', { path }),
  openPage: (page: 'security' | 'windows_update' | 'storage' | 'recycle_bin' | 'keyboard' | 'game_mode' | 'display' | 'project' | 'trustdpi') => invoke<void>('open_page', { page }),
  tweaks: () => invoke<Tweak[]>('tweaks_list'),
  preferences: () => invoke<Tweak[]>('preferences_list'),
  openPanel: (panel: ControlPanel) => invoke<void>('open_panel', { panel }),
  applyTweaks: (ids: string[]) => invoke<[string, ApiError][]>('tweaks_apply', { ids }),
  revertTweak: (id: string) => invoke<void>('tweak_revert', { id }),
  profile: () => invoke<ProfileState | null>('profile_get'),
  setProfile: (profile: Profile) => invoke<ProfileState | null>('profile_set', { profile }),
  live: () => invoke<Live>('booster_live'),
  boosterStatus: () => invoke<BoosterStatus>('booster_status'),
  games: () => invoke<Game[]>('booster_games'),
  gamePictures: () => invoke<Record<string, string>>('booster_pictures'),
  backgroundPrograms: () => invoke<Background[]>('booster_programs'),
  fileIcons: (paths: string[]) => invoke<Record<string, string>>('file_icons', { paths }),
  boostPlan: (preset: Preset | null, game: GameRef | null) => invoke<Step[]>('booster_plan', { preset, game }),
  startBoost: (game: GameRef | null) => invoke<ProfileState | null>('booster_start', { game }),
  restoreAll: () => invoke<Restored>('booster_restore'),
  allowCounting: (on: boolean) => invoke<Access>('booster_allow', { on }),
  countWithHelper: (on: boolean) => invoke<void>('booster_helper', { on }),
  startBench: (game: string, runs: number, seconds: number) => invoke<void>('bench_start', { game, runs, seconds }),
  stopBench: () => invoke<void>('bench_stop'),
  sessions: () => invoke<Overview>('sessions_list'),
  session: (id: string) => invoke<Opened>('session_get', { id }),
  removeSessions: (ids: string[]) => invoke<void>('sessions_remove', { ids }),
  exportSessions: (ids: string[], path: string) => invoke<void>('sessions_export', { ids, path }),
  importSession: (path: string) => invoke<Session>('session_import', { path }),
  advice: () => invoke<Advice[]>('booster_advice'),
  devices: () => invoke<{ screens: Screen[]; sounds: SoundDevice[] }>('booster_devices'),
  ping: () => invoke<{ host: string; link: Link; router: Link | null }>('ping_run'),
  repair: (tool: Tool) => invoke<RepairReport>('repair_run', { tool }),
  updates: () => invoke<Update[]>('updates_list'),
  updateApp: (id: string, name: string) => invoke<void>('update_app', { id, name }),
  catalog: () => invoke<CatalogApp[]>('catalog_list'),
  /** Ids winget finds on this PC. */
  catalogInstalled: () => invoke<string[]>('catalog_installed'),
  installApp: (id: string) => invoke<void>('catalog_install', { id }),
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
  colorInfo: () => invoke<{ refused: boolean; powertoys: boolean }>('colors_info'),
  colorPick: () => invoke<void>('colors_pick'),
  colorOpen: () => invoke<void>('colors_open'),
  colorScene: () => invoke<ColorScene>('colors_scene'),
  colorWrite: (color: string, templates: string[]) => invoke<string[]>('colors_write', { color, templates }),
  colorAdd: (color: string) => invoke<string[]>('colors_add', { color }),
  colorRemove: (colors: string[]) => invoke<string[]>('colors_remove', { colors }),
  colorExport: (colors: string[], byFormat: boolean, path: string) => invoke<void>('colors_export', { colors, byFormat, path }),
  colorClose: () => invoke<void>('colors_close'),
  colorSettings: () => invoke<void>('colors_settings'),
  shotFinish: (action: ShotAction, width: number, height: number, pixels: Uint8ClampedArray) =>
    invoke<void>('shot_finish', new Uint8Array(pixels.buffer), { headers: { action, width: String(width), height: String(height) } }),
  history: () => invoke<Entry[]>('history_list'),
  undo: (id: string) => invoke<{ failed: string[] }>('history_undo', { id }),
  clearHistory: () => invoke<void>('history_clear'),
  restorePoint: () => invoke<void>('restore_point'),
  checkSelf: () => invoke<{ version: string; notes: string } | null>('self_update_check'),
  installSelf: () => invoke<void>('self_update_install'),
};
