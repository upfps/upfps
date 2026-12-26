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
import { locale, t } from "../i18n";
import { ChallengeButton } from "./ChallengeButton";
import { setupLabel, ShareDialog } from "./ShareCard";
import type { PageId } from "./Sidebar";

type Props = {
  fps: FpsStatus | null;
  gm: GameModeStatus | null;
  runGameMode: (p: Promise<GameModeStatus>) => Promise<void>;
  onNavigate?: (id: PageId) => void;
};

const DURATIONS = [30, 60, 120];

function when(at: number): string {
  const d = new Date(at);
  const today = new Date().toDateString() === d.toDateString();
  const time = d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
  return today ? t("сегодня {time}", { time }) : `${d.toLocaleDateString(locale(), { day: "numeric", month: "short" })} ${time}`;
}

function pct(after: number, before: number): number {
  return ((after - before) / before) * 100;
}

function signed(v: number): string {
  const r = Math.round(v);
  return r > 0 ? `+${r}%` : `${r}%`;
}

const samePreset = (a: Benchmark, b: Benchmark) => (a.preset ?? null) === (b.preset ?? null);

/** Длительность замера, как её выбирали: 30, 60 или 120 с (так же считает рейтинг игроков). */
export const lengthOf = (b: Benchmark) => DURATIONS.find((d) => Math.abs(b.seconds - d) <= 1) ?? Math.round(b.seconds);

/**
 * Пара «до / после» для одной игры: «после» — последний замер, «до» — последний перед ним
 * той же длительности, где что-то было иначе (игровой режим или уровень настроек игры). Если
 * ничего не меняли — просто предыдущий замер той же длительности (повтор покажет погрешность).
 * Замеры разной длины не сравниваем: в длинный попадают другие сцены, и разница выходит ложной.
 */
export function pickPair(list: Benchmark[]): { before?: Benchmark; after?: Benchmark } {
  const sorted = [...list].sort((a, b) => a.at - b.at);
  const after = sorted[sorted.length - 1];
  if (!after) return {};
  const earlier = sorted.slice(0, -1).filter((b) => lengthOf(b) === lengthOf(after));
  const before =
    [...earlier].reverse().find((b) => b.gameMode !== after.gameMode || !samePreset(b, after)) ?? earlier[earlier.length - 1];
  return { before, after };
}

/** Что поменялось между замерами — коротко, для подписи под итогом. */
function changes(before: Benchmark, after: Benchmark): string[] {
  const out: string[] = [];
  if (before.gameMode !== after.gameMode) out.push(after.gameMode ? t("включён игровой режим") : t("выключен игровой режим"));
  if (!samePreset(before, after)) {
    const name = (p: string | null | undefined) => (p ? t("«{preset}»", { preset: t(p) }) : t("свои"));
    out.push(t("настройки игры: {from} → {to}", { from: name(before.preset), to: name(after.preset) }));
  }
  return out;
}

/** Честный вывод по двум замерам. */
function verdict(before: Benchmark, after: Benchmark): { tone: "ok" | "warn" | "dim"; text: string } {
  const avg = pct(after.avgFps, before.avgFps);
  const low = pct(after.low1Fps, before.low1Fps);
  // Сравнили только «без режима → с режимом» — старые формулировки про игровой режим.
  const onlyMode = !before.gameMode && after.gameMode && samePreset(before, after);
  if (Math.abs(avg) < FPS_NOISE && Math.abs(low) < FPS_NOISE) {
    return {
      tone: "dim",
      text: onlyMode
        ? t("Разница в пределах погрешности (меньше {n}%). Фоновые программы почти не мешали игре — на нормальном ПК так и бывает.", {
            n: FPS_NOISE,
          })
        : t("Разница в пределах погрешности (меньше {n}%).", { n: FPS_NOISE }),
    };
  }
  if (avg <= -FPS_NOISE) {
    const n = Math.abs(Math.round(avg));
    return {
      tone: "warn",
      text: onlyMode
        ? t("С режимом средний FPS ниже на {n}%. Обычно это разные сцены — повтори оба замера на одном и том же месте.", { n })
        : t("Во втором замере средний FPS ниже на {n}%. Если меняли настройки на более лёгкие, скорее всего, сцены были разные — повтори оба замера на одном и том же месте.", { n }),
    };
  }
  const parts: string[] = [];
  if (avg >= FPS_NOISE) parts.push(t("средний FPS {v}", { v: signed(avg) }));
  if (low >= FPS_NOISE) parts.push(t("1% low {v} — меньше подлагиваний", { v: signed(low) }));
  if (low <= -FPS_NOISE) parts.push(`1% low ${signed(low)}`);
  if (parts.length === 0) parts.push(t("средний FPS {v}", { v: signed(avg) }));
  return {
    tone: avg >= FPS_NOISE || low >= FPS_NOISE ? "ok" : "dim",
    text: onlyMode ? t("С игровым режимом: {list}.", { list: parts.join(", ") }) : t("После изменений: {list}.", { list: parts.join(", ") }),
  };
}

