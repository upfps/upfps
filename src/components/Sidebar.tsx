import { useEffect, useState, type ReactNode } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { checkUpdate, installUpdate, type UpdateInfo } from "../api";
import fantomasAvatar from "../assets/fantomas/avatar.webp";
import {
  IconChip,
  IconGamepad,
  IconHome,
  IconMouse,
  IconProcesses,
  IconPulse,
  IconShield,
  IconSliders,
} from "./Icons";

export type PageId =
  | "home"
  | "processes"
  | "drivers"
  | "settings"
  | "games"
  | "devices"
  | "monitoring"
  | "vpn";

export const NAV: { id: PageId; title: string; icon: ReactNode }[] = [
  { id: "home", title: "Главная", icon: <IconHome /> },
  { id: "processes", title: "Процессы", icon: <IconProcesses /> },
  { id: "drivers", title: "Драйверы", icon: <IconChip /> },
  { id: "settings", title: "Настройки Windows", icon: <IconSliders /> },
  { id: "games", title: "Настройки игр", icon: <IconGamepad /> },
  { id: "devices", title: "Устройства", icon: <IconMouse /> },
  { id: "monitoring", title: "Мониторинг", icon: <IconPulse /> },
  { id: "vpn", title: "VPN", icon: <IconShield /> },
];

type Props = {
  page: PageId;
  onNavigate: (id: PageId) => void;
};

export function Sidebar({ page, onNavigate }: Props) {
  const [version, setVersion] = useState("");

  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [installing, setInstalling] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => setVersion(""));
    // Тихо: через минуту после запуска и потом раз в 6 часов. Окон не показываем — только строка здесь.
    const check = () =>
      checkUpdate()
        .then(setUpdate)
        .catch(() => {});
    const first = setTimeout(check, 60_000);
    const every = setInterval(check, 6 * 3600_000);
    return () => {
      clearTimeout(first);
      clearInterval(every);
    };
  }, []);

  const install = () => {
    setInstalling(true);
    setUpdateError(null);
    installUpdate().catch((e) => {
      setUpdateError(String(e));
      setInstalling(false);
    });
  };

  return (
    <nav className="nav" aria-label="Разделы">
      {NAV.map((item) => (
        <button
          key={item.id}
          className={"nav-item" + (page === item.id ? " active" : "")}
          aria-current={page === item.id ? "page" : undefined}
          onClick={() => onNavigate(item.id)}
        >
          {item.icon}
          {item.title}
        </button>
      ))}

      <div className="nav-spacer" />

      <button className="nav-promo fx-promo" onClick={() => onNavigate("vpn")}>
        <span className="fx-promo-head">
          <img src={fantomasAvatar} alt="" width={26} height={26} />
          <span className="fx-logo sm">
            FANTOMAS <b>VPN</b>
          </span>
        </span>
        <span style={{ fontSize: 12, color: "#a3b4c7", lineHeight: 1.4 }}>
          Защищённый интернет прямо в UpFPS. Игры идут мимо VPN.
        </span>
        <span style={{ fontSize: 12, fontWeight: 700, color: "#73ff24" }}>3 дня бесплатно →</span>
      </button>
      {update && (
        <div className="nav-update" title={update.notes ?? undefined}>
          <span>
            Вышла версия <b>{update.version}</b>
          </span>
          {updateError && <span className="warn">{updateError}</span>}
          <button className="btn ghost" onClick={install} disabled={installing}>
            {installing ? "Скачиваю…" : "Обновить"}
          </button>
        </div>
      )}
      <span className="nav-version">{version ? `Версия ${version} · бета` : "бета"}</span>
    </nav>
  );
}
