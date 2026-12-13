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
  type RgbDevice,
  type RgbEffect,
  type VendorApp,
} from "../api";
import { usePoll, useRgb } from "../hooks/useLive";
import { TELEGRAM_BOT_URL } from "../config";

// Насыщенные цвета: бледные тона светодиоды показывают почти белыми.
const SWATCHES = [
  { color: "#FF0000", label: "Красный" },
  { color: "#FF6000", label: "Оранжевый" },
  { color: "#FFD000", label: "Жёлтый" },
  { color: "#B8F34A", label: "Лаймовый" },
  { color: "#00C8FF", label: "Голубой" },
  { color: "#0030FF", label: "Синий" },
  { color: "#9000FF", label: "Фиолетовый" },
  { color: "#FFFFFF", label: "Белый" },
];
const DEFAULT_COLOR = SWATCHES[0].color;
const EFFECT_LABEL: Record<RgbEffect, string> = {
  static: "Статичный",
  breathing: "Дыхание",
  rainbow: "Радуга",
  off: "Выключена",
};
const DPI_PRESETS = [400, 800, 1600, 3200];

const KIND_TITLE: Record<string, string> = {
  mouse: "Мышь",
  keyboard: "Клавиатура",
  headset: "Наушники",
  gamepad: "Геймпад",
  motherboard: "Материнская плата",
  gpu: "Видеокарта",
  ram: "Память",
  cooler: "Охлаждение",
  ledstrip: "Подсветка",
  mousemat: "Коврик",
  case: "Корпус",
  speaker: "Колонки",
  microphone: "Микрофон",
};

const ALL_KEY = "upfps.rgb.all";

