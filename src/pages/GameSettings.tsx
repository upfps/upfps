import { useCallback, useState } from "react";
import {
  applyCs2,
  applyGame,
  getCs2,
  getGames,
  revertCs2,
  revertGame,
  type Benchmark,
  type Cs2Status,
  type GamePreset,
  type GameView,
  type Hardware,
  type Impact,
} from "../api";
import { MinecraftExtra } from "../components/MinecraftExtra";
import type { PageId } from "../components/Sidebar";
import { usePoll } from "../hooks/useLive";
import { locale, t, tk } from "../i18n";
import { cancelApply, scheduleApply, usePendingApply } from "../pendingApply";

type Props = { onNavigate: (id: PageId) => void };

// Подписи в константах — tk(), перевод при выводе: t(значение).
const IMPACT: Record<Impact, { label: string; cls: string }> = {
  high: { label: tk("сильное"), cls: "warn" },
  medium: { label: tk("среднее"), cls: "" },
  low: { label: tk("слабое"), cls: "dim" },
};

const TIER: Record<string, string> = { strong: tk("мощная"), mid: tk("средняя"), weak: tk("слабая"), unknown: "" };

/** Одной фразой, без терминов: подробное описание уровня — под «Подробнее». */
const TAGLINE: Record<GamePreset["id"], string> = {
  max: tk("Больше всего кадров. Для слабых ПК и ноутбуков."),
  balanced: tk("Кадров много, картинка хорошая. Подходит почти всем."),
  quality: tk("Красивее, но кадров меньше. Для мощных ПК."),
};

const DETAILS_KEY = "upfps.gs.details";

function fmtVram(bytes: number): string {
  return bytes > 0 ? t("{n} ГБ", { n: Math.round(bytes / 2 ** 30) }) : "";
}

