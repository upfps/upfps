import { useEffect, useState } from "react";
import { getCs2, getGames } from "../api";
import { useFps } from "../hooks/useLive";
import { t } from "../i18n";
import type { PageId } from "./Sidebar";
import { ThanksButton } from "./SupportDialog";

const HIDE_KEY = "upfps.steps.hidden";

type Props = { onNavigate: (id: PageId) => void; runningGame: string | null };

/**
 * «Как поднять FPS — по шагам». Дети путались, что за чем делать и когда игра должна быть закрыта,
 * поэтому порядок — прямо на главной, и каждый шаг сам отмечается, когда сделан.
 */
export function StepsCard({ onNavigate, runningGame }: Props) {
  const fps = useFps();
  const [applied, setApplied] = useState(false);
  const [hidden, setHidden] = useState(() => localStorage.getItem(HIDE_KEY) === "1");

  useEffect(() => {
    // UpFPS хоть раз записал уровень в игру — у неё есть копия «как было».
    Promise.all([getCs2().catch(() => null), getGames().catch(() => null)]).then(([cs2, games]) =>
      setApplied(!!cs2?.backup || !!games?.games.some((g) => g.backup)),
    );
  }, []);

  const toggle = (v: boolean) => {
    localStorage.setItem(HIDE_KEY, v ? "1" : "0");
    setHidden(v);
  };

  if (hidden) {
    return (
      <button className="link self-start small" onClick={() => toggle(false)}>
        {t("Как поднять FPS — по шагам")}
      </button>
    );
  }

  const results = fps?.results ?? [];
  const perGame = new Map<string, number>();
  for (const r of results) perGame.set(r.gameName, (perGame.get(r.gameName) ?? 0) + 1);
  const compared = [...perGame.values()].some((n) => n >= 2);

  const steps: { done: boolean; title: string; text: string; warn?: string; label: string; page: PageId }[] = [
    {
      done: results.length > 0,
      title: t("Замерь FPS как есть"),
      text: t("Запусти игру, вернись сюда (Alt+Tab), открой «Замер FPS» и нажми «Замерить» — и сразу обратно в игру. Пока ничего не меняй."),
      label: t("Замер FPS"),
      page: "fps",
    },
    {
      done: applied,
      title: t("Поставь настройки игры"),
      text: t("Закрой игру. В «Настройках игр» выбери уровень и нажми «Применить». Твоей игры там нет — пропусти шаг."),
      warn: runningGame ? t("Сейчас открыта {game}: закрой её или нажми там «Применить после выхода».", { game: runningGame }) : undefined,
      label: t("Настройки игр"),
      page: "games",
    },
    {
      done: compared,
      title: t("Замерь ещё раз и сравни"),
      text: t("Запусти игру (игровой режим включится сам) и сделай замер на том же месте. UpFPS покажет «до / после» — им можно поделиться."),
      label: compared ? t("Поделиться результатом") : t("Замер FPS"),
      page: "fps",
    },
  ];
  const current = steps.findIndex((s) => !s.done);

  return (
    <section className="card" style={{ gap: 14 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12 }}>
        <span className="eyebrow accent">{current < 0 ? t("Всё по шагам сделано") : t("Как поднять FPS — по шагам")}</span>
        <button className="link small" onClick={() => toggle(true)}>
          {t("Скрыть")}
        </button>
      </div>
      <div className="steps">
        {steps.map((s, i) => (
          <div key={s.title} className={"step" + (s.done ? " done" : "") + (i === current ? " current" : "")}>
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <span className="step-num">{s.done ? "✓" : i + 1}</span>
              <b>{s.title}</b>
            </div>
            <span className="small dim">{s.text}</span>
            {s.warn && i === current && <span className="small warn">{s.warn}</span>}
            <button
              className={"btn self-start" + (i === current || (current < 0 && i === 2) ? " primary" : " ghost")}
              onClick={() => onNavigate(s.page)}
            >
              {s.label}
            </button>
          </div>
        ))}
      </div>
      {current < 0 && (
        <span className="small dim">
          {t("Помогло?")} <ThanksButton />
        </span>
      )}
    </section>
  );
}
