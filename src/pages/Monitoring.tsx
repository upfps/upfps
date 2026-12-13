import { fmtGb, PING_TARGET, shortGpu } from "../api";
import { CpuSensorsCard } from "../components/CpuSensorsCard";
import { FpsCard } from "../components/FpsCard";
import { useGameMode } from "../hooks/useGameMode";
import { useFps, usePing } from "../hooks/useLive";
import { useSnapshot } from "../hooks/useSnapshot";
import { t } from "../i18n";

export function Monitoring() {
  const fps = useFps();
  const gm = useGameMode();
  const ping = usePing();
  const snap = useSnapshot();
  const ramPct = snap ? Math.round((snap.ramUsedBytes / snap.ramTotalBytes) * 100) : null;
  const worst = Math.max(1, ...(ping?.regions.map((r) => r.ms ?? 0) ?? [0]));

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Мониторинг")}</h1>
          <p className="sub">{t("Замер FPS, пинг до игровых серверов и загрузка ПК")}</p>
        </div>
      </div>

      <FpsCard fps={fps} gm={gm.status} runGameMode={gm.run} />
      {gm.error && <span className="small warn">{gm.error}</span>}

      <div className="row">
        <section className="card" style={{ flex: "1 1 320px", gap: 14 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 8, flexWrap: "wrap" }}>
            <span style={{ fontWeight: 600, fontSize: 15 }}>{t("Пинг")}</span>
            <span className="dim" style={{ fontSize: 12 }}>
              {t(PING_TARGET)} · {t("раз в 5 с")}
            </span>
          </div>
          {!ping ? (
            <span className="skeleton" />
          ) : (
            ping.regions.map((r) => (
              <div key={r.id} className="ping-row">
                <span className={ping.best?.id === r.id ? "ok" : undefined}>{r.name}</span>
                <div className="bar thin">
                  <div style={{ width: r.ms != null ? `${Math.max(4, (r.ms / worst) * 100)}%` : "0%" }} />
                </div>
                <span className="mono">{r.ms != null ? t("{ms} мс", { ms: r.ms }) : <span className="dim">{t("нет ответа")}</span>}</span>
              </div>
            ))
          )}
        </section>

        <section className="card" style={{ flex: "1 1 260px", gap: 16 }}>
          <span style={{ fontWeight: 600, fontSize: 15 }}>{t("Загрузка")}</span>
          <div className="metric">
            <span className="metric-label">{t("Процессор")}</span>
            <span className="metric-value">
              {!snap ? <span className="skeleton" /> : snap.cpuTemp != null ? `${Math.round(snap.cpuTemp)}°` : `${Math.round(snap.cpuLoad)}%`}
            </span>
            <span className="metric-note">
              {snap?.cpuTemp != null
                ? t("загрузка {load}% · температура от датчика", { load: Math.round(snap.cpuLoad) })
                : t("загрузка; для температуры нужен драйвер — ниже")}
            </span>
          </div>
          <div className="metric">
            <span className="metric-label">
              {t("Видеокарта")}
              {snap?.gpuName ? ` · ${shortGpu(snap.gpuName)}` : ""}
            </span>
            <span className="metric-value">
              {!snap ? (
                <span className="skeleton" />
              ) : snap.gpuTemp != null ? (
                `${Math.round(snap.gpuTemp)}°`
              ) : snap.gpuLoad != null ? (
                `${Math.round(snap.gpuLoad)}%`
              ) : (
                "—"
              )}
            </span>
            <span className="metric-note">
              {snap?.gpuTemp != null
                ? t("загрузка {load}% · температура от драйвера", { load: Math.round(snap.gpuLoad ?? 0) })
                : t("загрузка; температуру драйвер не сообщает")}
            </span>
          </div>
          <div className="metric">
            <span className="metric-label">{t("Оперативная память")}</span>
            <span className="metric-value">
              {snap ? (
                t("{used} / {total} ГБ", { used: fmtGb(snap.ramUsedBytes), total: fmtGb(snap.ramTotalBytes, 0) })
              ) : (
                <span className="skeleton" />
              )}
            </span>
            <span className="metric-note">{ramPct !== null ? t("занято {pct}%", { pct: ramPct }) : <span className="skeleton" />}</span>
          </div>
        </section>
      </div>

      <CpuSensorsCard />
    </main>
  );
}
