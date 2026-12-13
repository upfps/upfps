import { useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  applyRgb,
  getDevices,
  LOW_BATTERY,
  rescanDevices,
  revertMouse,
  revertRgb,
  scanRgb,
  setAsusService,
  type AsusAction,
  setMouse,
  type Device,
  type DevicesStatus,
  plural,
  type RgbDevice,
  type RgbEffect,
  type VendorApp,
} from "../api";
import { usePoll, useRgb } from "../hooks/useLive";
import { TELEGRAM_BOT_URL } from "../config";
import { t, tk } from "../i18n";

// Насыщенные цвета: бледные тона светодиоды показывают почти белыми.
const SWATCHES = [
  { color: "#FF0000", label: tk("Красный") },
  { color: "#FF6000", label: tk("Оранжевый") },
  { color: "#FFD000", label: tk("Жёлтый") },
  { color: "#B8F34A", label: tk("Лаймовый") },
  { color: "#00C8FF", label: tk("Голубой") },
  { color: "#0030FF", label: tk("Синий") },
  { color: "#9000FF", label: tk("Фиолетовый") },
  { color: "#FFFFFF", label: tk("Белый") },
];
const DEFAULT_COLOR = SWATCHES[0].color;
const EFFECT_LABEL: Record<RgbEffect, string> = {
  static: tk("Статичный"),
  breathing: tk("Дыхание"),
  rainbow: tk("Радуга"),
  off: tk("Выключена"),
};
const DPI_PRESETS = [400, 800, 1600, 3200];

const KIND_TITLE: Record<string, string> = {
  mouse: tk("Мышь"),
  keyboard: tk("Клавиатура"),
  headset: tk("Наушники"),
  gamepad: tk("Геймпад"),
  motherboard: tk("Материнская плата"),
  gpu: tk("Видеокарта"),
  ram: tk("Память"),
  cooler: tk("Охлаждение"),
  ledstrip: tk("Подсветка"),
  mousemat: tk("Коврик"),
  case: tk("Корпус"),
  speaker: tk("Колонки"),
  microphone: tk("Микрофон"),
};

const ALL_KEY = "upfps.rgb.all";

type Card = { key: string; dev?: Device; rgb?: RgbDevice };

/** Устройство с зарядом и его подсветка (если OpenRGB нашёл то же устройство) — одной карточкой. */
function cardsOf(devs: Device[], rgb: RgbDevice[]): Card[] {
  const used = new Set<string>();
  const cards: Card[] = devs.map((d) => {
    const r = rgb.find((x) => !used.has(x.key) && x.short.toLowerCase() === d.name.toLowerCase());
    if (r) used.add(r.key);
    return { key: d.id, dev: d, rgb: r };
  });
  for (const r of rgb) if (!used.has(r.key)) cards.push({ key: r.key, rgb: r });
  return cards;
}

function appHint(a: VendorApp): string {
  if (a.affects.includes("logitech"))
    return t("управляет мышами Logitech и их подсветкой. Пока он работает, DPI здесь не меняем — он вернёт свои. Закрыть: значок в трее → Quit.");
  const parts: string[] = [];
  if (a.affects.includes("lighting"))
    parts.push(t("тоже управляет подсветкой и может вернуть свои цвета — чтобы цвета отсюда держались, выключи в ней подсветку или закрой её"));
  if (a.affects.includes("headset")) parts.push(t("может занимать наушники — если их заряд не виден, закрой её"));
  return parts.join("; ") + ".";
}