function Column({ title, b, other, hint, onForget }: { title: string; b: Benchmark | undefined; other?: Benchmark; hint: string; onForget: (at: number) => void }) {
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
            1% low: <span className="mono">{Math.round(b.low1Fps)}</span> · {t("{n} с", { n: Math.round(b.seconds) })}
          </span>
          <span className="small dim">{setupLabel(b, other)}</span>
          <span className="small dim">
            {when(b.at)} ·{" "}
            <button className="link" style={{ fontSize: 12 }} onClick={() => onForget(b.at)}>
              {t("удалить")}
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
  if (run.phase === "starting") text = t("Запускаю PresentMon…");
  else if (run.phase === "waiting")
    text = t("Переключись в {game}: замер начнётся, когда окно игры станет активным. Услышишь короткий сигнал.", { game: run.gameName });
  else if (run.phase === "recording")
    text = t("Идёт замер. Играй как обычно; если свернёшь игру, замер встанет на паузу. В конце будет второй сигнал.");
  else text = t("Считаю результат…");
  const share = Math.min(100, (run.done / run.total) * 100);
  return (
    <div className="subpanel">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <span style={{ fontWeight: 600 }}>
          {run.gameMode ? t("Замер с режимом") : t("Замер без режима")} · <span className="mono">{Math.floor(run.done)}</span> /{" "}
          <span className="mono">{run.total}</span> {t("с")}
        </span>
        {run.fps !== null && run.phase === "recording" && (
          <span className="small">
            {t("сейчас")} <span className="mono ok">{Math.round(run.fps)}</span> FPS
          </span>
        )}
      </div>
      <div className="bar">
        <div style={{ width: `${share}%` }} />
      </div>
      <span className="small">{text}</span>
      <button className="btn ghost self-start" onClick={onCancel}>
        {t("Отменить")}
      </button>
    </div>
  );
}