function plural(n: number): string {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return "устройство";
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return "устройства";
  return "устройств";
}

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
    return "управляет мышами Logitech и их подсветкой. Пока он работает, DPI здесь не меняем — он вернёт свои. Закрыть: значок в трее → Quit.";
  const parts: string[] = [];
  if (a.affects.includes("lighting"))
    parts.push("тоже управляет подсветкой и может вернуть свои цвета — чтобы цвета отсюда держались, выключи в ней подсветку или закрой её");
  if (a.affects.includes("headset")) parts.push("может занимать наушники — если их заряд не виден, закрой её");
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
            Чувствительность (DPI)
            {!presets.includes(dpi.current) && <span className="mono"> · сейчас {dpi.current}</span>}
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
              placeholder="Своё"
              value={custom}
              disabled={locked}
              onChange={(e) => setCustom(e.target.value.replace(/\D/g, ""))}
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
            <button className="btn ghost" disabled={locked || !valid} onClick={submit}>
              Поставить
            </button>
            <span className="small dim">
              {dpi.min}–{dpi.max}
              {dpi.step ? `, шаг ${dpi.step}` : ""}
            </span>
          </div>
        </div>
      )}
      {m.rateMs !== null && rates.length > 1 && (
        <div className="dev-field">
          <span className="dev-label">Частота опроса</span>
          <div className="opt-grid" style={{ gridTemplateColumns: `repeat(${rates.length}, minmax(0, 1fr))` }}>
            {rates.map((ms) => (
              <button key={ms} className={`opt mono${m.rateMs === ms ? " on" : ""}`} disabled={locked} onClick={() => onSet(null, ms)}>
                {Math.round(1000 / ms)} Гц
              </button>
            ))}
          </div>
        </div>
      )}
      {ghub && (
        <span className="small warn">Сейчас мышью управляет Logitech G HUB — DPI и частоту меняй в нём или закрой его (значок в трее → Quit).</span>
      )}
      {m.changed && (
        <div className="dev-inline">
          <button className="btn ghost" disabled={locked} onClick={onRevert}>
            Вернуть как было
          </button>
          <span className="small dim">UpFPS ставит эти настройки при каждом подключении мыши.</span>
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
      <span className="dev-label">Подсветка</span>
      <div className="swatches">
        {canColor &&
          SWATCHES.map((s) => (
            <button
              key={s.color}
              aria-label={s.label}
              title={s.label}
              className={`swatch${colorful && color?.toLowerCase() === s.color.toLowerCase() ? " on" : ""}`}
              style={{ background: s.color }}
              disabled={busy}
              onClick={() => pick(s.color)}
            />
          ))}
        {canColor && (
          <label
            className={`swatch custom${colorful && color && !isPreset(color) ? " on" : ""}`}
            title="Свой цвет"
            style={colorful && color && !isPreset(color) ? { background: custom ?? color } : custom ? { background: custom } : undefined}
          >
            <input type="color" value={custom ?? color ?? DEFAULT_COLOR} disabled={busy} onChange={(e) => onCustom(e.target.value)} />
          </label>
        )}
        {r.effects.includes("off") && (
          <button
            aria-label="Выключить подсветку"
            title="Выключить"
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
              {EFFECT_LABEL[e]}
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
          <h1 className="h1">Устройства</h1>
          <p className="sub">
            {s?.scanned ? `Найдено ${cards.length} ${plural(cards.length)}` : "Ищу устройства…"} · заряд, подсветка и режимы без фирменных
            программ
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
              Одна подсветка на все устройства
            </label>
          )}
          <button className="btn ghost" disabled={busy || scanning} onClick={rescan}>
            Найти снова
          </button>
        </div>
      </div>

      {error && (
        <div className="banner warn">
          <span style={{ flex: 1 }}>{error}</span>
          <button className="link" onClick={() => setError(null)}>
            Скрыть
          </button>
        </div>
      )}
      {r?.error && !scanning && <div className="banner warn">Подсветка: {r.error}</div>}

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
                    <b>{KIND_TITLE[kind] ?? "Устройство"}</b>
                    <span>{sub}</span>
                  </div>
                  {d?.battery != null && <span className={`dev-pct${low ? " warn" : ""}`}>{d.battery}%</span>}
                </div>
                {d?.battery != null && (
                  <div className={`bar thin${low ? " warn" : ""}`}>
                    <div style={{ width: `${d.battery}%` }} />
                  </div>
                )}
                {d?.asleep && <span className="small dim">Не на связи — заряд на момент последней связи. Пошевели мышь, чтобы обновить.</span>}
                {d?.charging && <span className="small ok">Заряжается</span>}
                {low && !d?.charging && <span className="small warn">Пора зарядить</span>}
                {d && d.battery === null && d.source === "headset" && <span className="small dim">Заряд наушники сейчас не сообщают.</span>}
                {d?.source === "bluetooth" && <span className="small dim">Заряд — по данным Windows.</span>}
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
                <b>Подсветка</b>
                <span>Плата, клавиатура, мышь, видеокарта, ленты</span>
              </div>
              {!r.available ? (
                <span className="small warn">Не найден OpenRGB рядом с программой — переустанови UpFPS.</span>
              ) : scanning ? (
                <>
                  <span className="small">Ищу подсветку… OpenRGB опрашивает устройства, это несколько секунд.</span>
                  <span className="skeleton" />
                </>
              ) : r.phase === "ready" ? (
                <>
                  <span className="small">
                    Подсветку не нашли. Если она есть, закрой фирменную программу (Armoury Crate, iCUE, Synapse…) и поищи снова.
                  </span>
                  <button className="btn self-start" disabled={rgbBusy} onClick={() => runRgb(scanRgb)}>
                    Искать снова
                  </button>
                </>
              ) : (
                <>
                  <span className="small">
                    Цвета и режимы подсветки без фирменных программ — через OpenRGB, он входит в UpFPS. Поиск занимает несколько секунд.
                  </span>
                  <button className="btn self-start" disabled={rgbBusy} onClick={() => runRgb(scanRgb)}>
                    Найти подсветку
                  </button>
                </>
              )}
            </section>
          )}
        </div>
      )}

      {r && rgbCount > 0 && (
        <section className="card sm">
          <span className="dev-title">Как работает подсветка</span>
          <span className="small">
            Цвета не записываются в память устройств: UpFPS ставит их сама при запуске. Без UpFPS после перезагрузки ПК вернётся прежняя
            подсветка. На светодиодах цвета выглядят чуть иначе, чем на экране, — чистые цвета передаются точнее бледных.
          </span>
          <span className="small dim">
            Подсветку оперативной памяти UpFPS не трогает намеренно: у памяти DDR5 известны случаи порчи служебного чипа, когда к
            ней обращаются две программы сразу (например, OpenRGB и Armoury Crate). Её оставляем фирменной программе.
          </span>
          {r.changed && (
            <div className="dev-inline">
              <button className="btn ghost" disabled={rgbBusy} onClick={() => runRgb(revertRgb)}>
                Вернуть подсветку как было
              </button>
              <span className="small dim">UpFPS перестанет её задавать; прежняя вернётся после перезагрузки ПК.</span>
            </div>
          )}
        </section>
      )}

      {s && s.apps.length > 0 && (
        <section className="card sm">
          <span className="dev-title">Фирменные программы</span>
          {s.apps.map((a) => (
            <span key={a.name} className="small">
              <b>{a.name}</b> — {appHint(a)}
            </span>
          ))}
        </section>
      )}

      <section className="card sm">
        <span className="dev-title">Не видишь своё устройство?</span>
        <span className="small">
          Закрой G Hub, Synapse, iCUE и другие фирменные программы — они занимают устройство. Если не помогло, отправь модель, добавим
          поддержку.
        </span>
        <button className="btn self-start" onClick={() => openUrl(TELEGRAM_BOT_URL)}>
          Отправить модель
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
          Сейчас подсветкой платы и подключённых к ней вентиляторов управляет Armoury Crate (служба ASUS AURA SYNC) — она сразу
          возвращает свой эффект. Чтобы цвет задавал UpFPS, отключи её.
        </span>
        <span className="small dim">
          Тогда Armoury Crate перестанет управлять всей подсветкой: память и видеокарта замрут в последнем кадре эффекта. Они оживут
          после перезагрузки ПК (если служба в автозапуске) или когда в Armoury Crate → Aura Sync заново выбрать эффект.
        </span>
        <div className="dev-inline">
          <button className="btn" disabled={p.busy} onClick={() => p.onSet("stop")}>
            Отключить до перезагрузки
          </button>
          <button className="btn ghost" disabled={p.busy} onClick={() => p.onSet("disable")}>
            Убрать из автозапуска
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
            ? "Служба подсветки ASUS убрана из автозапуска из UpFPS — подсветкой платы управляет UpFPS."
            : "Служба подсветки ASUS отключена — подсветкой платы управляет UpFPS."
          : "Служба подсветки ASUS остановлена до перезагрузки — подсветкой платы управляет UpFPS."}
      </span>
      <span className="small dim">
        Память и видеокарта стоят в последнем кадре. После включения службы они оживут после перезагрузки или когда в Armoury Crate
        → Aura Sync заново выбрать эффект.
      </span>
      <button className="btn ghost self-start" disabled={p.busy} onClick={() => p.onSet("restore")}>
        {p.offByUs ? "Вернуть как было" : "Включить службу обратно"}
      </button>
    </div>
  );
}
