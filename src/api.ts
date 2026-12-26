import { locale, plural, t, tk } from "./i18n";
// Обёртки над командами Rust (src-tauri/src/commands). Имена полей — camelCase.
import { invoke } from "@tauri-apps/api/core";

export type Snapshot = {
  /** Загрузка процессора, % (0–100). */
  cpuLoad: number;
  /** °C; null — нет драйвера датчиков (PawnIO). */
  cpuTemp: number | null;
  ramUsedBytes: number;
  ramTotalBytes: number;
  gpuName: string | null;
  /** °C; null — драйвер видеокарты температуру не сообщает. */
  gpuTemp: number | null;
  gpuLoad: number | null;
};

/** «NVIDIA GeForce RTX 4070 SUPER» → «RTX 4070 SUPER». */
export function shortGpu(name: string | null): string {
  if (!name) return "";
  return name.replace(/^(NVIDIA|AMD|Intel\(R\)|Intel)\s+/i, "").replace(/^GeForce\s+/i, "").replace(/^Radeon\s+/i, "Radeon ");
}

export function getSnapshot(): Promise<Snapshot> {
  return invoke<Snapshot>("system_snapshot");
}

/** Драйвер датчиков PawnIO — температура процессора. */
export type SensorsStatus = {
  cpu: string | null;
  /** Процессор, температуру которого умеем читать (AMD Ryzen, Intel). */
  supported: boolean;
  installed: boolean;
  installedByUs: boolean;
  version: string | null;
  working: boolean;
  temp: number | null;
  admin: boolean;
  reboot: boolean;
  /** Установщик лежит рядом с программой. */
  available: boolean;
};

export const getSensors = () => invoke<SensorsStatus>("sensors_status");
export const installSensors = () => invoke<SensorsStatus>("sensors_install");
export const uninstallSensors = () => invoke<SensorsStatus>("sensors_uninstall");

// ---------- Процессы ----------

export type Category = "junk" | "browser" | "messenger" | "overlay" | "peripheral" | "launcher" | "other";

export type ProcessGroup = {
  /** Имя без .exe в нижнем регистре — по нему и закрываем. */
  key: string;
  /** Понятное название из свойств файла («Google Chrome»), а если его нет — имя файла. */
  name: string;
  /** Имя файла без .exe. */
  exe: string;
  count: number;
  ramBytes: number;
  /** Загрузка в % от всего процессора. */
  cpu: number;
  category: Category;
  /** 1 — отмечается в Stage 1, 2 — только в Stage 2, 0 — никогда сам. */
  stage: 0 | 1 | 2;
  hint: string;
  heavy: boolean;
  /** Служба Windows: игровой режим её не трогает. */
  service: boolean;
};

export type ProcessList = {
  groups: ProcessGroup[];
  isAdmin: boolean;
};

export type KillResult = {
  killed: number;
  failed: number;
  freedBytes: number;
  closedNames: string[];
  failedNames: string[];
  accessDenied: boolean;
};

export function listProcesses(): Promise<ProcessList> {
  return invoke<ProcessList>("list_processes");
}

export function killProcesses(keys: string[]): Promise<KillResult> {
  return invoke<KillResult>("kill_processes", { keys });
}

/** Подписи — ключи словаря: при выводе t(CATEGORY_TITLE[c]). */
export const CATEGORY_TITLE: Record<Category, string> = {
  junk: tk("Фон"),
  browser: tk("Браузер"),
  messenger: tk("Мессенджер"),
  overlay: tk("Оверлей/запись"),
  peripheral: tk("Периферия/обои"),
  launcher: tk("Лаунчер"),
  other: tk("Другое"),
};

/** Отмечается ли группа сама на выбранном уровне игрового режима. */
export function autoChecked(g: ProcessGroup, stage: 1 | 2): boolean {
  return g.stage !== 0 && g.stage <= stage;
}

// ---------- Игровой режим ----------

export type Stage = 1 | 2;
export type Trigger = { kind: "manual" } | { kind: "auto"; game: string };
export type TweakStatus = { id: "power" | "gameMode" | "gameDvr"; title: string; ok: boolean; detail: string };
export type GameEntry = { key: string; name: string; custom: boolean };
export type Outcome = { kind: "on" | "off"; at: number; lines: string[]; warnings: string[] };