function when(at: number): string {
  return new Date(at).toLocaleString(locale(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

/** Одна игра в общем виде: CS2 и остальные приходят из Rust чуть по-разному. */
type Model = {
  key: string;
  name: string;
  found: boolean;
  running: boolean;
  problem: string | null;
  resolution: string | null;
  settings: GameView["settings"];
  presets: GamePreset[];
  currentPreset: GamePreset["id"] | null;
  recommendation: GameView["recommendation"];
  backup: { savedAt: number; title: string } | null;
  bench: Benchmark | null;
  benchFresh: boolean;
  notes: string[];
  footer: string;
  /** Только советы: таблица «что выставить в меню», без «Применить». */
  adviseOnly: boolean;
};

const CS2_FOOTER = tk("Разрешение и режим экрана не трогаем — это дело вкуса. Если FPS всё равно мало, сильнее всего помогает меньшее разрешение (например, 1280×960). Ещё в меню видео стоит включить «Усиление контраста игроков» — это бесплатно. Копия исходного файла сохраняется перед первым изменением.");

const ADVICE_FOOTER = tk("Значения — по гайдам и настройкам профи. Разрешение, режим экрана и лимит FPS — выбор игрока. Чтобы увидеть разницу в цифрах, сделай замер FPS до и после.");

const GAME_FOOTER = tk("Разрешение, режим экрана, поле зрения и лимит FPS не трогаем — это выбор игрока. Там, где написано «не меняем», мы не смогли точно проверить значение — такие настройки остаются как есть. Копия исходного файла сохраняется перед первым изменением.");

function fromCs2(s: Cs2Status): Model {
  return {
    key: "cs2",
    name: "Counter-Strike 2",
    found: s.found,
    running: s.running,
    problem: null,
    resolution: s.resolution,
    settings: s.settings,
    presets: s.presets,
    currentPreset: s.currentPreset,
    recommendation: s.recommendation,
    backup: s.backup && { savedAt: s.backup.savedAt, title: s.backup.path },
    bench: s.bench,
    benchFresh: s.benchFresh,
    notes: [],
    footer: CS2_FOOTER,
    adviseOnly: false,
  };
}

function fromGame(g: GameView): Model {
  return {
    key: g.key,
    name: g.name,
    found: g.found,
    running: g.running,
    problem: g.problem,
    resolution: null,
    settings: g.settings,
    presets: g.presets,
    currentPreset: g.currentPreset,
    recommendation: g.recommendation,
    backup: g.backup && { savedAt: g.backup.savedAt, title: g.backup.files.join("\n") },
    bench: g.bench,
    benchFresh: g.benchFresh,
    notes: g.notes,
    footer: g.adviseOnly ? ADVICE_FOOTER : GAME_FOOTER,
    adviseOnly: g.adviseOnly,
  };
}

export function GameSettings({ onNavigate }: Props) {
  const [cs2, setCs2] = usePoll(getCs2, 4000);
  const [games, setGames] = usePoll(getGames, 4000);
  const [sel, setSel] = useState<string | null>(null);

  const list: Model[] = [...(cs2 ? [fromCs2(cs2)] : []), ...(games?.games ?? []).map(fromGame)];
  const ready = cs2 !== null && games !== null;
  const current = list.find((m) => m.key === sel) ?? list.find((m) => m.found) ?? list[0] ?? null;
  const hw = games?.hardware ?? cs2?.hardware ?? null;

  const apply = useCallback(
    async (key: string, preset: GamePreset["id"]) => {
      if (key === "cs2") setCs2(await applyCs2(preset));
      else setGames(await applyGame(key, preset));
    },
    [setCs2, setGames],
  );
  const revert = useCallback(
    async (key: string) => {
      if (key === "cs2") setCs2(await revertCs2());
      else setGames(await revertGame(key));
    },
    [setCs2, setGames],
  );

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Настройки игр")}</h1>
          <p className="sub">{t("Подбор графики под твоё железо: три уровня на выбор, совет по видеокарте, монитору и замеру FPS.")}</p>
        </div>
      </div>

      <section className="card" style={{ gap: 14 }}>
        <HardwareLine hw={hw} />
        {!ready ? (
          <span className="skeleton" />
        ) : (
          <div className="chips">
            {list.map((m) => (
              <button
                key={m.key}
                className={`chip${current?.key === m.key ? " on" : ""}`}
                style={m.found ? undefined : { opacity: 0.55 }}
                title={m.found ? undefined : t("Не нашли игру на этом ПК")}
                onClick={() => setSel(m.key)}
              >
                {m.name}
                {!m.found && t(" · нет")}
                {m.running && t(" · запущена")}
              </button>
            ))}
          </div>
        )}
      </section>

      {current && <GameCard key={current.key} m={current} onApply={apply} onRevert={revert} onNavigate={onNavigate} />}
      {current?.key === "minecraft" && <MinecraftExtra />}
    </main>
  );
}

function HardwareLine({ hw }: { hw: Hardware | null }) {
  const disp = hw?.display;
  return (
    <>
      <span className="small">
        {hw?.gpu ? (
          <>
            {hw.gpu.name}
            {hw.gpu.vramBytes > 0 && ` · ${fmtVram(hw.gpu.vramBytes)}`}
            {TIER[hw.gpu.tier] && ` · ${t(TIER[hw.gpu.tier])}`}
          </>
        ) : (
          t("Видеокарта не определена")
        )}
        {hw?.cpu && ` · ${hw.cpu}`}
        {disp && " · " + t("монитор {w}×{h}, {hz} Гц", { w: disp.width, h: disp.height, hz: disp.hz })}
      </span>
      {disp && disp.hz < disp.maxHz && (
        <div className="banner warn">
          {t("Монитор работает на {hz} Гц, а умеет {max} Гц. Поменяй в «Настройках Windows» — это бесплатная плавность, никакие настройки игры её не заменят.",
            { hz: disp.hz, max: disp.maxHz },
          )}
        </div>
      )}
    </>
  );
}

type CardProps = {
  m: Model;
  onApply: (key: string, preset: GamePreset["id"]) => Promise<void>;
  onRevert: (key: string) => Promise<void>;
  onNavigate: (id: PageId) => void;
};

function GameCard({ m, onApply, onRevert, onNavigate }: CardProps) {
  const { pending, result } = usePendingApply();
  // Уровень, который ждёт выхода из игры, — сразу выбранным, иначе после перехода между разделами таблица показала бы совет.
  const [picked, setPicked] = useState<GamePreset["id"] | null>(() => (pending?.key === m.key ? pending.preset : null));
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Таблица настроек свёрнута: новичку хватает трёх уровней и «Применить». Раскрыл — помним.
  const [details, setDetails] = useState(() => localStorage.getItem(DETAILS_KEY) === "1");
  const toggleDetails = () => {
    localStorage.setItem(DETAILS_KEY, details ? "0" : "1");
    setDetails(!details);
  };

  const recommended = m.recommendation?.preset ?? null;
  const choice = picked ?? recommended ?? "balanced";
  const presetIdx = m.presets.findIndex((p) => p.id === choice);
  const preset = presetIdx >= 0 ? m.presets[presetIdx] : null;
  const next = (x: Model["settings"][number]) => (presetIdx >= 0 ? x.presets[presetIdx] : null);
  const changes = m.settings.filter((x) => next(x) !== null && x.current !== next(x)).length;
  const locked = m.running || m.problem !== null;
  const waiting = pending?.key === m.key ? pending : null;
  const late = result?.key === m.key ? result : null;

  const run = async (action: () => Promise<void>, ok: string) => {
    setDone(null);
    setError(null);
    try {
      await action();
      setDone(ok);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <section className="card" style={{ gap: 18 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <span className="eyebrow accent">
          {m.name}
          {m.resolution && <span className="dim"> · {t("в игре {res}", { res: m.resolution })}</span>}
        </span>
        {m.running && <span className="small warn">{t("{name} запущена", { name: m.name })}</span>}
      </div>

      {!m.found ? (
        <div className="subpanel">
          <span className="small">
            {t("Не нашёл {name} на этом ПК. Если игра установлена — запусти её хотя бы раз, зайди в настройки графики и закрой: файл настроек появится.",
              { name: m.name },
            )}
          </span>
        </div>
      ) : (
        <>
          {m.problem && <div className="banner warn">{m.problem}</div>}
          {m.running && !m.problem && !m.adviseOnly && !waiting && (
            <div className="banner warn">
              <span>
                {t("{name} сейчас запущена. Настройки меняются только при закрытой игре: при выходе она перезапишет файл своими. Выбери уровень и нажми «Применить после выхода» — UpFPS запишет его сам, как только закроешь игру.",
                  { name: m.name },
                )}
              </span>
            </div>
          )}
          {/* «Только советы»: первая заметка объясняет, почему кнопки «Применить» нет, — её сверху. */}
          {m.adviseOnly && m.notes[0] && <div className="banner">{m.notes[0]}</div>}

          {m.recommendation && (
            <div className="subpanel">
              <span style={{ fontWeight: 600 }}>
                {t("Советуем:")} <span className="ok">{m.presets.find((p) => p.id === m.recommendation!.preset)?.name}</span>
              </span>
              {m.recommendation.reasons.map((r) => (
                <span key={r} className="small">
                  {r}
                </span>
              ))}
              {m.bench && (
                <span className="small dim">
                  {t("Последний замер: {avg} FPS, 1% low {low}", {
                    avg: Math.round(m.bench.avgFps),
                    low: Math.round(m.bench.low1Fps),
                  })}
                  {m.bench.gpuShare != null &&
                    ", " + t("видеокарта загружена на {n}%", { n: Math.round(m.bench.gpuShare * 100) })}{" "}
                  ·{" "}
                  {m.benchFresh ? t("с нынешними настройками") : t("сделан до их изменения — замерь заново")}
                </span>
              )}
            </div>
          )}

          {/* Уровни — крупными вариантами, «Применить» сразу под ними: друг владельца терялся в таблице и листал до кнопки. */}
          <div className="stage-pick preset-pick" role="radiogroup" aria-label={t("Уровень настроек")}>
            {m.presets.map((p) => (
              <button
                key={p.id}
                role="radio"
                aria-checked={choice === p.id}
                className={"stage-opt" + (choice === p.id ? " on" : "")}
                onClick={() => setPicked(p.id)}
              >
                <b>{p.name}</b>
                <span className="small dim">{t(TAGLINE[p.id])}</span>
                {(p.id === recommended || m.currentPreset === p.id) && (
                  <span className="small">
                    {p.id === recommended && <span className="ok">{t("★ Советуем для твоего ПК")}</span>}
                    {p.id === recommended && m.currentPreset === p.id && " · "}
                    {m.currentPreset === p.id && <span className="dim">{t("уже стоит")}</span>}
                  </span>
                )}
              </button>
            ))}
          </div>

          {!m.adviseOnly && (
            <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
              {m.running && !m.problem ? (
                <button
                  className="btn primary"
                  disabled={!preset || changes === 0 || waiting?.preset === preset.id}
                  onClick={() =>
                    preset && scheduleApply({ key: m.key, game: m.name, preset: preset.id, presetName: preset.name })
                  }
                >
                  {changes === 0
                    ? t("Уже применено")
                    : t("Применить «{preset}» после выхода", { preset: preset?.name ?? "" })}
                </button>
              ) : (
                <button
                  className="btn primary"
                  disabled={locked || !preset || changes === 0}
                  onClick={() =>
                    preset &&
                    run(
                      () => onApply(m.key, preset.id),
                      t("Готово: «{preset}» записан в настройки {game}.", { preset: preset.name, game: m.name }),
                    )
                  }
                >
                  {changes === 0
                    ? t("Уже применено")
                    : t("Применить «{preset}» · {n} изм.", { preset: preset?.name ?? "", n: changes })}
                </button>
              )}
              {m.backup && (
                <button
                  className="btn ghost"
                  disabled={m.running}
                  onClick={() => run(() => onRevert(m.key), t("Настройки {game} возвращены как были до UpFPS.", { game: m.name }))}
                  title={m.backup.title}
                >
                  {t("Вернуть как было ({date})", { date: when(m.backup.savedAt) })}
                </button>
              )}
            </div>
          )}

          {waiting && (
            <div className="banner">
              <span>
                {t("Жду, пока закроешь {name}: сразу после выхода запишу «{preset}» и пришлю уведомление. Можно уйти в другой раздел.",
                  { name: m.name, preset: waiting.presetName },
                )}
              </span>
              <button className="link" onClick={cancelApply}>
                {t("Отменить")}
              </button>
            </div>
          )}
          {late && !late.ok && !done && !waiting && <div className="banner warn">{late.text}</div>}

          {(done ?? (late?.ok && !waiting ? late.text : null)) && (
            <div className="banner ok" style={{ alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}>
              <span>
                {done ?? late?.text}{" "}
                {t("Запусти игру, проверь меню графики и замерь FPS ещё раз — на том же месте и той же длины, что и в первый раз.")}
              </span>
              <button className="btn primary" onClick={() => onNavigate("fps")}>
                {t("Дальше: замер FPS →")}
              </button>
            </div>
          )}
          {error && <span className="small warn">{error}</span>}

          {m.adviseOnly ? (
            <>
              {preset && <span className="small">{preset.about}</span>}
              <AdviceTable m={m} next={next} presetName={preset?.name ?? ""} />
            </>
          ) : (
            <>
              <button className="link small self-start" aria-expanded={details} onClick={toggleDetails}>
                {details
                  ? t("▾ Скрыть подробности")
                  : changes > 0
                    ? t("▸ Подробнее: что поменяется ({n} изм.)", { n: changes })
                    : t("▸ Подробнее о настройках")}
              </button>
              {details && preset && (
                <span className="small">
                  {preset.about}
                  {m.currentPreset === preset.id && <b> {t("Уже стоит.")}</b>}
                </span>
              )}
              {details && (
                <div className="gs-table">
                  <div className="gs-row gs-head">
                    <span>{t("Настройка")}</span>
                    <span>{t("Сейчас")}</span>
                    <span>{preset?.name ?? ""}</span>
                    <span>{t("Влияние на FPS")}</span>
                  </div>
                  {m.settings.map((x) => {
                    const to = next(x);
                    const diff = to !== null && x.current !== to;
                    return (
                      <div key={x.id} className={`gs-row${diff ? " diff" : ""}`}>
                        <span className="gs-name">
                          {x.title}
                          <span className="phint">{x.note}</span>
                        </span>
                        <span className={diff ? "dim" : undefined}>{x.current ?? t("своё ({raw})", { raw: x.currentRaw })}</span>
                        <span
                          className={diff ? "ok" : "dim"}
                          title={to === null ? t("Значение для этого уровня не удалось точно проверить — не трогаем") : undefined}
                        >
                          {to === null ? t("не меняем") : diff ? to : t("не меняется")}
                        </span>
                        <span className={IMPACT[x.impact].cls}>{t(IMPACT[x.impact].label)}</span>
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}

          {(m.adviseOnly ? m.notes.slice(1) : m.notes).map((n) => (
            <span key={n} className="small">
              {n}
            </span>
          ))}
          <span className="small dim">{t(m.footer)}</span>
        </>
      )}
    </section>
  );
}

/** «Только советы»: что выставить в меню игры для выбранного уровня. */
function AdviceTable({
  m,
  next,
  presetName,
}: {
  m: Model;
  next: (x: Model["settings"][number]) => string | null;
  presetName: string;
}) {
  return (
    <div className="gs-table advice">
      <div className="gs-row gs-head">
        <span>{t("Настройка в меню игры")}</span>
        <span>{presetName}</span>
        <span>{t("Влияние на FPS")}</span>
      </div>
      {m.settings.map((x) => (
        <div key={x.id} className="gs-row">
          <span className="gs-name">
            {x.title}
            <span className="phint">{x.note}</span>
          </span>
          <span className="ok">{next(x) ?? "—"}</span>
          <span className={IMPACT[x.impact].cls}>{t(IMPACT[x.impact].label)}</span>
        </div>
      ))}
    </div>
  );
}
