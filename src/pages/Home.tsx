import type { ReactNode } from "react";
import {
  fmtGb,
  fmtSize,
  getTweaks,
  listNames,
  LOW_BATTERY,
  PING_TARGET,
  plural,
  rescanDevices,
  scanDrivers,
  shortGpu,
  type Device,
  type Tweak,
} from "../api";
import { useSnapshot } from "../hooks/useSnapshot";
import { t } from "../i18n";
import { useProcessList } from "../hooks/useProcessList";
import { useGameMode } from "../hooks/useGameMode";
import { useDevices, useDrivers, usePing, usePoll } from "../hooks/useLive";
import type { PageId } from "../components/Sidebar";
import { GameModeCard } from "../components/GameModeCard";
import { ReadinessCard } from "../components/ReadinessCard";
import { StepsCard } from "../components/StepsCard";
import { IconChip, IconMouse, IconProcesses, IconRefresh, IconSliders } from "../components/Icons";

type Props = { onNavigate: (id: PageId) => void };

function Dash() {
  return <span className="dim">—</span>;
}

function SmallCard(props: {
  icon: ReactNode;
  title: string;
  status: ReactNode;
  text: ReactNode;
  action?: { label: string; onClick: () => void };
}) {
  return (
    <section className="card sm" style={{ flex: "1 1 200px" }}>
      <div className="card-title">
        {props.icon}
        <span>{props.title}</span>
      </div>
      <span className="status-line">{props.status}</span>
      <span className="small">{props.text}</span>
      {props.action && (
        <button className="btn ghost self-start" onClick={props.action.onClick}>
          {props.action.label}
        </button>
      )}
    </section>
  );
}

function Metric({ label, value, note }: { label: string; value: ReactNode; note: ReactNode }) {
  return (
    <div className="metric">
      <span className="metric-label">{label}</span>
      <span className="metric-value">{value}</span>
      <span className="metric-note">{note}</span>
    </div>
  );
}

/** «Схема питания «Сбалансированная», включена запись видео игры в фоне». */
function tweaksText(tweaks: Tweak[]): string {
  const bad = tweaks.filter((tw) => !tw.ok);
  if (bad.length === 0) return t("Частота монитора, питание, игровой режим и остальное — как советуем.");
  return bad.map((tw) => `${tw.title}: ${tw.currentLabel.toLowerCase()}`).join(", ");
}

/** «Logitech G305 — 90%, не на связи». */
function deviceLine(d: Device): string {
  const parts = [d.name];
  if (d.battery !== null) parts.push(`${d.battery}%`);
  if (d.charging) parts.push(t("заряжается"));
  else if (d.asleep) parts.push(t("не на связи"));
  return parts.join(" · ");
}

