import { useState } from "react";
import {
  cancelFps,
  forgetFps,
  FPS_NOISE,
  setGameMode,
  startFps,
  type Benchmark,
  type FpsRun,
  type FpsStatus,
  type GameModeStatus,
} from "../api";
import { ShareDialog } from "./ShareCard";

type Props = {
  fps: FpsStatus | null;
  gm: GameModeStatus | null;
  runGameMode: (p: Promise<GameModeStatus>) => Promise<void>;
};

const DURATIONS = [30, 60, 120];

function when(at: number): string {
  const d = new Date(at);
  const today = new Date().toDateString() === d.toDateString();
  const time = d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  return today ? `сегодня ${time}` : `${d.toLocaleDateString("ru-RU", { day: "numeric", month: "short" })} ${time}`;
}

function pct(after: number, before: number): number {
  return ((after - before) / before) * 100;
}

function signed(v: number): string {
  const r = Math.round(v);
  return r > 0 ? `+${r}%` : `${r}%`;
}

/** Честный вывод по двум замерам. */
function verdict(off: Benchmark, on: Benchmark): { tone: "ok" | "warn" | "dim"; text: string } {
  const avg = pct(on.avgFps, off.avgFps);
  const low = pct(on.low1Fps, off.low1Fps);
  if (Math.abs(avg) < FPS_NOISE && Math.abs(low) < FPS_NOISE) {
    return {
      tone: "dim",
      text: `Разница в пределах погрешности (меньше ${FPS_NOISE}%). Фоновые программы почти не мешали игре — на нормальном ПК так и бывает.`,
    };
  }
  if (avg <= -FPS_NOISE) {
    return {
      tone: "warn",
      text: `С режимом средний FPS ниже на ${Math.abs(Math.round(avg))}%. Обычно это разные сцены — повтори оба замера на одном и том же месте.`,
    };
  }
  const parts: string[] = [];
  if (avg >= FPS_NOISE) parts.push(`средний FPS ${signed(avg)}`);
  if (low >= FPS_NOISE) parts.push(`1% low ${signed(low)} — меньше подлагиваний`);
  if (low <= -FPS_NOISE) parts.push(`1% low ${signed(low)}`);
  if (parts.length === 0) parts.push(`средний FPS ${signed(avg)}`);
  return { tone: avg >= FPS_NOISE || low >= FPS_NOISE ? "ok" : "dim", text: `С игровым режимом: ${parts.join(", ")}.` };
}

function Column({ title, b, hint, onForget }: { title: string; b: Benchmark | undefined; hint: string; onForget: (at: number) => void }) {
  return (
    <div className="fps-col">
      <span className="metric-label">{title}</span>
      {b ? (
        <>
          <span className="fps-big">
            {Math.round(b.avgFps)}
            <span className="fps-unit">FPS</span>
          </span>
          <span className="small">
            1% low: <span className="mono">{Math.round(b.low1Fps)}</span> · {Math.round(b.seconds)} с
          </span>
          {b.preset && <span className="small dim">настройки «{b.preset}»</span>}
          <span className="small dim">
            {when(b.at)} ·{" "}
            <button className="link" style={{ fontSize: 12 }} onClick={() => onForget(b.at)}>
              удалить
            </button>
          </span>
        </>
      ) : (
        <>
          <span className="fps-big dim">—</span>
          <span className="small dim">{hint}</span>
        </>
      )}
    </div>
  );
}

function Progress({ run, onCancel }: { run: FpsRun; onCancel: () => void }) {
  let text: string;
  if (run.phase === "starting") text = "Запускаю PresentMon…";
  else if (run.phase === "waiting")
    text = `Переключись в ${run.gameName}: замер начнётся, когда окно игры станет активным. Услышишь короткий сигнал.`;
  else if (run.phase === "recording")
    text = "Идёт замер. Играй как обычно; если свернёшь игру, замер встанет на паузу. В конце будет второй сигнал.";
  else text = "Считаю результат…";
  const share = Math.min(100, (run.done / run.total) * 100);
  return (
    <div className="subpanel">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <span style={{ fontWeight: 600 }}>
          Замер {run.gameMode ? "с режимом" : "без режима"} · <span className="mono">{Math.floor(run.done)}</span> /{" "}
          <span className="mono">{run.total}</span> с
        </span>
        {run.fps !== null && run.phase === "recording" && (
          <span className="small">
            сейчас <span className="mono ok">{Math.round(run.fps)}</span> FPS
          </span>
        )}
      </div>
      <div className="bar">
        <div style={{ width: `${share}%` }} />
      </div>
      <span className="small">{text}</span>
      <button className="btn ghost self-start" onClick={onCancel}>
        Отменить
      </button>
    </div>
  );
}

