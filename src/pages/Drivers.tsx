import { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  enableDevice,
  hideDriver,
  installDriver,
  scanDrivers,
  searchDrivers,
  type DriverItem,
  type DriverLevel,
  type DriversStatus,
} from "../api";
import { useDrivers } from "../hooks/useLive";

const SECTIONS: { level: DriverLevel; title: string; cls: string }[] = [
  { level: "critical", title: "Критично — без этого что-то не работает", cls: "warn" },
  { level: "recommended", title: "Рекомендуется — влияет на FPS и стабильность", cls: "accent" },
  { level: "ignore", title: "Можно не трогать — на игры не влияет", cls: "" },
];

function time(at: number): string {
  return new Date(at).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
}

function mb(bytes: number): string {
  return bytes >= 1 << 20 ? `${(bytes / (1 << 20)).toFixed(1)} МБ` : `${Math.max(1, Math.round(bytes / 1024))} КБ`;
}

function Row({
  d,
  s,
  busy,
  onRun,
}: {
  d: DriverItem;
  s: DriversStatus;
  busy: boolean;
  onRun: (p: () => Promise<DriversStatus>, installId?: string) => void;
}) {
  const a = d.action;
  const installing = a?.kind === "update" && s.installing === a.id;
  let source: string | null = null;
  let button = null;
  if (a?.kind === "update") {
    source = `Windows Update · ${mb(a.size)}`;
    button = (
      <button className="btn primary" disabled={busy || !!s.installing || !s.isAdmin} onClick={() => onRun(() => installDriver(a.id, false), a.id)}>
        {installing ? "Ставлю…" : "Установить"}
      </button>
    );
  } else if (a?.kind === "site") {
    source = a.host;
    button = (
      <button className="btn" onClick={() => openUrl(a.url)}>
        Скачать
      </button>
    );
  } else if (a?.kind === "enable") {
    button = (
      <button className="btn" disabled={busy || !s.isAdmin} onClick={() => onRun(() => enableDevice(d.id))}>
        Включить
      </button>
    );
  } else if (a?.kind === "search") {
    button = (
      <button className="btn" disabled={busy || s.wu.searching} onClick={() => onRun(searchDrivers)}>
        Проверить Windows Update
      </button>
    );
  }

  const catalog = d.links.some((l) => l.host.startsWith("catalog."));

  return (
    <div className="drv-row">
      <div style={{ display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
        <span style={{ fontWeight: 600 }}>
          {d.name} <span className="small dim">· {d.kind}</span>
        </span>
        <span className="small">{d.text}</span>
        {(d.driver || source) && (
          <span className="small dim">
            {d.driver && `Сейчас: ${d.driver}`}
            {d.driver && source && " · "}
            {source && `Откуда: ${source}`}
            {a?.kind === "update" && ` · ${a.title}`}
          </span>
        )}
        {catalog && (
          <span className="small dim">
            Каталог Microsoft — для опытных: там архив .cab. Распакуй его, затем в диспетчере устройств: «Обновить драйвер» →
            «Найти драйверы на этом компьютере» → папка с архивом.
          </span>
        )}
      </div>
      <div style={{ display: "flex", gap: 8, alignItems: "center", flexShrink: 0, flexWrap: "wrap", justifyContent: "flex-end" }}>
        {button}
        {d.links.map((l, i) => (
          <button key={l.url} className={i === 0 && !button ? "btn" : "btn ghost"} title={l.url} onClick={() => openUrl(l.url)}>
            {l.label}
          </button>
        ))}
        {d.level === "ignore" && (
          <button className="btn ghost" disabled={busy} onClick={() => onRun(() => hideDriver(d.id, !d.hidden))}>
            {d.hidden ? "Показать" : "Скрыть"}
          </button>
        )}
      </div>
    </div>
  );
}

export function Drivers() {
  const live = useDrivers();
  const [local, setLocal] = useState<DriversStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lastInstall, setLastInstall] = useState<string | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [showOk, setShowOk] = useState(false);
  const s = live ?? local;

  const run = async (p: () => Promise<DriversStatus>, installId?: string) => {
    setBusy(true);
    setError(null);
    if (installId) setLastInstall(installId);
    try {
      setLocal(await p());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!s || !s.scanned) {
    return (
      <main className="page">
        <h1 className="h1">Драйверы</h1>
        <span className="skeleton" />
      </main>
    );
  }

  const visible = s.items.filter((d) => !d.hidden || showHidden);
  const hiddenCount = s.items.filter((d) => d.hidden).length;
  const count = (l: DriverLevel) => s.items.filter((d) => d.level === l && !d.hidden).length;
  const attention = count("critical") + count("recommended");
  const noRestorePoint = s.message?.includes("точку восстановления") && !s.messageOk && lastInstall;

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">Драйверы</h1>
          <p className="sub">
            Проверено {s.total} устройств · {attention > 0 ? `${attention} требуют внимания` : "всё важное в порядке"}
          </p>
          {s.pc && (
            <p className="sub" style={{ marginTop: 2 }}>
              {s.pc.what}: {s.pc.maker} {s.pc.model}
              {s.pc.url && (
                <>
                  {" · "}
                  <button className="link" onClick={() => openUrl(s.pc!.url!)}>
                    драйверы на {s.pc.host}
                  </button>
                </>
              )}
            </p>
          )}
        </div>
        <div style={{ display: "flex", gap: 10, alignItems: "center", flexWrap: "wrap" }}>
          <span className="small dim">
            {s.wu.searching
              ? "Спрашиваю Windows Update — до пары минут…"
              : s.wu.at
                ? `Windows Update проверен в ${time(s.wu.at)}: ${s.wu.found} обновл.`
                : "Windows Update ещё не проверяли"}
          </span>
          <button className="btn" disabled={busy || s.wu.searching} onClick={() => run(searchDrivers)}>
            {s.wu.at ? "Проверить снова" : "Проверить Windows Update"}
          </button>
          <button className="btn ghost" disabled={busy} onClick={() => run(scanDrivers)}>
            Обновить список
          </button>
        </div>
      </div>

      <div className="chips">
        <span className="chip static">Критично · {count("critical")}</span>
        <span className="chip static">Рекомендуется · {count("recommended")}</span>
        <span className="chip static">Можно не трогать · {count("ignore")}</span>
        <span className="chip static">В порядке · {s.okCount}</span>
      </div>

      {s.installing && (
        <div className="banner">Ставлю драйвер: создаю точку восстановления, скачиваю и устанавливаю. Это может занять несколько минут.</div>
      )}
      {s.message && !s.installing && (
        <div className={`banner ${s.messageOk ? "ok" : "warn"}`}>
          <span>{s.message}</span>
          {noRestorePoint && (
            <button className="btn ghost" disabled={busy} onClick={() => run(() => installDriver(lastInstall!, true), lastInstall!)}>
              Ставить без точки
            </button>
          )}
        </div>
      )}
      {s.wu.error && <div className="banner warn">{s.wu.error}</div>}
      {error && <div className="banner warn">{error}</div>}
      {!s.isAdmin && (
        <div className="banner warn">Ставить драйверы и включать устройства можно только с правами администратора.</div>
      )}

      {SECTIONS.map(({ level, title, cls }) => {
        const list = visible.filter((d) => d.level === level);
        if (list.length === 0) return null;
        return (
          <section key={level} className="card" style={{ gap: 0, padding: 0 }}>
            <span className={`eyebrow ${cls}`} style={{ padding: "16px 20px 8px" }}>
              {title}
            </span>
            {list.map((d) => (
              <Row key={d.id} d={d} s={s} busy={busy} onRun={run} />
            ))}
          </section>
        );
      })}

      {hiddenCount > 0 && (
        <button className="link" style={{ alignSelf: "flex-start" }} onClick={() => setShowHidden(!showHidden)}>
          {showHidden ? "Не показывать скрытые" : `Показать скрытые (${hiddenCount})`}
        </button>
      )}

      <section className="card" style={{ gap: 8 }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline" }}>
          <span className="eyebrow ok">В порядке · {s.okCount}</span>
          <button className="link" onClick={() => setShowOk(!showOk)}>
            {showOk ? "Свернуть" : "Главное железо"}
          </button>
        </div>
        {showOk &&
          s.ok.map((o) => (
            <span key={o.name + o.driver} className="small">
              <b>{o.kind}:</b> {o.name}
              {o.driver && <span className="dim"> · {o.driver}</span>}
            </span>
          ))}
      </section>

      <span className="small dim">
        Драйверы только из Windows Update и с официальных сайтов производителей. Никаких сторонних сборников. Перед установкой
        создаём точку восстановления. Драйвер видеокарты не ставим сами — только ссылка на сайт NVIDIA, AMD или Intel.
      </span>
    </main>
  );
}
