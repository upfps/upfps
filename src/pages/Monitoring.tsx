import { fmtGb, PING_TARGET, shortGpu } from "../api";
import { CpuSensorsCard } from "../components/CpuSensorsCard";
import { FpsCard } from "../components/FpsCard";
import { useGameMode } from "../hooks/useGameMode";
import { useFps, usePing } from "../hooks/useLive";
import { useSnapshot } from "../hooks/useSnapshot";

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
          <h1 className="h1">Мониторинг</h1>
          <p className="sub">Замер FPS, пинг до игровых серверов и загрузка ПК</p>
        </div>
      </div>

      <FpsCard fps={fps} gm={gm.status} runGameMode={gm.run} />
      {gm.error && <span className="small warn">{gm.error}</span>}

      <div className="row">
        <section className="card" style={{ flex: "1 1 320px", gap: 14 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 8, flexWrap: "wrap" }}>
            <span style={{ fontWeight: 600, fontSize: 15 }}>Пинг</span>
            <span className="dim" style={{ fontSize: 12 }}>
              {PING_TARGET} · раз в 5 с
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
                <span className="mono">{r.ms != null ? `${r.ms} мс` : <span className="dim">нет ответа</span>}</span>
              </div>
            ))
          )}
        </section>

        <section className="card" style={{ flex: "1 1 260px", gap: 16 }}>
          <span style={{ fontWeight: 600, fontSize: 15 }}>Загрузка</span>
          <div className="metric">
            <span className="metric-label">Процессор</span>
            <span className="metric-value">
              {!snap ? <span className="skeleton" /> : snap.cpuTemp != null ? `${Math.round(snap.cpuTemp)}°` : `${Math.round(snap.cpuLoad)}%`}
            </span>
            <span className="metric-note">
              {snap?.cpuTemp != null ? `загрузка ${Math.round(snap.cpuLoad)}% · температура от датчика` : "загрузка; для температуры нужен драйвер — ниже"}
            </span>
          </div>
          <div className="metric">
            <span className="metric-label">Видеокарта{snap?.gpuName ? ` · ${shortGpu(snap.gpuName)}` : ""}</span>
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
              {snap?.gpuTemp != null ? `загрузка ${Math.round(snap.gpuLoad ?? 0)}% · температура от драйвера` : "загрузка; температуру драйвер не сообщает"}
            </span>
          </div>
          <div className="metric">
            <span className="metric-label">Оперативная память</span>
            <span className="metric-value">
              {snap ? `${fmtGb(snap.ramUsedBytes)} / ${fmtGb(snap.ramTotalBytes, 0)} ГБ` : <span className="skeleton" />}
            </span>
            <span className="metric-note">{ramPct !== null ? `занято ${ramPct}%` : <span className="skeleton" />}</span>
          </div>
        </section>
      </div>

      <CpuSensorsCard />
    </main>
  );
}