export function FpsCard({ fps, gm, runGameMode }: Props) {
  const [seconds, setSeconds] = useState(60);
  const [error, setError] = useState<string | null>(null);
  const [sharing, setSharing] = useState(false);

  const results = fps?.results ?? [];
  const running = gm?.runningGame ?? null;
  // Сравниваем замеры одной игры: запущенной, а если её нет — последней замеренной.
  const game = running ?? results[results.length - 1]?.gameName ?? null;
  const ofGame = results.filter((r) => r.gameName === game);
  const last = (list: Benchmark[]) => list[list.length - 1] as Benchmark | undefined;
  const lastOff = last(ofGame.filter((r) => !r.gameMode));
  const lastOn = last(ofGame.filter((r) => r.gameMode));
  const active = gm?.active ?? false;
  const run = fps?.run ?? null;
  const shownError = error ?? fps?.error ?? null;

  const call = async (p: Promise<FpsStatus>) => {
    setError(null);
    try {
      await p;
    } catch (e) {
      setError(String(e));
    }
  };

  let blocker: string | null = null;
  if (fps && !fps.ready) blocker = "Не найден PresentMon рядом с программой — переустанови UpFPS.";
  else if (fps && !fps.isAdmin) blocker = "Для замера нужны права администратора. Установленная UpFPS всегда запускается с ними.";

  const v = lastOff && lastOn ? verdict(lastOff, lastOn) : null;

  return (
    <section className="card" style={{ gap: 18 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          <span className="eyebrow accent">Замер FPS · до и после</span>
          <span style={{ fontWeight: 600, fontSize: 18 }}>{game ?? "Игра не запущена"}</span>
        </div>
        <span className="small dim" style={{ maxWidth: 360 }}>
          Считает PresentMon от Intel: читает кадры из журнала Windows и в игру не встраивается
        </span>
      </div>

      <div className="fps-cols">
        <Column
          title="Без игрового режима"
          b={lastOff}
          hint="Выключи игровой режим и замерь"
          onForget={(at) => call(forgetFps(at))}
        />
        <Column
          title="С игровым режимом"
          b={lastOn}
          hint="Включи игровой режим и замерь ещё раз"
          onForget={(at) => call(forgetFps(at))}
        />
      </div>

      {v && lastOff && lastOn && (
        <div
          className={`banner ${v.tone === "ok" ? "ok" : v.tone === "warn" ? "warn" : ""}`}
          style={{ alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}
        >
          <span>{v.text}</span>
          <button className="btn ghost" onClick={() => setSharing(true)}>
            Поделиться результатом
          </button>
        </div>
      )}
      {sharing && lastOff && lastOn && <ShareDialog off={lastOff} on={lastOn} onClose={() => setSharing(false)} />}

      {run ? (
        <Progress run={run} onCancel={() => call(cancelFps())} />
      ) : (
        <div className="subpanel">
          {blocker ? (
            <span className="small warn">{blocker}</span>
          ) : !running ? (
            <span className="small">Запусти игру из списка игрового режима (например, CS2) — кнопка замера станет активной.</span>
          ) : (
            <span className="small">
              Игровой режим сейчас <b>{active ? "включён" : "выключен"}</b> — замер попадёт в колонку «
              {active ? "С игровым режимом" : "Без игрового режима"}».
            </span>
          )}
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
            <div className="seg sm">
              {DURATIONS.map((d) => (
                <button key={d} className={seconds === d ? "on" : ""} onClick={() => setSeconds(d)}>
                  {d} с
                </button>
              ))}
            </div>
            <button
              className="btn primary"
              disabled={!running || !!blocker || gm?.busy}
              onClick={() => call(startFps(seconds))}
            >
              Замерить {active ? "с режимом" : "без режима"}
            </button>
            {running && (
              <button
                className="btn ghost"
                disabled={gm?.busy}
                onClick={() => runGameMode(setGameMode(!active))}
              >
                {gm?.busy ? "Переключаю…" : active ? "Выключить игровой режим" : "Включить игровой режим"}
              </button>
            )}
          </div>
        </div>
      )}

      {shownError && <span className="small warn">{shownError}</span>}

      <span className="small dim">
        Для честного сравнения: одна карта и одно место, те же настройки графики и одинаковая длительность. Удобнее всего —
        карта-бенчмарк из Мастерской Steam или повтор демки. Разница до {FPS_NOISE}% — обычная погрешность замера.
      </span>

      {results.length > 0 && (
        <div className="fps-hist">
          <span className="metric-label">Все замеры</span>
          {results
            .slice()
            .reverse()
            .slice(0, 8)
            .map((r) => (
              <div key={r.at} className="fps-row">
                <span className="dim">{when(r.at)}</span>
                <span>{r.gameName}</span>
                <span className={r.gameMode ? "ok" : "dim"}>{r.gameMode ? "с режимом" : "без режима"}</span>
                <span className="mono">{Math.round(r.avgFps)} FPS</span>
                <span className="mono dim">1% {Math.round(r.low1Fps)}</span>
                <span className="mono dim">{Math.round(r.seconds)} с</span>
              </div>
            ))}
        </div>
      )}
    </section>
  );
}
