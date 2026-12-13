import { getCurrentWindow } from "@tauri-apps/api/window";
import { Bolt, IconClose, IconMinimize } from "./Icons";
import { t } from "../i18n";

export function TitleBar() {
  const win = getCurrentWindow();

  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="brand">
        <div className="logo">
          <Bolt />
        </div>
        <span className="brand-name">UpFPS</span>
      </div>
      <div className="win-controls">
        <button className="win-btn" aria-label={t("Свернуть")} onClick={() => win.minimize()}>
          <IconMinimize />
        </button>
        {/* Закрытие прячет окно в трей: программа следит за запуском игр. Выход — из меню трея. */}
        <button className="win-btn close" aria-label={t("Закрыть")} onClick={() => win.hide()}>
          <IconClose />
        </button>
      </div>
    </header>
  );
}