function MouseControls({
  d,
  ghub,
  busy,
  onSet,
  onRevert,
}: {
  d: Device;
  ghub: boolean;
  busy: boolean;
  onSet: (dpi: number | null, rateMs: number | null) => void;
  onRevert: () => void;
}) {
  const m = d.mouse!;
  const [custom, setCustom] = useState("");
  const locked = ghub || d.asleep || busy;
  const dpi = m.dpi;
  const presets = dpi ? DPI_PRESETS.filter((v) => v >= dpi.min && v <= dpi.max) : [];
  const want = Number(custom);
  const valid = !!dpi && Number.isInteger(want) && want >= dpi.min && want <= dpi.max;
  const submit = () => {
    if (!valid) return;
    onSet(want, null);
    setCustom("");
  };
  const rates = [...m.ratesMs].sort((a, b) => b - a);

  return (
    <>
      {dpi && (
        <div className="dev-field">
          <span className="dev-label">
            {t("Чувствительность (DPI)")}
            {!presets.includes(dpi.current) && <span className="mono"> · {t("сейчас {dpi}", { dpi: dpi.current })}</span>}
          </span>
          <div className="opt-grid" style={{ gridTemplateColumns: `repeat(${presets.length}, minmax(0, 1fr))` }}>
            {presets.map((v) => (
              <button key={v} className={`opt mono${dpi.current === v ? " on" : ""}`} disabled={locked} onClick={() => onSet(v, null)}>
                {v}
              </button>
            ))}
          </div>
          <div className="dev-inline">
            <input
              className="input mono"
              style={{ width: 96, height: 36 }}
              inputMode="numeric"
              placeholder={t("Своё")}
              value={custom}
              disabled={locked}
              onChange={(e) => setCustom(e.target.value.replace(/\D/g, ""))}
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
            <button className="btn ghost" disabled={locked || !valid} onClick={submit}>
              {t("Поставить")}
            </button>
            <span className="small dim">
              {dpi.min}–{dpi.max}
              {dpi.step ? `, ${t("шаг {n}", { n: dpi.step })}` : ""}
            </span>
          </div>
        </div>
      )}
      {m.rateMs !== null && rates.length > 1 && (
        <div className="dev-field">
          <span className="dev-label">{t("Частота опроса")}</span>
          <div className="opt-grid" style={{ gridTemplateColumns: `repeat(${rates.length}, minmax(0, 1fr))` }}>
            {rates.map((ms) => (
              <button key={ms} className={`opt mono${m.rateMs === ms ? " on" : ""}`} disabled={locked} onClick={() => onSet(null, ms)}>
                {t("{hz} Гц", { hz: Math.round(1000 / ms) })}
              </button>
            ))}
          </div>
        </div>
      )}
      {ghub && (
        <span className="small warn">
          {t("Сейчас мышью управляет Logitech G HUB — DPI и частоту меняй в нём или закрой его (значок в трее → Quit).")}
        </span>
      )}
      {m.changed && (
        <div className="dev-inline">
          <button className="btn ghost" disabled={locked} onClick={onRevert}>
            {t("Вернуть как было")}
          </button>
          <span className="small dim">{t("UpFPS ставит эти настройки при каждом подключении мыши.")}</span>
        </div>
      )}
    </>
  );
}

