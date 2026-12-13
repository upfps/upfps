import { fmtSize, plural, type DriversStatus, type Snapshot, type Tweak } from "../api";
import { t } from "../i18n";
import type { PageId } from "./Sidebar";

/** critical — что-то не работает; fix — даст FPS или стабильность; comfort — для удобства, на FPS не влияет. */
type Tone = "critical" | "fix" | "comfort";

export type ReadyItem = { key: string; tone: Tone; title: string; text: string; page: PageId };

/** «Включено» → «включено», но «60 Гц» и «GPU» не трогаем. */
const lowerFirst = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);

/** Настройки Windows, которые про удобство, а не про FPS. */
const COMFORT_TWEAKS = new Set(["mouseAccel", "accessKeys"]);

type Input = {
  drv: DriversStatus | null;
  tweaks: Tweak[] | null;
  snap: Snapshot | null;
  /** Фоновые программы, которые закроет игровой режим (Stage 1), и сколько памяти они занимают. */
  junk: number;
  junkRam: number;
};

/**
 * Честная проверка по тому, что UpFPS уже знает. Без баллов и процентов: либо «менять нечего»,
 * либо список — что не так и что даст исправление.
 */
export function readiness({ drv, tweaks, snap, junk, junkRam }: Input): { loading: boolean; items: ReadyItem[]; checked: string[] } {
  const items: ReadyItem[] = [];
  const checked: string[] = [];
  const loading = !drv?.scanned || !tweaks || !snap;

  if (drv?.scanned) {
    checked.push(`${drv.total} ${plural(drv.total, "устройство", "устройства", "устройств")}`);
    for (const d of drv.items.filter((i) => !i.hidden && i.level !== "ignore")) {
      items.push({
        key: `drv-${d.id}`,
        tone: d.level === "critical" ? "critical" : "fix",
        title: d.level === "critical" ? d.name : t("Драйвер: {name}", { name: d.name }),
        text: d.text,
        page: "drivers",
      });
    }
  }

  if (tweaks) {
    checked.push(
      t("{n} {settings} Windows", {
        n: tweaks.length,
        settings: plural(tweaks.length, "настройку", "настройки", "настроек"),
      }),
    );
    for (const tw of tweaks) {
      if (tw.rebootPending) {
        items.push({
          key: `reboot-${tw.id}`,
          tone: "fix",
          title: t("Перезагрузи ПК: {what}", { what: lowerFirst(tw.title) }),
          text: t("Изменение уже сделано, но заработает только после перезагрузки."),
          page: "settings",
        });
      } else if (!tw.ok) {
        items.push({
          key: `tweak-${tw.id}`,
          tone: COMFORT_TWEAKS.has(tw.id) ? "comfort" : "fix",
          title: `${tw.title}: ${lowerFirst(tw.currentLabel)}`,
          text: tw.reason || tw.effect,
          page: "settings",
        });
      }
    }
  }

  if (snap) {
    // Греется без нагрузки — плохое охлаждение (в игре 80–90° бывают нормой, особенно у Ryzen 7000).
    const idleHot: string[] = [];
    if (snap.cpuTemp != null && snap.cpuTemp >= 80 && snap.cpuLoad < 20) idleHot.push(t("процессор {n}°", { n: Math.round(snap.cpuTemp) }));
    if (snap.gpuTemp != null && snap.gpuTemp >= 75 && (snap.gpuLoad ?? 0) < 20) idleHot.push(t("видеокарта {n}°", { n: Math.round(snap.gpuTemp) }));
    if (snap.cpuTemp != null || snap.gpuTemp != null) checked.push(t("температуры"));
    if (idleHot.length > 0) {
      items.push({
        key: "hot",
        tone: "fix",
        title: t("Горячо без нагрузки: {list}", { list: idleHot.join(", ") }),
        text: t("Без игры так быть не должно — проверь пыль и вентиляторы. При перегреве частоты сбрасываются, а с ними и FPS."),
        page: "monitoring",
      });
    }
    const ramPct = (snap.ramUsedBytes / snap.ramTotalBytes) * 100;
    checked.push(t("память"));
    if (ramPct >= 85 && junk > 0) {
      items.push({
        key: "ram",
        tone: "fix",
        title: t("Память почти занята: {n}%", { n: Math.round(ramPct) }),
        text: t("Игре может не хватить памяти — будут подлагивания. Фоновые программы занимают {size}: игровой режим закроет их на время игры.",
          { size: fmtSize(junkRam) },
        ),
        page: "processes",
      });
    }
  }

  const order: Record<Tone, number> = { critical: 0, fix: 1, comfort: 2 };
  items.sort((a, b) => order[a.tone] - order[b.tone]);
  return { loading, items, checked };
}

const SHOW = 4;

export function ReadinessCard(props: Input & { onNavigate: (id: PageId) => void }) {
  const { loading, items, checked } = readiness(props);
  const real = items.filter((i) => i.tone !== "comfort");
  const comfort = items.filter((i) => i.tone === "comfort");
  const critical = real.some((i) => i.tone === "critical");

  return (
    <section className="card ready" style={{ flex: "1 1 300px" }}>
      <span className="eyebrow">{t("Готовность ПК")}</span>
      {loading ? (
        <>
          <span className="skeleton" style={{ width: 180, height: 26 }} />
          <span className="small dim">{t("Проверяю драйверы, настройки Windows и температуры…")}</span>
        </>
      ) : real.length === 0 ? (
        <>
          <div className="ready-head">
            <span className="ready-mark ok" aria-hidden>
              ✓
            </span>
            <span className="big-state">{t("Менять нечего")}</span>
          </div>
          <span className="small">
            {t("Драйверы, настройки Windows и температуры в порядке. Больше FPS здесь не выжать — дальше решают настройки самих игр.")}
          </span>
          {comfort.length > 0 && (
            <span className="small dim">
              {t("Для удобства, на FPS не влияет: {list}.", { list: comfort.map((c) => lowerFirst(c.title)).join("; ") })}
            </span>
          )}
          <button className="btn ghost self-start" onClick={() => props.onNavigate("games")}>
            {t("Настройки игр")}
          </button>
        </>
      ) : (
        <>
          <div className="ready-head">
            <span className={`ready-mark ${critical ? "warn" : "fix"}`} aria-hidden>
              !
            </span>
            <span className="big-state">{critical ? t("Есть что исправить") : t("Можно улучшить: {n}", { n: real.length })}</span>
          </div>
          <div className="ready-list">
            {[...real, ...comfort].slice(0, SHOW).map((i) => (
              <button key={i.key} className={`ready-item ${i.tone}`} onClick={() => props.onNavigate(i.page)}>
                <span className="ready-title">{i.title}</span>
                <span className="ready-text">{i.text}</span>
              </button>
            ))}
          </div>
          {items.length > SHOW && (
            <span className="small dim">
              {t("И ещё {n} — в разделах «Драйверы» и «Настройки Windows».", { n: items.length - SHOW })}
            </span>
          )}
        </>
      )}
      {!loading && <span className="small dim">{t("Проверено: {list}.", { list: checked.join(", ") })}</span>}
    </section>
  );
}
