import { invoke } from "@tauri-apps/api/core";
import { PING_TARGET, setGameMode } from "../api";
import { useSnapshot } from "../hooks/useSnapshot";
import { useGameMode } from "../hooks/useGameMode";
import { useDevices, usePing } from "../hooks/useLive";
import { DeviceRow } from "../components/DeviceRow";
import { Bolt, IconHeadset, IconMouse } from "../components/Icons";
import { t } from "../i18n";

function Tile({ label, value, title }: { label: string; value: string; title?: string }) {
  return (
    <div
      title={title}
      style={{
        background: "var(--card-inner)",
        borderRadius: 10,
        padding: 10,
        display: "flex",
        flexDirection: "column",
        gap: 2,
      }}
    >
      <span style={{ fontSize: 11, color: "var(--text-4)" }}>{label}</span>
      <span className="mono" style={{ fontWeight: 700, fontSize: 16 }}>
        {value}
      </span>
    </div>
  );
}

export function TrayPopup() {
  const snap = useSnapshot(2000);
  const gm = useGameMode();
  const ping = usePing();
  const devs = useDevices();
  const scanned = devs?.scanned ?? false;
  const mouse = devs?.devices.find((d) => d.kind === "mouse");
  const headset = devs?.devices.find((d) => d.kind === "headset");
  const best = ping?.best ?? null;

  return (
    <div
      style={{
        height: "100vh",
        background: "var(--card)",
        border: "1px solid #2a2e35",
        padding: 16,
        display: "flex",
        flexDirection: "column",
        gap: 16,
      }}
    >
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
        <div className="brand">
          <div className="logo">
            <Bolt />
          </div>
          <span className="brand-name">UpFPS</span>
        </div>
        <label
          className="check"
          style={{ fontSize: 12, gap: 8, color: gm.status?.active ? "var(--accent)" : undefined }}
          title={gm.status?.active ? t("Выключить и вернуть как было") : t("Закрыть фон и включить игровые настройки")}
        >
          <input
            type="checkbox"
            checked={gm.status?.active ?? false}
            disabled={!gm.status || gm.status.busy}
            onChange={(e) => gm.run(setGameMode(e.target.checked))}
          />
          {gm.status?.busy ? (gm.status.active ? t("Возвращаю…") : t("Включаю…")) : t("Игровой режим")}
        </label>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <span className="eyebrow" style={{ fontSize: 10 }}>
          {t("Устройства")}
        </span>
        <DeviceRow icon={<IconMouse />} title={t("Мышь")} device={mouse} scanned={scanned} missing={t("не найдена")} />
        <DeviceRow
          icon={<IconHeadset />}
          title={t("Наушники")}
          device={headset}
          scanned={scanned}
          missing={t("беспроводные не найдены")}
        />
      </div>

      <div style={{ display: "grid", gridTemplateColumns: "repeat(3, minmax(0, 1fr))", gap: 8 }}>
        {/* Температура CPU — если стоит драйвер датчиков, иначе загрузка. */}
        <Tile
          label="CPU"
          value={!snap ? "—" : snap.cpuTemp != null ? `${Math.round(snap.cpuTemp)}°` : `${Math.round(snap.cpuLoad)}%`}
          title={snap?.cpuTemp != null ? t("Загрузка {n}%", { n: Math.round(snap.cpuLoad) }) : t("Загрузка процессора")}
        />
        <Tile
          label={t("ОЗУ")}
          value={snap ? `${Math.round((snap.ramUsedBytes / snap.ramTotalBytes) * 100)}%` : "—"}
        />
        <Tile
          label={t("Пинг")}
          value={best?.ms != null ? t("{n} мс", { n: best.ms }) : "—"}
          title={best ? `${best.name} — ${t(PING_TARGET)}` : t("Нет ответа: {target}", { target: t(PING_TARGET) })}
        />
      </div>

      <button
        className="btn"
        style={{ height: 44, justifyContent: "center", background: "transparent", marginTop: "auto" }}
        onClick={() => invoke("show_main_window")}
      >
        {t("Открыть UpFPS")}
      </button>
    </div>
  );
}
