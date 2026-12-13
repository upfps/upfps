import { useEffect, useMemo, useRef, useState } from "react";
import {
  autoChecked,
  CATEGORY_TITLE,
  fmtPercent,
  fmtSize,
  killProcesses,
  listNames,
  type Category,
  type KillResult,
  type ProcessGroup,
} from "../api";
import { useProcessList } from "../hooks/useProcessList";
import { IconRefresh } from "../components/Icons";
import { t } from "../i18n";

type Stage = 1 | 2;
type Filter = Category | "all";

const FILTER_ORDER: Category[] = ["junk", "browser", "messenger", "overlay", "peripheral", "launcher", "other"];

export function Processes() {
  const [busy, setBusy] = useState(false);
  const { list, error, refresh } = useProcessList(3000, busy);

  const [stage, setStage] = useState<Stage>(1);
  const [filter, setFilter] = useState<Filter>("all");
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [order, setOrder] = useState<string[]>([]);
  const [result, setResult] = useState<KillResult | null>(null);

  /** Группы, которые уже видели: новым ставим отметку по уровню. */
  const seen = useRef<Set<string>>(new Set());
  /** Группы, где отметку менял сам пользователь: уровень их больше не трогает. */
  const touched = useRef<Set<string>>(new Set());
  const resort = useRef(true);
  const stageRef = useRef<Stage>(stage);
  stageRef.current = stage;

  // Новый снимок: держим порядок строк, отмечаем новые группы.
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
          if (!touched.current.has(g.key) && autoChecked(g, stageRef.current)) next.add(g.key);
        });
        return next;
      });
    }
  }, [list]);

  const byKey = useMemo(() => new Map((list?.groups ?? []).map((g) => [g.key, g])), [list]);
  const rows = useMemo(
    () => order.map((k) => byKey.get(k)).filter((g): g is ProcessGroup => !!g),
    [order, byKey],
  );
  const visibleRows = filter === "all" ? rows : rows.filter((g) => g.category === filter);
  const checkedRows = rows.filter((g) => checked.has(g.key));
  const checkedRam = checkedRows.reduce((s, g) => s + g.ramBytes, 0);
  const heavyCount = rows.filter((g) => g.heavy).length;

  const counts = useMemo(() => {
    const c = new Map<Category, number>();
    rows.forEach((g) => c.set(g.category, (c.get(g.category) ?? 0) + 1));
    return c;
  }, [rows]);

  /** Выбор уровня заново отмечает всё по его правилу, ручные правки сбрасываются. */
  function applyStage(s: Stage) {
    setStage(s);
    touched.current.clear();
    setChecked(new Set(rows.filter((g) => autoChecked(g, s)).map((g) => g.key)));
  }

  function toggle(key: string) {
    touched.current.add(key);
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  function clearAll() {
    rows.forEach((g) => touched.current.add(g.key));
    setChecked(new Set());
  }

  async function closeChecked() {
    const keys = checkedRows.map((g) => g.key);
    if (keys.length === 0) return;
    setBusy(true);
    setResult(null);
    try {
      const r = await killProcesses(keys);
      setResult(r);
      // Если программа запустится снова, отметим её заново по уровню.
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
      setResult({
        killed: 0,
        failed: keys.length,
        freedBytes: 0,
        closedNames: [],
        failedNames: [String(e)],
        accessDenied: false,
      });
    } finally {
      resort.current = true;
      setBusy(false);
    }
  }

  function rescan() {
    resort.current = true;
    refresh();
  }

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Процессы")}</h1>
          <p className="sub">
            {list ? (
              <>
                {t("В списке {n} · тяжёлых сейчас {heavy} · отмечено {checked}", {
                  n: rows.length,
                  heavy: heavyCount,
                  checked: checkedRows.length,
                })}
                {checkedRows.length > 0 && ` (≈ ${fmtSize(checkedRam)})`}
              </>
            ) : (
              t("Сканирую процессы…")
            )}
          </p>
        </div>
        <div style={{ display: "flex", gap: 10 }}>
          <button className="btn" onClick={rescan} disabled={busy}>
            <IconRefresh />
            {t("Обновить список")}
          </button>
          <button className="btn accent" onClick={closeChecked} disabled={busy || checkedRows.length === 0}>
            {busy ? t("Закрываю…") : t("Закрыть отмеченные") + (checkedRows.length ? ` · ${checkedRows.length}` : "")}
          </button>
        </div>
      </div>

      <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 12 }}>
        <div className="seg" role="radiogroup" aria-label={t("Что отмечать")}>
          <button role="radio" aria-checked={stage === 1} className={stage === 1 ? "on" : ""} onClick={() => applyStage(1)}>
            {t("Stage 1 · фоновый мусор")}
          </button>
          <button role="radio" aria-checked={stage === 2} className={stage === 2 ? "on" : ""} onClick={() => applyStage(2)}>
            {t("Stage 2 · ещё браузеры, мессенджеры, оверлеи, периферия")}
          </button>
        </div>
        <button className="btn ghost" onClick={clearAll} disabled={checkedRows.length === 0}>
          {t("Снять отметки")}
        </button>
      </div>

      {result && <ResultBanner result={result} isAdmin={list?.isAdmin ?? false} onClose={() => setResult(null)} />}

      {list && !list.isAdmin && !result?.accessDenied && (
        <p className="small" style={{ margin: 0 }}>
          {t("UpFPS запущена без прав администратора: службы и часть программ закрыть не получится.")}
        </p>
      )}

      {error && (
        <div className="banner warn">
          <span>{t("Не удалось получить список процессов: {error}", { error })}</span>
        </div>
      )}

      <div className="chips">
        <button className={"chip" + (filter === "all" ? " on" : "")} onClick={() => setFilter("all")}>
          {t("Все · {n}", { n: rows.length })}
        </button>
        {FILTER_ORDER.filter((c) => counts.get(c)).map((c) => (
          <button key={c} className={"chip" + (filter === c ? " on" : "")} onClick={() => setFilter(c)}>
            {t(CATEGORY_TITLE[c])} · {counts.get(c)}
          </button>
        ))}
      </div>

      <section className="ptable" aria-label={t("Процессы")}>
        <div className="prow phead">
          <span />
          <span>{t("Программа")}</span>
          <span>{t("Категория")}</span>
          <span className="num">{t("ОЗУ")}</span>
          <span className="num">CPU</span>
        </div>
        {!list &&
          Array.from({ length: 6 }, (_, i) => (
            <div className="prow" key={i}>
              <span />
              <span className="skeleton" style={{ width: 180 }} />
              <span className="skeleton" style={{ width: 80 }} />
              <span className="skeleton num" style={{ width: 50, justifySelf: "end" }} />
              <span className="skeleton num" style={{ width: 36, justifySelf: "end" }} />
            </div>
          ))}
        {visibleRows.map((g) => (
          <label key={g.key} className={"prow" + (g.heavy ? " heavy" : "") + (checked.has(g.key) ? " checked" : "")}>
            <input type="checkbox" checked={checked.has(g.key)} onChange={() => toggle(g.key)} disabled={busy} />
            <span className="pname">
              <span>
                {g.name}
                {g.count > 1 && <span className="dim"> ×{g.count}</span>}
              </span>
              {g.hint && <span className="phint">{g.hint}</span>}
            </span>
            <span>
              <span className={"cat cat-" + g.category}>{t(CATEGORY_TITLE[g.category])}</span>
            </span>
            <span className="num mono">{fmtSize(g.ramBytes)}</span>
            <span className="num mono">{fmtPercent(g.cpu)}</span>
          </label>
        ))}
        {list && visibleRows.length === 0 && (
          <div className="prow empty">
            <span />
            <span className="dim">{t("В этой категории сейчас ничего не запущено")}</span>
          </div>
        )}
      </section>

      <p className="dim" style={{ fontSize: 12, margin: 0, lineHeight: 1.5 }}>
        {t("Системные процессы, античиты (Vanguard, EAC, BattlEye, FACEIT), антивирусы и драйверы в список не попадают и не закрываются. Оранжевым подсвечено то, что сейчас нагружает ПК: CPU больше 5% или ОЗУ больше 800 МБ.")}
      </p>
    </main>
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
