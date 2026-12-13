import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  addGame,
  autoChecked,
  configureGameMode,
  fmtSize,
  listNames,
  plural,
  removeGame,
  resetGames,
  setGameMode,
  type GameModeStatus,
  type Outcome,
  type ProcessList,
  type Stage,
  type TweakStatus,
} from "../api";
import { useAutostart } from "../hooks/useGameMode";
import { Bolt } from "./Icons";

type Props = {
  status: GameModeStatus | null;
  error: string | null;
  run: (p: Promise<GameModeStatus>) => Promise<void>;
  procs: ProcessList | null;
};

function since(startedAt: number): string {
  const min = Math.floor((Date.now() / 1000 - startedAt) / 60);
  if (min < 1) return "только что";
  if (min < 60) return `${min} мин`;
  return `${Math.floor(min / 60)} ч ${min % 60} мин`;
}

/** Что игровой режим поменяет в настройках Windows. */
function tweakPlan(tweaks: TweakStatus[]): string[] {
  const plan: string[] = [];
  for (const t of tweaks) {
    if (t.ok) continue;
    if (t.id === "power") plan.push("включит схему питания «Высокая производительность»");
    if (t.id === "gameMode") plan.push("включит игровой режим Windows");
    if (t.id === "gameDvr") plan.push("выключит фоновую запись Xbox");
  }
  return plan;
}

function joinRu(parts: string[]): string {
  if (parts.length <= 1) return parts.join("");
  return `${parts.slice(0, -1).join(", ")} и ${parts[parts.length - 1]}`;
}

