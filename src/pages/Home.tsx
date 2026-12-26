import { useEffect, useState, type ReactNode } from "react";
import {
  configureGameMode,
  getCs2,
  getGames,
  getTweaks,
  listNames,
  LOW_BATTERY,
  rescanDevices,
  scanDrivers,
  type Benchmark,
  type Device,
} from "../api";
import { pickPair } from "../components/FpsCard";
import { IconMouse, IconPulse, IconRefresh } from "../components/Icons";
import { readiness } from "../components/readiness";
import type { PageId } from "../components/Sidebar";
import { ThanksButton } from "../components/SupportDialog";
import { useGameMode } from "../hooks/useGameMode";
import { useDevices, useDrivers, useFps, usePing, usePoll } from "../hooks/useLive";
import { useProcessList } from "../hooks/useProcessList";
import { useSnapshot } from "../hooks/useSnapshot";
import { t } from "../i18n";

type Props = { onNavigate: (id: PageId) => void };

type StepId = "pc" | "before" | "game" | "mode" | "after";

/** Шаги, которые игрок пропустил сам («моей игры нет», «драйвер Bluetooth чинить не буду»). */
const SKIP_KEY = "upfps.route.skip";

function loadSkips(): StepId[] {
  try {
    const v = JSON.parse(localStorage.getItem(SKIP_KEY) ?? "[]");
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}

type Step = {
  id: StepId;
  title: string;
  /** Одной фразой: что будет и что нажать. У сделанного шага прячем. */
  what: string;
  done: boolean;
  status: ReactNode;
  body?: ReactNode;
  /** Подпись «пропустить» — у шагов, которые могут не подойти. */
  skip?: string;
};

/** «Logitech G305 · 90%». */
function deviceLine(d: Device): string {
  const parts = [d.name];
  if (d.battery !== null) parts.push(`${d.battery}%`);
  if (d.charging) parts.push(t("заряжается"));
  else if (d.asleep) parts.push(t("не на связи"));
  return parts.join(" · ");
}

/** Лучшая пара «до / после» по всем играм — та, где «после» свежее. */
function bestPair(results: Benchmark[]): { before: Benchmark; after: Benchmark } | null {
  const byGame = new Map<string, Benchmark[]>();
  for (const r of results) byGame.set(r.gameKey, [...(byGame.get(r.gameKey) ?? []), r]);
  let best: { before: Benchmark; after: Benchmark } | null = null;
  for (const list of byGame.values()) {
    const { before, after } = pickPair(list);
    if (before && after && (!best || after.at > best.after.at)) best = { before, after };
  }
  return best;
}

/**
 * Главная — маршрут по всей программе: дети и взрослые новички не понимали, что за чем делать.
 * Пять шагов в том же порядке, что пункты меню; у каждого — что будет, что сейчас и одна кнопка.
 * Подробности — в разделах, главная только ведёт.
 */
export function Home({ onNavigate }: Props) {
  const snap = useSnapshot();
  const gm = useGameMode();
  const fps = useFps();
  const ping = usePing();
  const devs = useDevices();
  const drv = useDrivers();
  const { list: procs } = useProcessList(5000, gm.status?.busy ?? false);
  const [tweakStatus, setTweakStatus] = usePoll(getTweaks, 15000);
  const [games, setGames] = useState<{ found: string[]; applied: string[] } | null>(null);
  const [skips, setSkips] = useState<StepId[]>(loadSkips);

  useEffect(() => {
    // Какие игры нашли и где UpFPS уже ставил уровень (есть копия «как было»).
    Promise.all([getCs2().catch(() => null), getGames().catch(() => null)]).then(([cs2, g]) => {
      const cs = "Counter-Strike 2";
      setGames({
        found: [...(cs2?.found ? [cs] : []), ...(g?.games.filter((x) => x.found).map((x) => x.name) ?? [])],
        applied: [...(cs2?.backup ? [cs] : []), ...(g?.games.filter((x) => x.backup).map((x) => x.name) ?? [])],
      });
    });
  }, []);

  const skip = (id: StepId) => {
    const next = [...new Set([...skips, id])];
    localStorage.setItem(SKIP_KEY, JSON.stringify(next));
    setSkips(next);
  };

  const recheck = () => {
    scanDrivers().catch(() => {});
    rescanDevices().catch(() => {});
    getTweaks()
      .then(setTweakStatus)
      .catch(() => {});
  };

  // 1. Проверка ПК — то же, что раньше было «Готовностью ПК».
  const junk = procs?.groups.filter((g) => g.stage === 1) ?? [];
  const ready = readiness({
    drv,
    tweaks: tweakStatus?.items ?? null,
    snap,
    junk: junk.length,
    junkRam: junk.reduce((s, g) => s + g.ramBytes, 0),
  });
  const real = ready.items.filter((i) => i.tone !== "comfort");
  const critical = real.some((i) => i.tone === "critical");

  // 2 и 5. Замеры.
  const results = fps?.results ?? [];
  const last = results[results.length - 1];
  const pair = bestPair(results);

  // 4. Игровой режим.
  const s = gm.status;

  const go = (page: PageId, label: string, primary: boolean) => (
    <button className={"btn " + (primary ? "primary" : "ghost")} onClick={() => onNavigate(page)}>
      {label}
    </button>
  );

  const steps: Step[] = [
    {
      id: "pc",
      title: t("Проверь ПК"),
      what: t("Драйверы, настройки Windows и перегрев: покажем, что мешает играть. Исправляется по кнопке, и всё можно вернуть."),
      done: (!ready.loading && real.length === 0) || skips.includes("pc"),
      status: ready.loading ? (
        <span className="dim">{t("Проверяю драйверы, настройки Windows и температуры…")}</span>
      ) : real.length === 0 ? (
        <>
          <span className="ok">{t("Всё в порядке — менять нечего")}</span>
          <span className="dim"> · {t("Проверено: {list}.", { list: ready.checked.join(", ") })}</span>
        </>
      ) : (
        <span className="warn">
          {critical ? t("Есть что исправить: {n}", { n: real.length }) : t("Можно улучшить: {n}", { n: real.length })}
        </span>
      ),
      body: !ready.loading && real.length > 0 && (
        <div className="ready-list">
          {real.slice(0, 3).map((i) => (
            <button key={i.key} className={`ready-item ${i.tone}`} onClick={() => onNavigate(i.page)}>
              <span className="ready-title">{i.title}</span>
              <span className="ready-text">{i.text}</span>
            </button>
          ))}
          {real.length > 3 && (
            <span className="small dim">{t("И ещё {n} — в разделах «Драйверы» и «Настройки Windows».", { n: real.length - 3 })}</span>
          )}
        </div>
      ),
      skip: t("Пропустить"),
    },
    {
      id: "before",
      title: t("Замерь FPS как есть"),
      what: t("Запусти игру, вернись в UpFPS (Alt+Tab), нажми «Замерить» и сразу обратно в игру. Это точка «до» — пока ничего не меняй."),
      done: results.length > 0,
      status: last ? (
        <span className="ok">{t("Последний замер: {game} — {fps} FPS", { game: last.gameName, fps: Math.round(last.avgFps) })}</span>
      ) : (
        <span className="dim">{t("Замеров ещё нет")}</span>
      ),
    },
    {
      id: "game",
      title: t("Поставь настройки игры"),
      what: t("Закрой игру, выбери один из трёх уровней графики и нажми «Применить». Вернуть как было — одной кнопкой."),
      done: (games?.applied.length ?? 0) > 0 || skips.includes("game"),
      status: !games ? (
        <span className="skeleton" />
      ) : games.applied.length > 0 ? (
        <span className="ok">{t("Применено: {list}", { list: listNames(games.applied) })}</span>
      ) : games.found.length > 0 ? (
        <span>{t("Нашли игры: {list}", { list: listNames(games.found) })}</span>
      ) : (
        <span className="dim">{t("Поддерживаемых игр на этом ПК не нашли — шаг можно пропустить.")}</span>
      ),
      body: s?.runningGame && !games?.applied.length && (
        <span className="small warn">
          {t("Сейчас открыта {game}: закрой её или нажми там «Применить после выхода».", { game: s.runningGame })}
        </span>
      ),
      skip: t("Моей игры нет — пропустить"),
    },
    {
      id: "mode",
      title: t("Игровой режим"),
      what: t("Пока ты играешь, UpFPS закрывает лишние фоновые программы и включает быструю схему питания. После игры всё возвращает как было."),
      done: !!s && (s.autoEnable || s.active),
      status: !s ? (
        <span className="skeleton" />
      ) : s.active ? (
        <span className="ok">{t("Сейчас включён")}</span>
      ) : s.autoEnable ? (
        <span className="ok">{t("Включится сам, когда запустишь игру — делать ничего не нужно")}</span>
      ) : (
        <span className="warn">{t("Сам не включается: включай перед игрой или нажми «Включать сам»")}</span>
      ),
    },
    {
      id: "after",
      title: t("Замерь ещё раз и поделись"),
      what: t("Запусти игру и замерь на том же месте и той же длины. UpFPS покажет «до / после» и сделает картинку для друзей."),
      done: !!pair,
      status: pair ? (
        <span className="ok">
          {t("{game}: было {before} FPS, стало {after}", {
            game: pair.after.gameName,
            before: Math.round(pair.before.avgFps),
            after: Math.round(pair.after.avgFps),
          })}
        </span>
      ) : (
        <span className="dim">{t("Ещё не сравнивали")}</span>
      ),
    },
  ];
  const current = steps.findIndex((x) => !x.done);

  // Кнопки — по номеру шага: у текущего главная, у остальных тихая.
  const actions = (id: StepId, cur: boolean): ReactNode => {
    switch (id) {
      case "pc":
        // «Проверить снова» — здесь, а не в шапке: это про проверку ПК.
        return (
          <>
            {real.length > 0 && go(real[0].page, t("Исправить →"), cur)}
            <button className="link small" onClick={recheck}>
              <IconRefresh size={14} /> {t("Проверить снова")}
            </button>
          </>
        );
      case "before":
        return go("fps", t("Замер FPS →"), cur);
      case "game":
        return go("games", t("Настройки игр →"), cur);
      case "mode":
        return (
          <>
            {s && !s.autoEnable && (
              <button className={"btn " + (cur ? "primary" : "ghost")} onClick={() => gm.run(configureGameMode({ autoEnable: true }))}>
                {t("Включать сам")}
              </button>
            )}
            {go("processes", t("Подробнее →"), false)}
          </>
        );
      case "after":
        return go("fps", pair ? t("Поделиться результатом →") : t("Замер FPS →"), cur);
    }
  };

  // «Ещё в UpFPS»: живые цифры одной строкой.
  const withBattery = devs?.devices.filter((d) => d.battery !== null) ?? [];
  const lowest = withBattery.reduce<Device | null>((m, d) => (!m || d.battery! < m.battery! ? d : m), null);
  const mon = snap
    ? [
        snap.cpuTemp != null ? t("процессор {n}°", { n: Math.round(snap.cpuTemp) }) : t("процессор {n}%", { n: Math.round(snap.cpuLoad) }),
        snap.gpuTemp != null ? t("видеокарта {n}°", { n: Math.round(snap.gpuTemp) }) : null,
        ping?.best?.ms != null ? t("пинг {n} мс", { n: ping.best.ms }) : null,
      ]
        .filter(Boolean)
        .join(" · ")
    : "";

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Готов к игре?")}</h1>
          <p className="sub">
            {t("Пройди шаги сверху вниз: у каждого написано, что произойдёт и куда нажать. Без твоего нажатия UpFPS ничего не меняет, и всё можно вернуть.")}
          </p>
        </div>
      </div>

      <section className="route" aria-label={t("Шаги")}>
        {steps.map((x, i) => {
          const cur = i === current;
          return (
            <div key={x.id} className={"route-step" + (x.done ? " done" : "") + (cur ? " current" : "")}>
              <span className="step-num">{x.done ? "✓" : i + 1}</span>
              <div className="route-main">
                <b className="route-title">{x.title}</b>
                {!x.done && <span className="small">{x.what}</span>}
                <span className="small">{x.status}</span>
                {!x.done && x.body}
                <div className="route-actions">
                  {actions(x.id, cur)}
                  {cur && x.skip && (
                    <button className="link small" onClick={() => skip(x.id)}>
                      {x.skip}
                    </button>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </section>

      {current < 0 && (
        <span className="small dim">
          {t("Все шаги пройдены. Помогло?")} <ThanksButton />
        </span>
      )}

      <section className="card" style={{ gap: 12 }}>
        <span className="eyebrow">{t("Ещё в UpFPS — по желанию")}</span>
        <div className="more-links">
          <button className="more-item" onClick={() => onNavigate("devices")}>
            <IconMouse />
            <span>
              <b>{t("Устройства")}</b>
              <span className="small dim">{t("Заряд мыши и наушников, подсветка, DPI.")}</span>
              <span className={"small " + (lowest && lowest.battery! <= LOW_BATTERY && !lowest.charging ? "warn" : "")}>
                {!devs?.scanned ? t("Ищу мышь и наушники…") : lowest ? deviceLine(lowest) : t("Мышь и наушники с зарядом не найдены")}
              </span>
            </span>
          </button>
          <button className="more-item" onClick={() => onNavigate("monitoring")}>
            <IconPulse />
            <span>
              <b>{t("Мониторинг")}</b>
              <span className="small dim">{t("Температура и загрузка процессора и видеокарты, пинг до игровых серверов.")}</span>
              <span className="small">{mon}</span>
            </span>
          </button>
        </div>
      </section>
    </main>
  );
}
