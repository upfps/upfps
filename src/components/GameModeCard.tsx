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
import { t } from "../i18n";
import { Bolt } from "./Icons";

type Props = {
  status: GameModeStatus | null;
  error: string | null;
  run: (p: Promise<GameModeStatus>) => Promise<void>;
  procs: ProcessList | null;
};

function since(startedAt: number): string {
  const min = Math.floor((Date.now() / 1000 - startedAt) / 60);
  if (min < 1) return t("только что");
  if (min < 60) return t("{n} мин", { n: min });
  return t("{h} ч {m} мин", { h: Math.floor(min / 60), m: min % 60 });
}

/** Что игровой режим поменяет в настройках Windows. */
function tweakPlan(tweaks: TweakStatus[]): string[] {
  const plan: string[] = [];
  for (const tw of tweaks) {
    if (tw.ok) continue;
    if (tw.id === "power") plan.push(t("включит схему питания «Высокая производительность»"));
    if (tw.id === "gameMode") plan.push(t("включит игровой режим Windows"));
    if (tw.id === "gameDvr") plan.push(t("выключит запись видео игры в фоне"));
  }
  return plan;
}

/** «закроет …, включит … и выключит …»: союз — из словаря («and», «y»). */
function joinList(parts: string[]): string {
  if (parts.length <= 1) return parts.join("");
  return t("{list} и {last}", { list: parts.slice(0, -1).join(", "), last: parts[parts.length - 1] });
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
    description = t("Проверяю, что можно закрыть…");
  } else {
    const parts: string[] = [];
    if (toClose.length > 0) {
      parts.push(
        t("закроет {n} {programs}, освободит около {size}", {
          n: toClose.length,
          programs: plural(toClose.length, "фоновую программу", "фоновые программы", "фоновых программ"),
          size: fmtSize(toCloseRam),
        }),
      );
    }
    parts.push(...plan);
    description =
      parts.length > 0
        ? t("{plan}. После игры всё вернётся как было.", { plan: joinList(parts).replace(/^./, (c) => c.toUpperCase()) })
        : t("Лишних программ сейчас нет, настройки Windows уже игровые. Режим всё равно можно включить: он закроет то, что запустится позже.");
  }

  const trigger = session?.trigger;
  const stateNote = session
    ? trigger?.kind === "auto"
      ? t("сам, для {game} · {time}", { game: trigger.game, time: since(session.startedAt) })
      : since(session.startedAt)
    : null;

  async function toggle() {
    setHiddenAt(null);
    await run(setGameMode(!active));
  }

  async function pickGame() {
    const path = await open({
      title: t("Выбери файл игры"),
      multiple: false,
      directory: false,
      filters: [{ name: t("Игра"), extensions: ["exe"] }],
    });
    if (typeof path === "string") await run(addGame(path));
  }

  const last = s?.last && s.last.at !== hiddenAt ? s.last : null;

  return (
    <section className="card" style={{ flex: "2 1 420px", gap: 14 }}>
      <span className="eyebrow accent">{t("Игровой режим")}</span>

      <div style={{ display: "flex", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <span className={"big-state" + (active ? " on" : "")}>{active ? t("Включён") : t("Выключен")}</span>
        {stateNote && <span className="dim">{stateNote}</span>}
      </div>

      {session ? (
        <div className="muted" style={{ display: "flex", flexDirection: "column", gap: 4, maxWidth: 560 }}>
          {session.closedNames.length > 0 ? (
            <span>
              {t("Закрыто: {names} · освобождено ≈ {size}", {
                names: listNames(session.closedNames, 4),
                size: fmtSize(session.freedBytes),
              })}
            </span>
          ) : (
            <span>{t("Фоновых программ для закрытия не было")}</span>
          )}
          {session.changes.map((c) => (
            <span key={c}>{c}</span>
          ))}
          <span className="dim">{t("После игры выключи режим — всё вернётся как было.")}</span>
        </div>
      ) : (
        <p className="muted" style={{ margin: 0, maxWidth: 560 }}>
          {description}
        </p>
      )}

      {/* Уровень — двумя заметными вариантами: мелкий переключатель в углу дети не видели. */}
      <div className="stage-pick" role="radiogroup" aria-label={t("Уровень игрового режима")}>
        {([1, 2] as Stage[]).map((n) => (
          <button
            key={n}
            role="radio"
            aria-checked={stage === n}
            className={"stage-opt" + (stage === n ? " on" : "")}
            disabled={active || busy}
            title={active ? t("Уровень меняется, когда режим выключен") : undefined}
            onClick={() => run(configureGameMode({ stage: n }))}
          >
            <b>{n === 1 ? t("Stage 1 — фон") : t("Stage 2 — максимум")}</b>
            <span className="small dim">
              {n === 1
                ? t("Закрывает только фоновый мусор. Браузер и Discord не трогает.")
                : t("Ещё браузеры, Discord и другие мессенджеры, оверлеи, программы мыши. Голосовой чат в Discord отключится.")}
            </span>
          </button>
        ))}
      </div>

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
              ? t("Возвращаю…")
              : t("Включаю…")
            : active
              ? t("Выключить и вернуть как было")
              : t("Включить игровой режим")}
        </button>
        <label className="check">
          <input
            type="checkbox"
            checked={s?.autoEnable ?? false}
            disabled={!s}
            onChange={(e) => run(configureGameMode({ autoEnable: e.target.checked }))}
          />
          {t("Включать сам при запуске игры")}
        </label>
        <button className="link" onClick={() => setShowGames((v) => !v)} aria-expanded={showGames}>
          {showGames ? t("Скрыть список игр") : t("Игры · {n}", { n: s?.games.length ?? 0 })}
        </button>
      </div>

      {s?.runningGame && !active && (
        <span className="small">
          {s.autoEnable
            ? t("Сейчас запущена {game}: режим выключен вручную и сам не включится до конца игры", { game: s.runningGame })
            : t("Сейчас запущена {game}", { game: s.runningGame })}
        </span>
      )}

      {showGames && s && (
        <div className="subpanel">
          <span className="small">
            {t("Режим включится сам, когда запустится одна из этих игр, и выключится через несколько секунд после выхода из неё. Если включил режим вручную — выключай тоже сам.")}
          </span>
          <div className="chips">
            {s.games.map((g) => (
              <span key={g.key} className={"chip static" + (g.custom ? " on" : "")}>
                {g.name}
                <button aria-label={t("Убрать {name}", { name: g.name })} onClick={() => run(removeGame(g.key))}>
                  ✕
                </button>
              </span>
            ))}
            <button className="chip" onClick={pickGame}>
              {t("+ Добавить игру (.exe)")}
            </button>
          </div>
          {s.removedDefaults > 0 && (
            <button className="link" style={{ alignSelf: "flex-start" }} onClick={() => run(resetGames())}>
              {t("Вернуть стандартный список ({n} убрано)", { n: s.removedDefaults })}
            </button>
          )}
          <div style={{ display: "flex", flexDirection: "column" }}>
            <label className="check">
              <input
                type="checkbox"
                checked={s.relaunch}
                onChange={(e) => run(configureGameMode({ relaunch: e.target.checked }))}
              />
              {t("После игры снова открывать закрытые программы")}
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={autostart.enabled ?? false}
                disabled={autostart.enabled === null || autostart.busy}
                onChange={(e) => autostart.toggle(e.target.checked)}
              />
              {t("Запускать UpFPS вместе с Windows (в трее, без окна)")}
            </label>
          </div>
          {autostart.error && <span className="small warn">{autostart.error}</span>}
          {!s.isAdmin && (
            <span className="small dim">
              {t("UpFPS запущена без прав администратора: часть программ не закроется, автозапуск не включится.")}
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
          {outcome.kind === "on" ? t("Игровой режим включён") : t("Игровой режим выключен, всё вернул как было")}
        </span>
        {outcome.kind === "off" && outcome.lines.map((l) => <span key={l}>{l}</span>)}
        {outcome.warnings.map((w) => (
          <span key={w} className="warn">
            {w.replace(/^./, (c) => c.toUpperCase())}
          </span>
        ))}
      </div>
      <button className="win-btn" aria-label={t("Скрыть")} onClick={onClose}>
        ✕
      </button>
    </div>
  );
}
