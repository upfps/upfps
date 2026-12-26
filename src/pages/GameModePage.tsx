import { useEffect, useMemo, useRef, useState } from "react";
import {
  autoChecked,
  fmtPercent,
  fmtSize,
  killProcesses,
  listNames,
  type KillResult,
  type ProcessGroup,
  type ProcessList,
  type Stage,
} from "../api";
import { GameModeCard } from "../components/GameModeCard";
import { useGameMode } from "../hooks/useGameMode";
import { useProcessList } from "../hooks/useProcessList";
import { t } from "../i18n";

/**
 * «Игровой режим» — бывшие «Процессы». Новичку не нужно понимать, что такое процессы:
 * сверху сам режим (что он сделает и когда), ниже — фоновые программы, разложенные по тому,
 * закроет ли их режим. Закрыть вручную тоже можно, но это второстепенно.
 */
export function GameModePage() {
  const gm = useGameMode();
  const [closing, setClosing] = useState(false);
  // Пока режим включается или выключается и пока закрываем вручную, список не дёргаем.
  const { list, error, refresh } = useProcessList(3000, closing || (gm.status?.busy ?? false));
  const stage: Stage = gm.status?.stage ?? 1;

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Игровой режим")}</h1>
          <p className="sub">
            {t("Пока ты играешь, UpFPS закрывает лишние фоновые программы и включает быструю схему питания. После игры всё возвращает как было.")}
          </p>
        </div>
      </div>

      <GameModeCard status={gm.status} error={gm.error} run={gm.run} procs={list} />

      <BackgroundPrograms list={list} error={error} refresh={refresh} stage={stage} closing={closing} setClosing={setClosing} />
    </main>
  );
}

type ListProps = {
  list: ProcessList | null;
  error: string | null;
  refresh: () => void;
  stage: Stage;
  closing: boolean;
  setClosing: (v: boolean) => void;
};

/** Что режим закроет на этом уровне: службы он не трогает (их не вернуть запуском exe). */
const closesInMode = (g: ProcessGroup, stage: Stage) => autoChecked(g, stage) && !g.service;