export function Home({ onNavigate }: Props) {
  const snap = useSnapshot();
  const gm = useGameMode();
  const ping = usePing();
  const devs = useDevices();
  const withBattery = devs?.devices.filter((d) => d.battery !== null) ?? [];
  const lowest = withBattery.reduce<Device | null>((m, d) => (!m || d.battery! < m.battery! ? d : m), null);
  const best = ping?.best ?? null;
  // Пока идёт включение/выключение, список не дёргаем.
  const { list: procs } = useProcessList(5000, gm.status?.busy ?? false);
  const [tweakStatus, setTweakStatus] = usePoll(getTweaks, 15000);
  const drv = useDrivers();
  const drvItems = drv?.items.filter((i) => !i.hidden) ?? [];
  const drvCrit = drvItems.filter((i) => i.level === "critical");
  const drvRec = drvItems.filter((i) => i.level === "recommended");
  const recheck = () => {
    scanDrivers().catch(() => {});
    rescanDevices().catch(() => {});
    getTweaks()
      .then(setTweakStatus)
      .catch(() => {});
  };
  const tweaks = tweakStatus?.items ?? null;
  const badTweaks = tweaks?.filter((tw) => !tw.ok) ?? [];
  // Stage 1 — то, что игровой режим закроет без вопросов.
  const junk = procs?.groups.filter((g) => g.stage === 1) ?? [];
  const junkRam = junk.reduce((s, g) => s + g.ramBytes, 0);
  const ramPct = snap ? Math.round((snap.ramUsedBytes / snap.ramTotalBytes) * 100) : null;

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Готов к игре?")}</h1>
          <p className="sub">{t("Драйверы, фоновые программы, настройки Windows и устройства — на одном экране")}</p>
        </div>
        <button className="btn" onClick={recheck}>
          <IconRefresh />
          {t("Проверить снова")}
        </button>
      </div>

      <StepsCard onNavigate={onNavigate} runningGame={gm.status?.runningGame ?? null} />

      <div className="row">
        <GameModeCard status={gm.status} error={gm.error} run={gm.run} procs={procs} />

        <ReadinessCard
          drv={drv}
          tweaks={tweaks}
          snap={snap}
          junk={junk.length}
          junkRam={junkRam}
          onNavigate={onNavigate}
        />
      </div>

      <div className="row">
        <SmallCard
          icon={<IconChip />}
          title={t("Драйверы")}
          status={
            !drv?.scanned ? (
              <span className="skeleton" />
            ) : drvCrit.length > 0 ? (
              <span className="warn">
                {drvRec.length > 0
                  ? t("Критично: {n} · обновить: {m}", { n: drvCrit.length, m: drvRec.length })
                  : t("Критично: {n}", { n: drvCrit.length })}
              </span>
            ) : drvRec.length > 0 ? (
              <span className="warn">{t("Можно обновить: {n}", { n: drvRec.length })}</span>
            ) : (
              <span className="ok">{t("Всё в порядке")}</span>
            )
          }
          text={
            !drv?.scanned
              ? t("Проверяю устройства…")
              : drvItems.length > 0
                ? listNames([...drvCrit, ...drvRec].map((i) => i.name))
                : t("Проверено {n} {devices}", {
                    n: drv.okCount,
                    devices: plural(drv.okCount, "устройство", "устройства", "устройств"),
                  })
          }
          action={{ label: t("Открыть"), onClick: () => onNavigate("drivers") }}
        />
        <SmallCard
          icon={<IconProcesses />}
          title={t("Фоновые программы")}
          status={
            !procs ? (
              <span className="skeleton" />
            ) : junk.length > 0 ? (
              <span className="warn">
                {junk.length} {plural(junk.length, "лишняя", "лишние", "лишних")} · {fmtSize(junkRam)}
              </span>
            ) : (
              <span className="ok">{t("Лишнего нет")}</span>
            )
          }
          text={
            !procs
              ? t("Сканирую процессы…")
              : junk.length > 0
                ? listNames(junk.map((g) => g.name))
                : t("Фоновый мусор не запущен")
          }
          action={{ label: t("Показать"), onClick: () => onNavigate("processes") }}
        />
        <SmallCard
          icon={<IconSliders />}
          title={t("Настройки Windows")}
          status={
            !tweaks ? (
              <span className="skeleton" />
            ) : badTweaks.length > 0 ? (
              <span className="warn">{t("{n} из {total} можно улучшить", { n: badTweaks.length, total: tweaks.length })}</span>
            ) : (
              <span className="ok">{t("Всё настроено")}</span>
            )
          }
          text={tweaks ? tweaksText(tweaks) : t("Проверяю…")}
          action={{ label: t("Открыть"), onClick: () => onNavigate("settings") }}
        />
        <SmallCard
          icon={<IconMouse />}
          title={t("Устройства")}
          status={
            !devs?.scanned ? (
              <span className="skeleton" />
            ) : lowest ? (
              lowest.battery! <= LOW_BATTERY && !lowest.charging ? (
                <span className="warn">{t("Пора зарядить · {n}%", { n: lowest.battery! })}</span>
              ) : (
                <span className="ok">{t("Заряд {n}%", { n: lowest.battery! })}</span>
              )
            ) : (
              <span className="dim">{t("Не найдено")}</span>
            )
          }
          text={
            !devs?.scanned
              ? t("Ищу мышь и наушники…")
              : withBattery.length > 0
                ? withBattery.map(deviceLine).join("; ")
                : t("Мыши Logitech, беспроводные наушники и Bluetooth-устройства с зарядом не найдены")
          }
          action={{ label: t("Открыть"), onClick: () => onNavigate("devices") }}
        />
      </div>

      <section className="card" style={{ padding: "20px 24px", gap: 16 }}>
        <div style={{ display: "flex", flexWrap: "wrap", justifyContent: "space-between", alignItems: "baseline", gap: 8 }}>
          <span style={{ fontWeight: 600, fontSize: 15 }}>{t("Мониторинг")}</span>
          <span style={{ display: "flex", gap: 16, alignItems: "baseline" }}>
            <span className="dim" style={{ fontSize: 12 }}>
              {t("обновляется каждую секунду")}
            </span>
            <button className="link" onClick={() => onNavigate("monitoring")}>
              {t("Подробнее")}
            </button>
          </span>
        </div>
        <div className="metrics">
          <Metric
            label={t("Процессор")}
            value={!snap ? <span className="skeleton" /> : snap.cpuTemp != null ? `${Math.round(snap.cpuTemp)}°` : `${Math.round(snap.cpuLoad)}%`}
            note={
              !snap
                ? ""
                : snap.cpuTemp != null
                  ? t("загрузка {n}%", { n: Math.round(snap.cpuLoad) })
                  : t("загрузка · температура — в «Мониторинге»")
            }
          />
          <Metric
            label={t("Видеокарта")}
            value={
              !snap ? (
                <span className="skeleton" />
              ) : snap.gpuTemp != null ? (
                `${Math.round(snap.gpuTemp)}°`
              ) : snap.gpuLoad != null ? (
                `${Math.round(snap.gpuLoad)}%`
              ) : (
                <Dash />
              )
            }
            note={
              !snap
                ? ""
                : [
                    snap.gpuTemp != null && snap.gpuLoad != null
                      ? t("загрузка {n}%", { n: Math.round(snap.gpuLoad) })
                      : snap.gpuLoad != null
                        ? t("загрузка")
                        : "",
                    shortGpu(snap.gpuName),
                  ]
                    .filter(Boolean)
                    .join(" · ")
            }
          />
          <Metric
            label={t("Оперативная память")}
            value={
              snap ? (
                t("{used} / {total} ГБ", { used: fmtGb(snap.ramUsedBytes), total: fmtGb(snap.ramTotalBytes, 0) })
              ) : (
                <span className="skeleton" />
              )
            }
            note={ramPct !== null ? t("занято {n}%", { n: ramPct }) : <span className="skeleton" />}
          />
          <Metric
            label={t("Пинг")}
            value={!ping ? <span className="skeleton" /> : best?.ms != null ? t("{n} мс", { n: best.ms }) : <Dash />}
            note={
              <span
                title={ping?.regions
                  .map((r) => `${r.name}: ${r.ms != null ? t("{n} мс", { n: r.ms }) : t("нет ответа")}`)
                  .join("\n")}
              >
                {best ? `${best.name} · ${t(PING_TARGET)}` : `${t("нет ответа")} · ${t(PING_TARGET)}`}
              </span>
            }
          />
        </div>
      </section>
    </main>
  );
}