export function GameModeCard({ status: s, error, run, procs }: Props) {
  const [showGames, setShowGames] = useState(false);
  const [hiddenAt, setHiddenAt] = useState<number | null>(null);
  const [, tick] = useState(0);
  const autostart = useAutostart();

  // Время «включён N мин» обновляем раз в 30 с.
  useEffect(() => {
    const id = window.setInterval(() => tick((n) => n + 1), 30000);
    return () => window.clearInterval(id);
  }, []);

  const active = s?.active ?? false;
  const busy = s?.busy ?? false;
  const stage: Stage = s?.stage ?? 1;
  const session = s?.session ?? null;

  // Службы игровой режим не трогает (их не вернуть после игры), поэтому и в подсчёт не берём.
  const toClose = procs?.groups.filter((g) => autoChecked(g, stage) && !g.service) ?? [];
  const toCloseRam = toClose.reduce((sum, g) => sum + g.ramBytes, 0);
  const plan = s ? tweakPlan(s.tweaks) : [];

  let description: string;
  if (!s || !procs) {
    description = "Проверяю, что можно закрыть…";
  } else {
    const parts: string[] = [];
    if (toClose.length > 0) {
      parts.push(
        `закроет ${toClose.length} ${plural(toClose.length, "фоновую программу", "фоновые программы", "фоновых программ")}, ` +
          `освободит около ${fmtSize(toCloseRam)}`,
      );
    }
    parts.push(...plan);
    description =
      parts.length > 0
        ? `${joinRu(parts).replace(/^./, (c) => c.toUpperCase())}. После игры всё вернётся как было.`
        : "Лишних программ сейчас нет, настройки Windows уже игровые. Режим всё равно можно включить: он закроет то, что запустится позже.";
  }

  const trigger = session?.trigger;
  const stateNote = session
    ? trigger?.kind === "auto"
      ? `сам, для ${trigger.game} · ${since(session.startedAt)}`
      : since(session.startedAt)
    : null;

  async function toggle() {
    setHiddenAt(null);
    await run(setGameMode(!active));
  }

  async function pickGame() {
    const path = await open({
      title: "Выбери файл игры",
      multiple: false,
      directory: false,
      filters: [{ name: "Игра", extensions: ["exe"] }],
    });
    if (typeof path === "string") await run(addGame(path));
  }

  const last = s?.last && s.last.at !== hiddenAt ? s.last : null;

  return (
    <section className="card" style={{ flex: "2 1 420px", gap: 14 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 12, flexWrap: "wrap" }}>
        <span className="eyebrow accent">Игровой режим</span>
        <div className="seg sm" role="radiogroup" aria-label="Уровень игрового режима">
          {([1, 2] as Stage[]).map((n) => (
            <button
              key={n}
              role="radio"
              aria-checked={stage === n}
              className={stage === n ? "on" : ""}
              disabled={active || busy}
              title={
                n === 1
                  ? "Закрывает только фоновый мусор"
                  : "Ещё браузеры, мессенджеры, оверлеи и программы периферии"
              }
              onClick={() => run(configureGameMode({ stage: n }))}
            >
              {n === 1 ? "Stage 1 · фон" : "Stage 2 · + браузеры, мессенджеры"}
            </button>
          ))}
        </div>
      </div>

      <div style={{ display: "flex", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <span className={"big-state" + (active ? " on" : "")}>{active ? "Включён" : "Выключен"}</span>
        {stateNote && <span className="dim">{stateNote}</span>}
      </div>

      {session ? (
        <div className="muted" style={{ display: "flex", flexDirection: "column", gap: 4, maxWidth: 560 }}>
          {session.closedNames.length > 0 ? (
            <span>
              Закрыто: {listNames(session.closedNames, 4)} · освобождено ≈ {fmtSize(session.freedBytes)}
            </span>
          ) : (
            <span>Фоновых программ для закрытия не было</span>
          )}
          {session.changes.map((c) => (
            <span key={c}>{c}</span>
          ))}
          <span className="dim">После игры выключи режим — всё вернётся как было.</span>
        </div>
      ) : (
        <p className="muted" style={{ margin: 0, maxWidth: 560 }}>
          {description}
        </p>
      )}

      {last && <OutcomeBanner outcome={last} onClose={() => setHiddenAt(last.at)} />}
      {error && (
        <div className="banner warn">
          <span>{error}</span>
        </div>
      )}

      <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 18, marginTop: 4 }}>
        <button className={"btn " + (active ? "" : "primary")} onClick={toggle} disabled={!s || busy}>
          {!active && <Bolt size={18} />}
          {busy
            ? active
              ? "Возвращаю…"
              : "Включаю…"
            : active
              ? "Выключить и вернуть как было"
              : "Включить игровой режим"}
        </button>
        <label className="check">
          <input
            type="checkbox"
            checked={s?.autoEnable ?? false}
            disabled={!s}
            onChange={(e) => run(configureGameMode({ autoEnable: e.target.checked }))}
          />
          Включать сам при запуске игры
        </label>
        <button className="link" onClick={() => setShowGames((v) => !v)} aria-expanded={showGames}>
          {showGames ? "Скрыть список игр" : `Игры · ${s?.games.length ?? 0}`}
        </button>
      </div>

      {s?.runningGame && !active && (
        <span className="small">
          Сейчас запущена {s.runningGame}
          {s.autoEnable ? ": режим выключен вручную и сам не включится до конца игры" : ""}
        </span>
      )}

      {showGames && s && (
        <div className="subpanel">
          <span className="small">
            Режим включится сам, когда запустится одна из этих игр, и выключится через несколько секунд после выхода
            из неё. Если включил режим вручную — выключай тоже сам.
          </span>
          <div className="chips">
            {s.games.map((g) => (
              <span key={g.key} className={"chip static" + (g.custom ? " on" : "")}>
                {g.name}
                <button aria-label={`Убрать ${g.name}`} onClick={() => run(removeGame(g.key))}>
                  ✕
                </button>
              </span>
            ))}
            <button className="chip" onClick={pickGame}>
              + Добавить игру (.exe)
            </button>
          </div>
          {s.removedDefaults > 0 && (
            <button className="link" style={{ alignSelf: "flex-start" }} onClick={() => run(resetGames())}>
              Вернуть стандартный список ({s.removedDefaults} убрано)
            </button>
          )}
          <div style={{ display: "flex", flexDirection: "column" }}>
            <label className="check">
              <input
                type="checkbox"
                checked={s.relaunch}
                onChange={(e) => run(configureGameMode({ relaunch: e.target.checked }))}
              />
              После игры снова открывать закрытые программы
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={autostart.enabled ?? false}
                disabled={autostart.enabled === null || autostart.busy}
                onChange={(e) => autostart.toggle(e.target.checked)}
              />
              Запускать UpFPS вместе с Windows (в трее, без окна)
            </label>
          </div>
          {autostart.error && <span className="small warn">{autostart.error}</span>}
          {!s.isAdmin && (
            <span className="small dim">
              UpFPS запущена без прав администратора: часть программ не закроется, автозапуск не включится.
            </span>
          )}
        </div>
      )}
    </section>
  );
}

function OutcomeBanner({ outcome, onClose }: { outcome: Outcome; onClose: () => void }) {
  const ok = outcome.warnings.length === 0;
  return (
    <div className={"banner " + (ok ? "ok" : "warn")} role="status">
      <div style={{ display: "flex", flexDirection: "column", gap: 4, flex: 1 }}>
        <span style={{ fontWeight: 600 }}>
          {outcome.kind === "on" ? "Игровой режим включён" : "Игровой режим выключен, всё вернул как было"}
        </span>
        {outcome.kind === "off" && outcome.lines.map((l) => <span key={l}>{l}</span>)}
        {outcome.warnings.map((w) => (
          <span key={w} className="warn">
            {w.replace(/^./, (c) => c.toUpperCase())}
          </span>
        ))}
      </div>
      <button className="win-btn" aria-label="Скрыть" onClick={onClose}>
        ✕
      </button>
    </div>
  );
}