function BackgroundPrograms({ list, error, refresh, stage, closing, setClosing }: ListProps) {
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [order, setOrder] = useState<string[]>([]);
  const [result, setResult] = useState<KillResult | null>(null);
  const [showRest, setShowRest] = useState(false);

  /** Группы, которые уже видели: новым ставим отметку по уровню. */
  const seen = useRef<Set<string>>(new Set());
  /** Группы, где отметку менял сам пользователь: уровень их больше не трогает. */
  const touched = useRef<Set<string>>(new Set());
  const resort = useRef(true);
  const stageRef = useRef<Stage>(stage);
  stageRef.current = stage;

  // Новый снимок: держим порядок строк (иначе строки прыгают под мышкой), отмечаем новые группы.
  useEffect(() => {
    if (!list) return;
    const keys = list.groups.map((g) => g.key);
    setOrder((prev) => {
      if (resort.current || prev.length === 0) {
        resort.current = false;
        return keys;
      }
      const present = new Set(keys);
      const kept = prev.filter((k) => present.has(k));
      const keptSet = new Set(kept);
      return [...kept, ...keys.filter((k) => !keptSet.has(k))];
    });
    const fresh = list.groups.filter((g) => !seen.current.has(g.key));
    if (fresh.length > 0) {
      fresh.forEach((g) => seen.current.add(g.key));
      setChecked((prev) => {
        const next = new Set(prev);
        fresh.forEach((g) => {
          if (!touched.current.has(g.key) && closesInMode(g, stageRef.current)) next.add(g.key);
        });
        return next;
      });
    }
  }, [list]);

  // Сменили уровень режима — отметки заново по его правилу.
  const firstStage = useRef(true);
  useEffect(() => {
    if (firstStage.current) {
      firstStage.current = false;
      return;
    }
    touched.current.clear();
    setChecked(new Set((list?.groups ?? []).filter((g) => closesInMode(g, stage)).map((g) => g.key)));
    // Только на смену уровня: список меняется раз в 3 с и сбрасывать ручные отметки не должен.
  }, [stage]);

  const byKey = useMemo(() => new Map((list?.groups ?? []).map((g) => [g.key, g])), [list]);
  const rows = order.map((k) => byKey.get(k)).filter((g): g is ProcessGroup => !!g);
  const inMode = rows.filter((g) => closesInMode(g, stage));
  const stage2 = stage === 1 ? rows.filter((g) => g.stage === 2 && !g.service) : [];
  const shown = new Set([...inMode, ...stage2].map((g) => g.key));
  const rest = rows.filter((g) => !shown.has(g.key));
  const checkedRows = rows.filter((g) => checked.has(g.key));
  const checkedRam = checkedRows.reduce((s, g) => s + g.ramBytes, 0);

  function toggle(key: string) {
    touched.current.add(key);
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  async function closeChecked() {
    const keys = checkedRows.map((g) => g.key);
    if (keys.length === 0) return;
    setClosing(true);
    setResult(null);
    try {
      const r = await killProcesses(keys);
      setResult(r);
      // Запустится снова — отметим заново по уровню.
      keys.forEach((k) => {
        seen.current.delete(k);
        touched.current.delete(k);
      });
      setChecked((prev) => {
        const next = new Set(prev);
        keys.forEach((k) => next.delete(k));
        return next;
      });
    } catch (e) {
      setResult({ killed: 0, failed: keys.length, freedBytes: 0, closedNames: [], failedNames: [String(e)], accessDenied: false });
    } finally {
      resort.current = true;
      setClosing(false);
    }
  }

  const row = (g: ProcessGroup) => (
    <label key={g.key} className={"prow simple" + (g.heavy ? " heavy" : "") + (checked.has(g.key) ? " checked" : "")}>
      <input type="checkbox" checked={checked.has(g.key)} onChange={() => toggle(g.key)} disabled={closing} />
      <span className="pname">
        <span>
          {g.name}
          {g.count > 1 && <span className="dim"> ×{g.count}</span>}
          {g.exe.toLowerCase() !== g.name.toLowerCase() && <span className="pexe"> · {g.exe}</span>}
        </span>
        {g.hint && <span className="phint">{g.hint}</span>}
      </span>
      <span className="num">{g.heavy && g.cpu > 5 ? t("процессор {n}", { n: fmtPercent(g.cpu) }) : ""}</span>
      <span className="num mono">{fmtSize(g.ramBytes)}</span>
    </label>
  );

  const section = (title: string, note: string, items: ProcessGroup[]) =>
    items.length > 0 && (
      <div className="pgroup">
        <div className="pgroup-head">
          <b>{title}</b>
          <span className="small dim">{note}</span>
        </div>
        <section className="ptable">{items.map(row)}</section>
      </div>
    );

  return (
    <section className="card" style={{ gap: 16 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12, flexWrap: "wrap" }}>
        <span className="eyebrow accent">{t("Фоновые программы сейчас")}</span>
        <button
          className="link small"
          disabled={closing}
          onClick={() => {
            resort.current = true;
            refresh();
          }}
        >
          {t("Обновить список")}
        </button>
      </div>

      {error && (
        <div className="banner warn">
          <span>{t("Не удалось получить список процессов: {error}", { error })}</span>
        </div>
      )}
      {!list && !error && <span className="skeleton" />}

      {list && (
        <>
          {inMode.length === 0 ? (
            <span className="small">
              {t("Сейчас нечего закрывать: лишних фоновых программ уровня Stage {n} не запущено.", { n: stage })}
            </span>
          ) : (
            section(
              t("Закроет игровой режим"),
              t("Отмечены галочкой. После игры режим откроет их снова."),
              inMode,
            )
          )}
          {section(
            t("Закроет только Stage 2"),
            t("Браузеры, мессенджеры, оверлеи и программы мыши. Нужны в игре — оставь Stage 1."),
            stage2,
          )}
          {rest.length > 0 && (
            <button className="link small self-start" aria-expanded={showRest} onClick={() => setShowRest(!showRest)}>
              {showRest
                ? t("▾ Скрыть остальные программы")
                : t("▸ Остальные программы · {n} — режим их не трогает", { n: rest.length })}
            </button>
          )}
          {showRest && section(t("Остальные программы"), t("Лаунчеры, службы и всё, про что UpFPS не знает. Сам режим их не закрывает."), rest)}

          <div style={{ display: "flex", gap: 12, flexWrap: "wrap", alignItems: "center" }}>
            <button className="btn" onClick={closeChecked} disabled={closing || checkedRows.length === 0}>
              {closing
                ? t("Закрываю…")
                : checkedRows.length > 0
                  ? t("Закрыть отмеченные сейчас · {n} (≈ {size})", { n: checkedRows.length, size: fmtSize(checkedRam) })
                  : t("Закрыть отмеченные сейчас")}
            </button>
            <span className="small dim" style={{ flex: "1 1 260px" }}>
              {t("Закрытые так программы сами не откроются. Удобнее включить игровой режим — он вернёт всё после игры.")}
            </span>
          </div>
        </>
      )}

      {result && <ResultBanner result={result} isAdmin={list?.isAdmin ?? false} onClose={() => setResult(null)} />}
      {list && !list.isAdmin && !result?.accessDenied && (
        <span className="small dim">{t("UpFPS запущена без прав администратора: службы и часть программ закрыть не получится.")}</span>
      )}

      <span className="small dim">
        {t("Системные процессы, античиты (Vanguard, EAC, BattlEye, FACEIT), антивирусы и драйверы в список не попадают и не закрываются. Оранжевая полоска — программа сейчас нагружает ПК: процессор больше 5% или память больше 800 МБ.")}
      </span>
    </section>
  );
}

function ResultBanner({ result, isAdmin, onClose }: { result: KillResult; isAdmin: boolean; onClose: () => void }) {
  const ok = result.failed === 0;
  return (
    <div className={"banner " + (ok ? "ok" : "warn")} role="status">
      <div style={{ display: "flex", flexDirection: "column", gap: 4, flex: 1 }}>
        {result.closedNames.length > 0 ? (
          <span>
            {t("Закрыто: {names} · освобождено ≈ {size}", {
              names: listNames(result.closedNames, 4),
              size: fmtSize(result.freedBytes),
            })}
          </span>
        ) : (
          result.failed === 0 && <span>{t("Отмеченные программы уже были закрыты")}</span>
        )}
        {result.failedNames.length > 0 && (
          <span className="warn">
            {result.accessDenied && !isAdmin
              ? t("Не удалось закрыть: {names}. Нужны права администратора: запусти UpFPS от имени администратора.", {
                  names: listNames(result.failedNames, 4),
                })
              : t("Не удалось закрыть: {names}", { names: listNames(result.failedNames, 4) })}
          </span>
        )}
      </div>
      <button className="win-btn" aria-label={t("Скрыть")} onClick={onClose}>
        ✕
      </button>
    </div>
  );
}
