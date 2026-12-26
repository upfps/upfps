import { useEffect, useState, type ReactNode } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { checkUpdate, installUpdate, type UpdateInfo } from "../api";
import { changeLang, getLang, LANGS, t, tk, type Lang } from "../i18n";
import fantomasAvatar from "../assets/fantomas/avatar.webp";
import { UpFPSLinks } from "./UpFPSLinks";
import {
  IconBolt,
  IconChip,
  IconGamepad,
  IconGauge,
  IconHome,
  IconMouse,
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
  | "fps"
  | "devices"
  | "monitoring"
  | "vpn";

// Сначала то, ради чего открывают программу, — в том же порядке, что шаги на главной.
// «processes» — бывшие «Процессы»: теперь это «Игровой режим» (сам режим и фоновые программы).
// `more` — с него начинается «Ещё»: разделы, куда новичку заходить не обязательно.
export const NAV: { id: PageId; title: string; icon: ReactNode; more?: boolean }[] = [
  { id: "home", title: tk("Главная"), icon: <IconHome /> },
  { id: "games", title: tk("Настройки игр"), icon: <IconGamepad /> },
  { id: "fps", title: tk("Замер FPS"), icon: <IconGauge /> },
  { id: "processes", title: tk("Игровой режим"), icon: <IconBolt /> },
  { id: "drivers", title: tk("Драйверы"), icon: <IconChip />, more: true },
  { id: "settings", title: tk("Настройки Windows"), icon: <IconSliders /> },
  { id: "devices", title: tk("Устройства"), icon: <IconMouse /> },
  { id: "monitoring", title: tk("Мониторинг"), icon: <IconPulse /> },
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
    <nav className="nav" aria-label={t("Разделы")}>
      {NAV.map((item) => [
        item.more && (
          <span key={item.id + "-more"} className="nav-group">
            {t("Ещё")}
          </span>
        ),
        <button
          key={item.id}
          className={"nav-item" + (page === item.id ? " active" : "")}
          aria-current={page === item.id ? "page" : undefined}
          onClick={() => onNavigate(item.id)}
        >
          {item.icon}
          {t(item.title)}
        </button>,
      ])}

      <div className="nav-spacer" />

      <button className="nav-promo fx-promo" onClick={() => onNavigate("vpn")}>
        <span className="fx-promo-head">
          <img src={fantomasAvatar} alt="" width={26} height={26} />
          <span className="fx-logo sm">
            FANTOMAS <b>VPN</b>
          </span>
        </span>
        <span style={{ fontSize: 12, color: "#a3b4c7", lineHeight: 1.4 }}>
          {t("Защищённый интернет прямо в UpFPS. Игры идут мимо VPN.")}
        </span>
        <span style={{ fontSize: 12, fontWeight: 700, color: "#73ff24" }}>{t("3 дня бесплатно")} →</span>
      </button>
      {update && (
        <div className="nav-update" title={update.notes ?? undefined}>
          <span>
            {t("Вышла версия")} <b>{update.version}</b>
          </span>
          {updateError && <span className="warn">{updateError}</span>}
          <button className="btn ghost" onClick={install} disabled={installing}>
            {installing ? t("Скачиваю…") : t("Обновить")}
          </button>
        </div>
      )}
      {/* upfps.com и «Поблагодарить автора»: окно только по нажатию, сами ничего не показываем. */}
      <UpFPSLinks />
      <div className="nav-foot">
        <span className="nav-version">{version ? t("Версия {v} · бета", { v: version }) : t("бета")}</span>
        {/* Названия языков — на своём языке, не переводятся. */}
        <select
          className="nav-lang"
          aria-label={t("Язык интерфейса")}
          value={getLang()}
          onChange={(e) => changeLang(e.target.value as Lang).catch(() => {})}
        >
          {LANGS.map((l) => (
            <option key={l.id} value={l.id}>
              {l.name}
            </option>
          ))}
        </select>
      </div>
    </nav>
  );
}