export type GameSession = {
  startedAt: number;
  stage: Stage;
  trigger: Trigger;
  closedNames: string[];
  freedBytes: number;
  /** Что поменяли в настройках, по-человечески. */
  changes: string[];
};

export type GameModeStatus = {
  active: boolean;
  busy: boolean;
  /** Уровень для следующего включения. */
  stage: Stage;
  autoEnable: boolean;
  relaunch: boolean;
  session: GameSession | null;
  games: GameEntry[];
  /** Сколько игр из стандартного списка убрано. */
  removedDefaults: number;
  runningGame: string | null;
  tweaks: TweakStatus[];
  last: Outcome | null;
  isAdmin: boolean;
};

export type GameModePatch = Partial<{ stage: Stage; autoEnable: boolean; relaunch: boolean }>;

export const getGameMode = () => invoke<GameModeStatus>("game_mode_status");
export const setGameMode = (enabled: boolean) => invoke<GameModeStatus>("game_mode_set", { enabled });
export const configureGameMode = (patch: GameModePatch) => invoke<GameModeStatus>("game_mode_configure", { patch });
export const addGame = (path: string) => invoke<GameModeStatus>("game_add", { path });
export const removeGame = (key: string) => invoke<GameModeStatus>("game_remove", { key });
export const resetGames = () => invoke<GameModeStatus>("games_reset");

export type DeviceKind = "mouse" | "keyboard" | "headset" | "gamepad" | "other";
/** Чувствительность сенсора: шаг 0 — можно только значения из `list`. */
export type Dpi = { current: number; default: number; min: number; max: number; step: number; list: number[] };
export type MouseView = {
  dpi: Dpi | null;
  /** Частота опроса: интервал в мс (1 мс = 1000 Гц). */
  rateMs: number | null;
  ratesMs: number[];
  /** UpFPS поменяла DPI или частоту — есть что возвращать. */
  changed: boolean;
};
export type Device = {
  id: string;
  kind: DeviceKind;
  name: string;
  battery: number | null;
  charging: boolean;
  /** Не на связи (спит) — заряд последний известный. */
  asleep: boolean;
  source: "logitech" | "headset" | "bluetooth";
  mouse: MouseView | null;
};
/** Фирменная программа, которая тоже управляет устройствами. */
export type VendorApp = { name: string; affects: string[] };
export type DevicesStatus = { devices: Device[]; scanned: boolean; apps: VendorApp[] };
export const getDevices = () => invoke<DevicesStatus>("devices_status");
export const rescanDevices = () => invoke<DevicesStatus>("devices_rescan");
export const setMouse = (id: string, dpi: number | null, rateMs: number | null) =>
  invoke<DevicesStatus>("mouse_set", { id, dpi, rateMs });
export const revertMouse = (id: string) => invoke<DevicesStatus>("mouse_revert", { id });

export type RgbEffect = "static" | "breathing" | "rainbow" | "off";
export type RgbChoice = { effect: RgbEffect; color: string };
export type RgbDevice = {
  key: string;
  name: string;
  /** Имя как у устройств с зарядом («Logitech G305») — чтобы показать одной карточкой. */
  short: string;
  vendor: string;
  kind: string;
  effects: RgbEffect[];
  choice: RgbChoice | null;
};
export type RgbStatus = {
  phase: "idle" | "scanning" | "ready";
  devices: RgbDevice[];
  error: string | null;
  /** Подсветку уже искали раньше — дальше ищем сами. */
  scanned: boolean;
  available: boolean;
  /** UpFPS сейчас задаёт подсветку хотя бы одному устройству. */
  changed: boolean;
  /** Служба подсветки ASUS (Armoury Crate), если есть. */
  asus: { running: boolean; disabled: boolean; offByUs: boolean } | null;
};
export const getRgb = () => invoke<RgbStatus>("rgb_status");
export const scanRgb = () => invoke<RgbStatus>("rgb_scan");
export const applyRgb = (keys: string[], effect: RgbEffect, color: string) =>
  invoke<RgbStatus>("rgb_apply", { keys, effect, color });
