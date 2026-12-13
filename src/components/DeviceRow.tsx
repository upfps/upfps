import type { ReactNode } from "react";
import { LOW_BATTERY, type Device } from "../api";
import { t } from "../i18n";

/** Подпись под названием: модель, «Пора зарядить», «Заряжается» или «не на связи». */
export function deviceNote(device: Device | undefined, scanned: boolean, missing: string): string {
  if (!device) return scanned ? missing : t("ищу…");
  if (device.charging) return t("Заряжается");
  if (device.asleep) return t("{name} · не на связи", { name: device.name });
  if (device.battery !== null && device.battery <= LOW_BATTERY) return t("Пора зарядить");
  return device.name;
}

/** Строка устройства в попапе трея: название, заряд и полоска (как в макете Tray). */
export function DeviceRow(props: { icon: ReactNode; title: string; device?: Device; scanned: boolean; missing: string }) {
  const { device } = props;
  const battery = device?.battery ?? null;
  const low = battery !== null && battery <= LOW_BATTERY && !device?.charging;
  const color = low ? "var(--warn)" : undefined;
  return (
    <div
      style={{
        background: "var(--card-inner)",
        borderRadius: 12,
        padding: 12,
        display: "flex",
        flexDirection: "column",
        gap: 8,
      }}
    >
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10, color: "var(--text-2)", minWidth: 0 }}>
          {props.icon}
          <div style={{ display: "flex", flexDirection: "column", minWidth: 0 }}>
            <span style={{ fontSize: 13, fontWeight: 600, color: "var(--text)" }}>{props.title}</span>
            <span
              style={{
                fontSize: 11,
                color: color ?? "var(--text-4)",
                whiteSpace: "nowrap",
                overflow: "hidden",
                textOverflow: "ellipsis",
              }}
            >
              {deviceNote(device, props.scanned, props.missing)}
            </span>
          </div>
        </div>
        <span
          className={battery === null ? "mono dim" : "mono"}
          style={{ fontWeight: 700, fontSize: 18, color, opacity: device?.asleep ? 0.6 : 1 }}
        >
          {battery === null ? "—" : `${battery}%`}
        </span>
      </div>
      {battery !== null && (
        <div style={{ height: 4, borderRadius: 2, background: "#2a2e35" }}>
          <div
            style={{
              width: `${battery}%`,
              height: 4,
              borderRadius: 2,
              background: low ? "var(--warn)" : "var(--accent)",
              opacity: device?.asleep ? 0.5 : 1,
            }}
          />
        </div>
      )}
    </div>
  );
}