export function FpsCard({ fps, gm, runGameMode, onNavigate }: Props) {
  // null — длительность не выбирали: подставляем ту, с которой новый замер будет с чем сравнить.
  const [picked, setPicked] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sharing, setSharing] = useState(false);

  const results = fps?.results ?? [];
  const running = gm?.runningGame ?? null;
  // Сравниваем замеры одной игры: запущенной, а если её нет — последней замеренной.
  const game = running ?? results[results.length - 1]?.gameName ?? null;
  // По ключу игры: название зависит от языка («Мир танков / World of Tanks»), а ключ — нет.
  const key = [...results].reverse().find((r) => r.gameName === game)?.gameKey;
  const ofGame = key ? results.filter((r) => r.gameKey === key) : [];
  const { before, after } = pickPair(ofGame);
  // Последний замер, где что-то было иначе (режим или уровень настроек), — с ним и хотят сравнить.
  const differ = after
    ? [...ofGame].sort((a, b) => b.at - a.at).slice(1).find((b) => b.gameMode !== after.gameMode || !samePreset(b, after))
    : undefined;
  // Что-то поменяли, но замерили на другой длине: пары нет — замерить ещё раз на длине того замера.
  const needLength = !before && after && differ ? lengthOf(differ) : null;
  const suggested = needLength ?? (after ? lengthOf(after) : 60);
  const seconds = picked ?? (DURATIONS.includes(suggested) ? suggested : 60);
  const changed = before && after ? changes(before, after) : [];
  // Ничего ещё не меняли (первый замер или повтор как есть) — следующий шаг: настройки игры.
  const nextStep = !!after && !needLength && (!before || changed.length === 0);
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
  if (fps && !fps.ready) blocker = t("Не найден PresentMon рядом с программой — переустанови UpFPS.");
  else if (fps && !fps.isAdmin) blocker = t("Для замера нужны права администратора. Установленная UpFPS всегда запускается с ними.");

  const v = before && after ? verdict(before, after) : null;

  return (
    <section className="card" style={{ gap: 18 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          <span className="eyebrow accent">{t("Замер FPS · до и после")}</span>
          <span style={{ fontWeight: 600, fontSize: 18 }}>{game ?? t("Игра не запущена")}</span>
        </div>
        <span className="small dim" style={{ maxWidth: 360 }}>
          {t("Считает PresentMon от Intel: читает кадры из журнала Windows и в игру не встраивается")}
        </span>
      </div>

      <div className="fps-cols">
        <Column
          title={t("До")}
          // Пары нет, потому что «после» другой длины: в «До» — замер, с которым и будем сравнивать.
          b={before ?? (needLength ? differ : after)}
          other={before ? after : undefined}
          hint={t("Сделай первый замер — как сейчас, ничего не меняя")}
          onForget={(at) => call(forgetFps(at))}
        />
        <Column
          title={t("После")}
          b={before ? after : undefined}
          other={before}
          hint={
            needLength
              ? t("Сравниваем только замеры одной длины. Замерь ещё раз на {n} с", { n: needLength })
              : t("Поменяй что-то одно — уровень в «Настройках игр» (при закрытой игре) или игровой режим — и замерь ещё раз")
          }
          onForget={(at) => call(forgetFps(at))}
        />
      </div>

      {needLength && after && (
        <div className="banner">
          <span>
            {t("Прошлый замер был на {m} с, этот — на {n} с. Сравниваем только замеры одной длины: замерь ещё раз на {m} с (уже выбрано).", {
              m: needLength,
              n: lengthOf(after),
            })}
          </span>
        </div>
      )}

      {/* Друг владельца после замера не понял, что дальше, и искал «Настройки игр» наугад — поэтому кнопка, а не ссылка в тексте. */}
      {nextStep && onNavigate && (
        <div className="banner" style={{ alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}>
          <span>
            {before
              ? t("Пока ничего не меняли — это повтор замера. Дальше: закрой игру, в «Настройках игр» выбери уровень и нажми «Применить». Потом замерь ещё раз на {n} с.", { n: lengthOf(after!) })
              : t("FPS «как есть» замерен. Дальше: закрой игру, в «Настройках игр» выбери уровень и нажми «Применить». Потом замерь ещё раз на {n} с.", { n: lengthOf(after!) })}
          </span>
          <button className="btn primary" onClick={() => onNavigate("games")}>
            {t("Дальше: Настройки игр →")}
          </button>
        </div>
      )}

      {v && before && after && (
        <div
          className={`banner ${v.tone === "ok" ? "ok" : v.tone === "warn" ? "warn" : ""}`}
          style={{ alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}
        >
          <span style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span>{v.text}</span>
            {changed.length > 0 && <span className="small dim">{t("Что изменилось: {list}.", { list: changed.join(", ") })}</span>}
          </span>
          <button className={`btn ${v.tone === "ok" ? "primary" : "ghost"}`} onClick={() => setSharing(true)}>
            {t("Поделиться результатом")}
          </button>
        </div>
      )}
      {/* «Ну что, меряемся FPS?» (вызов и рейтинг) и, если стало лучше, «Мне на хлеб?» — модуль upfps-challenge/social. */}
      {!run && v && before && after && <ChallengeButton before={before} after={after} />}
      {sharing && before && after && <ShareDialog before={before} after={after} onClose={() => setSharing(false)} />}

      {run ? (
        <Progress run={run} onCancel={() => call(cancelFps())} />
      ) : (
        <div className="subpanel">
          {blocker ? (
            <span className="small warn">{blocker}</span>
          ) : !running ? (
            <ol className="how-steps small">
              <li>{t("Запусти игру (из списка игрового режима, например CS2 или Minecraft).")}</li>
              <li>{t("Вернись сюда (Alt+Tab) и нажми «Замерить».")}</li>
              <li>{t("Сразу вернись в игру и играй как обычно: замер идёт, пока окно игры активно. Звук — начало, второй звук — конец.")}</li>
            </ol>
          ) : (
            <span className="small">
              {t("{game} запущена. Нажми «Замерить» и сразу вернись в игру (Alt+Tab): второй звук — конец замера.", { game: running })}{" "}
              {t("Игровой режим сейчас")} <b>{active ? t("включён") : t("выключен")}</b>.{" "}
              {before ? t("Новый замер сравним с прошлым.") : t("После первого замера что-нибудь поменяй и замерь ещё раз.")}
            </span>
          )}
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
            <div className="seg sm">
              {DURATIONS.map((d) => (
                <button key={d} className={seconds === d ? "on" : ""} onClick={() => setPicked(d)}>
                  {t("{n} с", { n: d })}
                </button>
              ))}
            </div>
            <button
              className="btn primary"
              disabled={!running || !!blocker || gm?.busy}
              onClick={() => call(startFps(seconds))}
            >
              {active ? t("Замерить с режимом") : t("Замерить без режима")}
            </button>
            {running && (
              <button
                className="btn ghost"
                disabled={gm?.busy}
                onClick={() => runGameMode(setGameMode(!active))}
              >
                {gm?.busy ? t("Переключаю…") : active ? t("Выключить игровой режим") : t("Включить игровой режим")}
              </button>
            )}
          </div>
          {/* Не знали, какую длительность выбрать, и мерили на всех трёх — а сравниваются только одинаковые. */}
          <span className={"small " + (after && seconds !== suggested ? "warn" : "dim")}>
            {!after
              ? t("Сколько мерить: 60 с обычно хватает, 30 с — быстрее, 120 с — точнее. Второй замер делай той же длины.")
              : seconds === suggested
                ? t("Длина — {n} с, как у замера, с которым будем сравнивать.", { n: suggested })
                : t("Сравнивать будет не с чем: прошлый замер — на {n} с. Замеры разной длины не сравниваются.", { n: suggested })}
          </span>
        </div>
      )}

      {shownError && <span className="small warn">{shownError}</span>}

      <span className="small dim">
        {t("Для честного сравнения: одна карта и одно место, одинаковая длительность и между замерами меняй что-то одно — игровой режим или уровень настроек. Удобнее всего — карта-бенчмарк из Мастерской Steam или повтор демки. Разница до {n}% — обычная погрешность замера.", { n: FPS_NOISE })}
      </span>

      {results.length > 0 && (
        <div className="fps-hist">
          <span className="metric-label">{t("Все замеры")}</span>
          {results
            .slice()
            .reverse()
            .slice(0, 8)
            .map((r) => (
              <div key={r.at} className="fps-row">
                <span className="dim">{when(r.at)}</span>
                <span>{r.gameName}</span>
                <span className={r.gameMode ? "ok" : "dim"}>
                  {r.gameMode ? t("с режимом") : t("без режима")}
                  {r.preset ? ` · ${t(r.preset)}` : ""}
                </span>
                <span className="mono">{Math.round(r.avgFps)} FPS</span>
                <span className="mono dim">1% {Math.round(r.low1Fps)}</span>
                <span className="mono dim">{t("{n} с", { n: Math.round(r.seconds) })}</span>
              </div>
            ))}
        </div>
      )}
    </section>
  );
}