export const revertRgb = () => invoke<RgbStatus>("rgb_revert");
export type AsusAction = "stop" | "disable" | "restore";
export const setAsusService = (action: AsusAction) => invoke<RgbStatus>("rgb_asus_service", { action });
/** С какого заряда пишем «Пора зарядить» и красим в жёлтый (как иконка в трее). */
export const LOW_BATTERY = 20;

export type RegionPing = { id: string; name: string; ms: number | null; loss: number };
export type PingStatus = { regions: RegionPing[]; best: RegionPing | null };
export const getPing = () => invoke<PingStatus>("ping_status");
/** Пояснение, до каких серверов пинг. Ключ словаря: при выводе t(PING_TARGET). */
export const PING_TARGET = tk("серверы Valve: CS2, Dota 2");

// ---------- замер FPS ----------

export type Benchmark = {
  at: number;
  gameKey: string;
  gameName: string;
  gameMode: boolean;
  seconds: number;
  frames: number;
  avgFps: number;
  low1Fps: number;
  api: string;
  /** Доля времени кадра, когда работала видеокарта (0–1). */
  gpuShare: number | null;
  /** Уровень настроек UpFPS в игре во время замера; null — свои настройки или замер старый. */
  preset: string | null;
};
export type FpsRun = {
  phase: "starting" | "waiting" | "recording" | "finishing";
  gameName: string;
  gameMode: boolean;
  done: number;
  total: number;
  fps: number | null;
};
export type FpsStatus = {
  run: FpsRun | null;
  results: Benchmark[];
  error: string | null;
  ready: boolean;
  isAdmin: boolean;
  game: { key: string; name: string } | null;
  gameMode: boolean;
};
export const getFps = () => invoke<FpsStatus>("fps_status");
export const startFps = (seconds: number) => invoke<FpsStatus>("fps_start", { seconds });
export const cancelFps = () => invoke<FpsStatus>("fps_cancel");
export const forgetFps = (at: number) => invoke<FpsStatus>("fps_forget", { at });
export type PcInfo = { gpu: string | null; cpu: string | null; width: number; height: number; hz: number };
export const getPc = () => invoke<PcInfo>("fps_pc");

// ---------- рейтинг игроков на upfps.com (только по кнопке «Отправить») ----------

export type LeaderboardEntry = {
  game: string;
  seconds: number;
  before: number;
  after: number;
  lowBefore: number;
  lowAfter: number;
  alias: string;
  review: string;
};
/** Тип графики для таблицы: igpu | laptop | desktop | none. */
export const leaderboardGpu = () => invoke<string>("leaderboard_gpu");
/** Ошибка — код: rate, content, alias, category, network:… */
export const leaderboardSubmit = (run: LeaderboardEntry, lang: string) => invoke<void>("leaderboard_submit", { run, lang });

/** Разница меньше этой (в %) — погрешность замера, а не эффект. */
export const FPS_NOISE = 3;

export const getAutostart = () => invoke<boolean>("get_autostart");
export const setAutostart = (enabled: boolean) => invoke<boolean>("set_autostart", { enabled });

// ---------- Форматирование ----------

const MB = 1024 ** 2;
const GB = 1024 ** 3;

