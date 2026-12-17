import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { GITHUB_URL, SHARE_URL, SUPPORT_URL, TG_GIFT_USER, USDT_TRC20 } from "../config";
import { t } from "../i18n";

/** Текст в буфер обмена; если WebView не дал доступ к буферу — старым способом через выделение. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  }
}

/**
 * Кнопка «♥ Поблагодарить автора» со своим окном. Окно — только по нажатию, сами ничего не всплываем.
 * `nav` — заметная кнопка в боковом меню, иначе ссылка в строке текста.
 */
export function ThanksButton({ nav = false }: { nav?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button className={nav ? "nav-thanks" : "link"} onClick={() => setOpen(true)}>
        <span className="heart">♥</span> {t("Поблагодарить автора")}
      </button>
      {open && <SupportDialog onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * «Поблагодарить автора» — открывается только по нажатию. Сначала то, что ничего не стоит
 * (звезда, рассказать друзьям), деньги — ниже и только по желанию.
 */
export function SupportDialog({ onClose }: { onClose: () => void }) {
  const [copied, setCopied] = useState<"link" | "usdt" | null>(null);

  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);

  const copy = async (what: "link" | "usdt", text: string) => setCopied((await copyText(text)) ? what : null);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal card support" onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12 }}>
          <span className="eyebrow accent">{t("Поблагодарить автора")}</span>
          <button className="link" onClick={onClose}>
            {t("Закрыть")}
          </button>
        </div>
        <span>
          {t("UpFPS бесплатная, без рекламы и регистрации — и такой останется. Если она помогла, можно помочь в ответ:")}
        </span>
        <div className="support-list">
          <button className="support-item" onClick={() => openUrl(GITHUB_URL)}>
            <b>★ {t("Звезда на GitHub")}</b>
            <span className="small dim">{t("Бесплатно и очень помогает: проект видят больше людей.")}</span>
          </button>
          <button className="support-item" onClick={() => copy("link", SHARE_URL)}>
            <b>↗ {t("Рассказать друзьям")}</b>
            <span className={`small ${copied === "link" ? "ok" : "dim"}`}>
              {copied === "link" ? t("Ссылка скопирована — отправь её другу.") : t("Скопировать ссылку на UpFPS.")}
            </span>
          </button>
          {TG_GIFT_USER && (
            <button className="support-item" onClick={() => openUrl(`https://t.me/${TG_GIFT_USER}`)}>
              <b>🎁 {t("Подарок или звёзды в Telegram")}</b>
              <span className="small dim">
                {t("Откроется профиль автора @{user}: «⋯» → «Отправить подарок».", { user: TG_GIFT_USER })}
              </span>
            </button>
          )}
          {USDT_TRC20 && (
            <div className="support-item static">
              <b>₮ {t("USDT (сеть TRON, TRC20)")}</b>
              <span className="mono wallet">{USDT_TRC20}</span>
              <span style={{ display: "flex", gap: 10, alignItems: "center", flexWrap: "wrap" }}>
                <button className="btn ghost" onClick={() => copy("usdt", USDT_TRC20)}>
                  {copied === "usdt" ? t("Адрес скопирован") : t("Скопировать адрес")}
                </button>
                <span className="small warn">{t("Только сеть TRON (TRC20): из другой сети перевод потеряется.")}</span>
              </span>
            </div>
          )}
          {SUPPORT_URL && (
            <button className="support-item" onClick={() => openUrl(SUPPORT_URL)}>
              <b>● {t("Скинуть монету автору")}</b>
              <span className="small dim">{t("Картой, любая сумма.")}</span>
            </button>
          )}
        </div>
        <span className="small dim">{t("Любая сумма, по желанию. Функций за это не прибавится — они и так все бесплатные.")}</span>
      </div>
    </div>
  );
}
