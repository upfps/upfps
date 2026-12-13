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

type Props = { onNavigate: (id: PageId) => void };

const IMPACT: Record<Impact, { label: string; cls: string }> = {
  high: { label: "сильное", cls: "warn" },
  medium: { label: "среднее", cls: "" },
  low: { label: "слабое", cls: "dim" },
};

const TIER: Record<string, string> = { strong: "мощная", mid: "средняя", weak: "слабая", unknown: "" };

function fmtVram(bytes: number): string {
  return bytes > 0 ? `${Math.round(bytes / 2 ** 30)} ГБ` : "";
}

function when(at: number): string {
  return new Date(at).toLocaleString("ru-RU", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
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
};

const CS2_FOOTER =
  "Разрешение и режим экрана не трогаем — это дело вкуса. Если FPS всё равно мало, сильнее всего помогает меньшее " +
  "разрешение (например, 1280×960). Ещё в меню видео стоит включить «Усиление контраста игроков» — это бесплатно. " +
  "Копия исходного файла сохраняется перед первым изменением.";

const GAME_FOOTER =
  "Разрешение, режим экрана, поле зрения и лимит FPS не трогаем — это выбор игрока. Там, где написано «не меняем», " +
  "мы не смогли точно проверить значение — такие настройки остаются как есть. Копия исходного файла сохраняется " +
  "перед первым изменением.";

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
    footer: GAME_FOOTER,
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
          <h1 className="h1">Настройки игр</h1>
          <p className="sub">Подбор графики под твоё железо: три уровня на выбор, совет по видеокарте, монитору и замеру FPS.</p>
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
                title={m.found ? undefined : "Не нашли игру на этом ПК"}
                onClick={() => setSel(m.key)}
              >
                {m.name}
                {!m.found && " · нет"}
                {m.running && " · запущена"}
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
            {TIER[hw.gpu.tier] && ` · ${TIER[hw.gpu.tier]}`}
          </>
        ) : (
          "Видеокарта не определена"
        )}
        {hw?.cpu && ` · ${hw.cpu}`}
        {disp && ` · монитор ${disp.width}×${disp.height}, ${disp.hz} Гц`}
      </span>
      {disp && disp.hz < disp.maxHz && (
        <div className="banner warn">
          Монитор работает на {disp.hz} Гц, а умеет {disp.maxHz} Гц. Поменяй в «Настройках Windows» — это бесплатная плавность,
          никакие настройки игры её не заменят.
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
  const [picked, setPicked] = useState<GamePreset["id"] | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const recommended = m.recommendation?.preset ?? null;
  const choice = picked ?? recommended ?? "balanced";
  const presetIdx = m.presets.findIndex((p) => p.id === choice);
  const preset = presetIdx >= 0 ? m.presets[presetIdx] : null;
  const next = (x: Model["settings"][number]) => (presetIdx >= 0 ? x.presets[presetIdx] : null);
  const changes = m.settings.filter((x) => next(x) !== null && x.current !== next(x)).length;
  const locked = m.running || m.problem !== null;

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
          {m.resolution && <span className="dim"> · в игре {m.resolution}</span>}
        </span>
        {m.running && <span className="small warn">{m.name} запущена</span>}
      </div>

      {!m.found ? (
        <div className="subpanel">
          <span className="small">
            Не нашёл {m.name} на этом ПК. Если игра установлена — запусти её хотя бы раз, зайди в настройки графики и закрой: файл
            настроек появится.
          </span>
        </div>
      ) : (
        <>
          {m.problem && <div className="banner warn">{m.problem}</div>}

          {m.recommendation && (
            <div className="subpanel">
              <span style={{ fontWeight: 600 }}>
                Советуем: <span className="ok">{m.presets.find((p) => p.id === m.recommendation!.preset)?.name}</span>
              </span>
              {m.recommendation.reasons.map((r) => (
                <span key={r} className="small">
                  {r}
                </span>
              ))}
              {m.bench && (
                <span className="small dim">
                  Последний замер: {Math.round(m.bench.avgFps)} FPS, 1% low {Math.round(m.bench.low1Fps)}
                  {m.bench.gpuShare != null && `, видеокарта загружена на ${Math.round(m.bench.gpuShare * 100)}%`} ·{" "}
                  {m.benchFresh ? "с нынешними настройками" : "сделан до их изменения — замерь заново"}
                </span>
              )}
            </div>
          )}

          <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <div className="seg">
              {m.presets.map((p) => (
                <button key={p.id} className={choice === p.id ? "on" : ""} onClick={() => setPicked(p.id)}>
                  {p.name}
                  {p.id === recommended && " ★"}
                </button>
              ))}
            </div>
            {preset && (
              <span className="small">
                {preset.about}
                {m.currentPreset === preset.id && <b> Уже стоит.</b>}
              </span>
            )}
          </div>

          <div className="gs-table">
            <div className="gs-row gs-head">
              <span>Настройка</span>
              <span>Сейчас</span>
              <span>{preset?.name ?? ""}</span>
              <span>Влияние на FPS</span>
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
                  <span className={diff ? "dim" : undefined}>{x.current ?? `своё (${x.currentRaw})`}</span>
                  <span
                    className={diff ? "ok" : "dim"}
                    title={to === null ? "Значение для этого уровня не удалось точно проверить — не трогаем" : undefined}
                  >
                    {to === null ? "не меняем" : diff ? to : "не меняется"}
                  </span>
                  <span className={IMPACT[x.impact].cls}>{IMPACT[x.impact].label}</span>
                </div>
              );
            })}
          </div>

          <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
            <button
              className="btn primary"
              disabled={locked || !preset || changes === 0}
              onClick={() =>
                preset && run(() => onApply(m.key, preset.id), `Готово: «${preset.name}» записан в настройки ${m.name}.`)
              }
            >
              {changes === 0 ? "Уже применено" : `Применить «${preset?.name}» · ${changes} изм.`}
            </button>
            {m.backup && (
              <button
                className="btn ghost"
                disabled={m.running}
                onClick={() => run(() => onRevert(m.key), `Настройки ${m.name} возвращены как были до UpFPS.`)}
                title={m.backup.title}
              >
                Вернуть как было ({when(m.backup.savedAt)})
              </button>
            )}
            {m.running && (
              <span className="small warn">Закрой {m.name}: при выходе игра перезапишет файл своими настройками.</span>
            )}
          </div>

          {done && (
            <div className="banner ok">
              <span>
                {done} Запусти игру и проверь меню графики. Чтобы увидеть разницу в цифрах, сделай замер FPS{" "}
                <button className="link" onClick={() => onNavigate("monitoring")}>
                  в «Мониторинге»
                </button>{" "}
                до и после — в одном и том же месте.
              </span>
            </div>
          )}
          {error && <span className="small warn">{error}</span>}

          {m.notes.map((n) => (
            <span key={n} className="small">
              {n}
            </span>
          ))}
          <span className="small dim">{m.footer}</span>
        </>
      )}
    </section>
  );
}