export function fmtGb(bytes: number, digits = 1): string {
  return (bytes / GB).toLocaleString(locale(), {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

/** 340 МБ, 1,8 ГБ. */
export function fmtSize(bytes: number): string {
  if (bytes >= GB) return t("{n} ГБ", { n: fmtGb(bytes) });
  return t("{n} МБ", { n: Math.round(bytes / MB).toLocaleString(locale()) });
}

export function fmtPercent(value: number): string {
  if (value < 0.05) return "0%";
  return `${value.toLocaleString(locale(), { maximumFractionDigits: value < 10 ? 1 : 0 })}%`;
}

/** Склонение: plural(3, "программа", "программы", "программ") → «программы» (с переводом). */
export { plural };

/** «OneDrive, Teams и ещё 4». */
export function listNames(names: string[], max = 3): string {
  if (names.length <= max) return names.join(", ");
  return t("{names} и ещё {n}", { names: names.slice(0, max).join(", "), n: names.length - max });
}

// ---------- настройки игр: CS2 ----------

export type GpuTier = "weak" | "mid" | "strong" | "unknown";
export type Hardware = {
  gpu: { name: string; vendor: number; device: number; vramBytes: number; tier: GpuTier } | null;
  cpu: string | null;
  threads: number;
  display: { width: number; height: number; hz: number; maxHz: number } | null;
};
export type Impact = "high" | "medium" | "low";
export type GameSetting = {
  id: string;
  title: string;
  impact: Impact;
  note: string;
  current: string | null;
  currentRaw: string;
  presets: string[];
};
export type GamePreset = { id: "max" | "balanced" | "quality"; name: string; about: string };
export type Cs2Status = {
  found: boolean;
  path: string | null;
  running: boolean;
  hardware: Hardware;
  resolution: string | null;
  settings: GameSetting[];
  presets: GamePreset[];
  currentPreset: GamePreset["id"] | null;
  recommendation: { preset: GamePreset["id"]; reasons: string[] } | null;
  backup: { path: string; savedAt: number } | null;
  bench: Benchmark | null;
  benchFresh: boolean;
};
export const getCs2 = () => invoke<Cs2Status>("cs2_status");
export const applyCs2 = (preset: GamePreset["id"]) => invoke<Cs2Status>("cs2_apply", { preset });
export const revertCs2 = () => invoke<Cs2Status>("cs2_revert");

// ---------- настройки игр: Dota 2, Deadlock, Rust, War Thunder, GTA V Legacy ----------

export type GameView = {
  key: string;
  name: string;
  found: boolean;
  files: string[];
  running: boolean;
  /** Почему менять нельзя, хотя файл есть (другая версия формата). */
  problem: string | null;
  /** `presets[i] === null` — этот уровень настройку не трогает (значение не проверено). */
  settings: (Omit<GameSetting, "presets"> & { presets: (string | null)[] })[];
  presets: GamePreset[];
  currentPreset: GamePreset["id"] | null;
  recommendation: { preset: GamePreset["id"]; reasons: string[] } | null;
  backup: { files: string[]; savedAt: number } | null;
  bench: Benchmark | null;
  benchFresh: boolean;
  notes: string[];
  /** Только советы: файл не меняем, значения игрок выставляет в меню игры (Valorant). */
  adviseOnly: boolean;
};
export type GamesStatus = { hardware: Hardware; games: GameView[] };
export const getGames = () => invoke<GamesStatus>("games_status");
export const applyGame = (key: string, preset: GamePreset["id"]) => invoke<GamesStatus>("game_apply", { key, preset });
export const revertGame = (key: string) => invoke<GamesStatus>("game_revert", { key });

// ---------- Minecraft: память и видеокарта ----------

export type MemVerdict = "ok" | "low" | "high" | "auto";
export type McMemory = {
  launcher: string;
  currentMb: number | null;
  recommendedMb: number;
  totalMb: number;
  mods: number;
  verdict: MemVerdict;
  changed: boolean;
};
export type McGpu = { adapters: string[]; javas: number; set: number; changed: boolean };
/** Включено то, за что банят на серверах. kind: pack — ресурспак, mod — файл в mods, shader — шейдеры. */
export type McBanned = { what: string; kind: "pack" | "mod" | "shader"; name: string; build: string | null; path: string };
export type MinecraftStatus = {
  found: boolean;
  versions: string[];
  optifine: boolean;
  sodium: boolean;
  mods: number;
  tlauncher: boolean;
  tlauncherRunning: boolean;
  memory: McMemory | null;
  gpu: McGpu | null;
  banned: McBanned[];
};

export const getMinecraft = () => invoke<MinecraftStatus>("minecraft_status");
export const setMinecraftMemory = (mb: number) => invoke<MinecraftStatus>("minecraft_set_memory", { mb });
export const revertMinecraftMemory = () => invoke<MinecraftStatus>("minecraft_revert_memory");
export const setMinecraftGpu = () => invoke<MinecraftStatus>("minecraft_gpu_set");
export const revertMinecraftGpu = () => invoke<MinecraftStatus>("minecraft_gpu_revert");

// ---------- настройки Windows ----------

export type TweakOption = { id: string; label: string };
export type Tweak = {
  id: string;
  title: string;
  what: string;
  effect: string;
  options: TweakOption[];
  current: string | null;
  currentLabel: string;
  recommended: string | null;
  reason: string;
  ok: boolean;
  locked: string | null;
  original: string | null;
  rebootPending: boolean;
  reboot: boolean;
};
export type TweaksStatus = { items: Tweak[]; isAdmin: boolean; laptop: boolean; windowsBuild: number };
export const getTweaks = () => invoke<TweaksStatus>("tweaks_status");
export const setTweak = (id: string, option: string) => invoke<TweaksStatus>("tweak_set", { id, option });
export const revertTweak = (id: string) => invoke<TweaksStatus>("tweak_revert", { id });

// ---------- драйверы ----------

export type DriverLevel = "critical" | "recommended" | "ignore";
export type DriverAction =
  | { kind: "update"; id: string; title: string; size: number }
  | { kind: "site"; url: string; host: string }
  | { kind: "enable" }
  | { kind: "search" };
export type DriverItem = {
  id: string;
  name: string;
  kind: string;
  level: DriverLevel;
  text: string;
  driver: string | null;
  action: DriverAction | null;
  /** Где скачать, если в Windows Update драйвера нет. */
  links: { label: string; url: string; host: string }[];
  hidden: boolean;
};
/** Модель ПК и страница поддержки производителя. */
export type PcSupport = {
  what: string;
  maker: string;
  model: string;
  url: string | null;
  host: string | null;
  exact: boolean;
};
export type DriversStatus = {
  scanned: boolean;
  total: number;
  items: DriverItem[];
  ok: { name: string; kind: string; driver: string | null }[];
  okCount: number;
  wu: { searching: boolean; at: number | null; found: number; error: string | null };
  installing: string | null;
  message: string | null;
  messageOk: boolean;
  isAdmin: boolean;
  pc: PcSupport | null;
};
export const getDrivers = () => invoke<DriversStatus>("drivers_status");
export const scanDrivers = () => invoke<DriversStatus>("drivers_scan");
export const searchDrivers = () => invoke<DriversStatus>("drivers_search");
export const installDriver = (id: string, force: boolean) => invoke<DriversStatus>("drivers_install", { id, force });
export const enableDevice = (id: string) => invoke<DriversStatus>("drivers_enable", { id });
export const hideDriver = (id: string, hide: boolean) => invoke<DriversStatus>("drivers_hide", { id, hide });

// ---------- VPN ----------

/** proxy — «Только программы» (системный прокси), tun — «Весь компьютер». */
export type VpnMode = "proxy" | "tun";
export type VpnPhase = "off" | "connecting" | "on";
export type VpnCheck = { ok: boolean; ms: number; at: number; error: string | null };
export type VpnStatus = {
  linkSet: boolean;
  linkHint: string | null;
  servers: string[];
  /** Выбранный сервер; null — автовыбор (первый в подписке). */
  server: string | null;
  mode: VpnMode;
  gamesDirect: boolean;
  phase: VpnPhase;
  activeMode: VpnMode | null;
  activeServer: string | null;
  connectedAt: number;
  check: VpnCheck | null;
  error: string | null;
  fetching: boolean;
  fetchedAt: number;
  expire: number | null;
  deviceName: string;
  engineFound: boolean;
  isAdmin: boolean;
};
export const getVpn = () => invoke<VpnStatus>("vpn_status");
export const vpnSetLink = (link: string) => invoke<VpnStatus>("vpn_set_link", { link });
export const vpnRefresh = () => invoke<VpnStatus>("vpn_refresh");
export const vpnConfigure = (mode: VpnMode, gamesDirect: boolean, server: string | null) =>
  invoke<VpnStatus>("vpn_configure", { mode, gamesDirect, server });
export const vpnConnect = () => invoke<VpnStatus>("vpn_connect");
export const vpnDisconnect = () => invoke<VpnStatus>("vpn_disconnect");
export const vpnForget = () => invoke<VpnStatus>("vpn_forget");
export const vpnCheck = () => invoke<VpnStatus>("vpn_check");

// ---------- обновления ----------

export type UpdateInfo = { version: string; current: string; notes: string | null };
/** null — новой версии нет (или отладочная сборка). */
export const checkUpdate = () => invoke<UpdateInfo | null>("update_check");
/** Скачивает и запускает установщик; UpFPS при этом закрывается и открывается уже новой. */
export const installUpdate = () => invoke<void>("update_install");