function Lighting({ r, busy, onApply }: { r: RgbDevice; busy: boolean; onApply: (effect: RgbEffect, color: string) => void }) {
  const effect = r.choice?.effect ?? null;
  const color = r.choice && r.choice.effect !== "off" ? r.choice.color : null;
  const canColor = r.effects.includes("static") || r.effects.includes("breathing");
  const pick = (c: string) => onApply(effect === "breathing" ? "breathing" : r.effects.includes("static") ? "static" : "breathing", c);
  const modes = (["static", "breathing", "rainbow", "off"] as RgbEffect[]).filter((e) => r.effects.includes(e));

  // Свой цвет: окно выбора шлёт значения непрерывно — ставим, когда остановились.
  const timer = useRef<number | undefined>(undefined);
  const [custom, setCustom] = useState<string | null>(null);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const onCustom = (c: string) => {
    setCustom(c);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      pick(c);
      setCustom(null);
    }, 450);
  };
  const isPreset = (c: string | null) => !!c && SWATCHES.some((s) => s.color.toLowerCase() === c.toLowerCase());
  const colorful = effect === "static" || effect === "breathing";

  return (
    <div className="dev-field">
      <span className="dev-label">{t("Подсветка")}</span>
      <div className="swatches">
        {canColor &&
          SWATCHES.map((s) => (
            <button
              key={s.color}
              aria-label={t(s.label)}
              title={t(s.label)}
              className={`swatch${colorful && color?.toLowerCase() === s.color.toLowerCase() ? " on" : ""}`}
              style={{ background: s.color }}
              disabled={busy}
              onClick={() => pick(s.color)}
            />
          ))}
        {canColor && (
          <label
            className={`swatch custom${colorful && color && !isPreset(color) ? " on" : ""}`}
            title={t("Свой цвет")}
            style={colorful && color && !isPreset(color) ? { background: custom ?? color } : custom ? { background: custom } : undefined}
          >
            <input type="color" value={custom ?? color ?? DEFAULT_COLOR} disabled={busy} onChange={(e) => onCustom(e.target.value)} />
          </label>
        )}
        {r.effects.includes("off") && (
          <button
            aria-label={t("Выключить подсветку")}
            title={t("Выключить")}
            className={`swatch off${effect === "off" ? " on" : ""}`}
            disabled={busy}
            onClick={() => onApply("off", color ?? DEFAULT_COLOR)}
          />
        )}
      </div>
      {modes.length > 2 && (
        <div className="opt-grid two">
          {modes.map((e) => (
            <button key={e} className={`opt${effect === e ? " on" : ""}`} disabled={busy} onClick={() => onApply(e, color ?? DEFAULT_COLOR)}>
              {t(EFFECT_LABEL[e])}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function Devices() {
  const [s, setS] = usePoll<DevicesStatus>(getDevices, 4000);
  const rgb = useRgb();
  const [rgbView, setRgbView] = useState(rgb);
  useEffect(() => setRgbView(rgb), [rgb]);
  const [busy, setBusy] = useState(false);
  const [rgbBusy, setRgbBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [all, setAll] = useState(() => localStorage.getItem(ALL_KEY) === "1");

  const r = rgbView;
  const scanning = r?.phase === "scanning";

  // Подсветку уже искали раньше — ищем сами, как только открыли раздел.
  const autoScan = useRef(false);
  useEffect(() => {
    if (!r || autoScan.current) return;
    if (r.scanned && r.available && r.phase === "idle" && r.devices.length === 0) {
      autoScan.current = true;
      scanRgb().then(setRgbView).catch(() => {});
    }
  }, [r]);

  const runMouse = async (p: () => Promise<DevicesStatus>) => {
    setBusy(true);
    setError(null);
    try {
      setS(await p());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const runRgb = async (p: () => ReturnType<typeof scanRgb>) => {
    setRgbBusy(true);
    try {
      setRgbView(await p());
    } catch (e) {
      setError(String(e));
    } finally {
      setRgbBusy(false);
    }
  };

  const apply = (key: string, effect: RgbEffect, color: string) => runRgb(() => applyRgb(all ? [] : [key], effect, color));

  const rescan = () => {
    runMouse(rescanDevices);
    if (r?.available && (r.scanned || r.devices.length > 0)) runRgb(scanRgb);
  };

  const devs = s?.devices ?? [];
  const cards = cardsOf(devs, r?.devices ?? []);
  const ghub = !!s?.apps.some((a) => a.affects.includes("logitech"));
  const rgbCount = r?.devices.length ?? 0;

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Устройства")}</h1>
          <p className="sub">
            {s?.scanned
              ? t("Найдено {n} {devices}", { n: cards.length, devices: plural(cards.length, "устройство", "устройства", "устройств") })
              : t("Ищу устройства…")}{" "}
            · {t("заряд, подсветка и режимы без фирменных программ")}
          </p>
        </div>
        <div className="dev-inline" style={{ gap: 16 }}>
          {rgbCount > 1 && (
            <label className="check">
              <input
                type="checkbox"
                checked={all}
                onChange={(e) => {
                  setAll(e.target.checked);
                  localStorage.setItem(ALL_KEY, e.target.checked ? "1" : "0");
                }}
              />
              {t("Одна подсветка на все устройства")}
            </label>
          )}
          <button className="btn ghost" disabled={busy || scanning} onClick={rescan}>
            {t("Найти снова")}
          </button>
        </div>
      </div>

      {error && (
        <div className="banner warn">
          <span style={{ flex: 1 }}>{error}</span>
          <button className="link" onClick={() => setError(null)}>
            {t("Скрыть")}
          </button>
        </div>
      )}
      {r?.error && !scanning && <div className="banner warn">{t("Подсветка: {error}", { error: r.error })}</div>}

      {!s ? (
        <span className="skeleton" />
      ) : (
        <div className="dev-grid">
          {cards.map((c) => {
            const d = c.dev;
            const kind = d?.kind ?? c.rgb?.kind ?? "other";
            const sub = d
              ? `${d.name}${d.source === "bluetooth" ? " · Bluetooth" : ""}`
              : c.rgb!.name.toLowerCase().includes(c.rgb!.vendor.toLowerCase())
                ? c.rgb!.name
                : `${c.rgb!.vendor} ${c.rgb!.name}`;
            const low = d?.battery != null && d.battery <= LOW_BATTERY;
            return (
              <section key={c.key} className="card dev-card">
                <div className="dev-head">
                  <div className="dev-name">
                    <b>{KIND_TITLE[kind] ? t(KIND_TITLE[kind]) : t("Устройство")}</b>
                    <span>{sub}</span>
                  </div>
                  {d?.battery != null && <span className={`dev-pct${low ? " warn" : ""}`}>{d.battery}%</span>}
                </div>
                {d?.battery != null && (
                  <div className={`bar thin${low ? " warn" : ""}`}>
                    <div style={{ width: `${d.battery}%` }} />
                  </div>
                )}
                {d?.asleep && (
                  <span className="small dim">{t("Не на связи — заряд на момент последней связи. Пошевели мышь, чтобы обновить.")}</span>
                )}
                {d?.charging && <span className="small ok">{t("Заряжается")}</span>}
                {low && !d?.charging && <span className="small warn">{t("Пора зарядить")}</span>}
                {d && d.battery === null && d.source === "headset" && (
                  <span className="small dim">{t("Заряд наушники сейчас не сообщают.")}</span>
                )}
                {d?.source === "bluetooth" && <span className="small dim">{t("Заряд — по данным Windows.")}</span>}
                {d?.mouse && (
                  <MouseControls
                    d={d}
                    ghub={ghub}
                    busy={busy}
                    onSet={(dpi, rate) => runMouse(() => setMouse(d.id, dpi, rate))}
                    onRevert={() => runMouse(() => revertMouse(d.id))}
                  />
                )}
                {c.rgb && (
                  <Lighting
                    r={c.rgb}
                    busy={rgbBusy || scanning || (c.rgb.vendor.toUpperCase() === "ASUS" && !!r?.asus?.running)}
                    onApply={(e, col) => apply(c.rgb!.key, e, col)}
                  />
                )}
                {c.rgb?.vendor.toUpperCase() === "ASUS" && r?.asus && (
                  <AsusServiceNote
                    running={r.asus.running}
                    disabled={r.asus.disabled}
                    offByUs={r.asus.offByUs}
                    busy={rgbBusy}
                    onSet={(a) => runRgb(() => setAsusService(a))}
                  />
                )}
              </section>
            );
          })}

          {r && (r.devices.length === 0 || scanning) && (
            <section className="card dev-card">
              <div className="dev-name">
                <b>{t("Подсветка")}</b>
                <span>{t("Плата, клавиатура, мышь, видеокарта, ленты")}</span>
              </div>
              {!r.available ? (
                <span className="small warn">{t("Не найден OpenRGB рядом с программой — переустанови UpFPS.")}</span>
              ) : scanning ? (
                <>
                  <span className="small">{t("Ищу подсветку… OpenRGB опрашивает устройства, это несколько секунд.")}</span>
                  <span className="skeleton" />
                </>
              ) : r.phase === "ready" ? (
                <>
                  <span className="small">
                    {t("Подсветку не нашли. Если она есть, закрой фирменную программу (Armoury Crate, iCUE, Synapse…) и поищи снова.")}
                  </span>
                  <button className="btn self-start" disabled={rgbBusy} onClick={() => runRgb(scanRgb)}>
                    {t("Искать снова")}
                  </button>
                </>
              ) : (
                <>
                  <span className="small">
                    {t("Цвета и режимы подсветки без фирменных программ — через OpenRGB, он входит в UpFPS. Поиск занимает несколько секунд.")}
                  </span>
                  <button className="btn self-start" disabled={rgbBusy} onClick={() => runRgb(scanRgb)}>
                    {t("Найти подсветку")}
                  </button>
                </>
              )}
            </section>
          )}
        </div>
      )}

      {r && rgbCount > 0 && (
        <section className="card sm">
          <span className="dev-title">{t("Как работает подсветка")}</span>
          <span className="small">
            {t("Цвета не записываются в память устройств: UpFPS ставит их сама при запуске. Без UpFPS после перезагрузки ПК вернётся прежняя подсветка. На светодиодах цвета выглядят чуть иначе, чем на экране, — чистые цвета передаются точнее бледных.")}
          </span>
          <span className="small dim">
            {t("Подсветку оперативной памяти UpFPS не трогает намеренно: у памяти DDR5 известны случаи порчи служебного чипа, когда к ней обращаются две программы сразу (например, OpenRGB и Armoury Crate). Её оставляем фирменной программе.")}
          </span>
          {r.changed && (
            <div className="dev-inline">
              <button className="btn ghost" disabled={rgbBusy} onClick={() => runRgb(revertRgb)}>
                {t("Вернуть подсветку как было")}
              </button>
              <span className="small dim">{t("UpFPS перестанет её задавать; прежняя вернётся после перезагрузки ПК.")}</span>
            </div>
          )}
        </section>
      )}

      {s && s.apps.length > 0 && (
        <section className="card sm">
          <span className="dev-title">{t("Фирменные программы")}</span>
          {s.apps.map((a) => (
            <span key={a.name} className="small">
              <b>{a.name}</b> — {appHint(a)}
            </span>
          ))}
        </section>
      )}

      <section className="card sm">
        <span className="dev-title">{t("Не видишь своё устройство?")}</span>
        <span className="small">
          {t("Закрой G Hub, Synapse, iCUE и другие фирменные программы — они занимают устройство. Если не помогло, отправь модель, добавим поддержку.")}
        </span>
        <button className="btn self-start" onClick={() => openUrl(TELEGRAM_BOT_URL)}>
          {t("Отправить модель")}
        </button>
      </section>
    </main>
  );
}

/** Служба Armoury Crate держит подсветку платы ASUS и сразу возвращает свои цвета. */
function AsusServiceNote(p: {
  running: boolean;
  disabled: boolean;
  offByUs: boolean;
  busy: boolean;
  onSet: (action: AsusAction) => void;
}) {
  if (p.running) {
    return (
      <div className="dev-field">
        <span className="small warn">
          {t("Сейчас подсветкой платы и подключённых к ней вентиляторов управляет Armoury Crate (служба ASUS AURA SYNC) — она сразу возвращает свой эффект. Чтобы цвет задавал UpFPS, отключи её.")}
        </span>
        <span className="small dim">
          {t("Тогда Armoury Crate перестанет управлять всей подсветкой: память и видеокарта замрут в последнем кадре эффекта. Они оживут после перезагрузки ПК (если служба в автозапуске) или когда в Armoury Crate → Aura Sync заново выбрать эффект.")}
        </span>
        <div className="dev-inline">
          <button className="btn" disabled={p.busy} onClick={() => p.onSet("stop")}>
            {t("Отключить до перезагрузки")}
          </button>
          <button className="btn ghost" disabled={p.busy} onClick={() => p.onSet("disable")}>
            {t("Убрать из автозапуска")}
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className="dev-field">
      <span className="small dim">
        {p.disabled
          ? p.offByUs
            ? t("Служба подсветки ASUS убрана из автозапуска из UpFPS — подсветкой платы управляет UpFPS.")
            : t("Служба подсветки ASUS отключена — подсветкой платы управляет UpFPS.")
          : t("Служба подсветки ASUS остановлена до перезагрузки — подсветкой платы управляет UpFPS.")}
      </span>
      <span className="small dim">
        {t("Память и видеокарта стоят в последнем кадре. После включения службы они оживут после перезагрузки или когда в Armoury Crate → Aura Sync заново выбрать эффект.")}
      </span>
      <button className="btn ghost self-start" disabled={p.busy} onClick={() => p.onSet("restore")}>
        {p.offByUs ? t("Вернуть как было") : t("Включить службу обратно")}
      </button>
    </div>
  );
}
