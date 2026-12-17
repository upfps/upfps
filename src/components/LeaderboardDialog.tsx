import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useMemo, useState } from "react";
import { type Benchmark, leaderboardGpu, leaderboardSubmit } from "../api";
import { SHARE_URL, TELEGRAM_BOT } from "../config";
import { locale, t } from "../i18n";
import { leaderboardRun } from "../upfps-challenge/app.mjs";

const ALIAS_KEY = "upfps.alias";
const ALIAS_RE = /^[\p{L}\p{N}_. -]{1,12}$/u;

function savedAlias(): string {
  try {
    return localStorage.getItem(ALIAS_KEY) ?? "";
  } catch {
    return "";
  }
}

function resultsUrl(lang: string): string {
  return `${SHARE_URL}/${lang === "ru" ? "" : lang + "/"}results/`;
}

function errorText(code: string): string {
  if (code.startsWith("network:")) return t("Не удалось связаться с upfps.com. Проверь интернет и попробуй ещё раз.");
  switch (code) {
    case "rate":
      return t("Слишком часто. Подожди немного и попробуй ещё раз.");
    case "content":
      return t("Убери из ника и отзыва ссылки и контакты.");
    case "alias":
      return t("В нике можно до 12 букв и цифр, пробел, точку, дефис и подчёркивание.");
    case "category":
      return t("Эту игру или длительность пока нельзя добавить в рейтинг.");
    default:
      return t("Сервер не принял замер. Напиши в бот {bot} — разберёмся.", { bot: TELEGRAM_BOT });
  }
}

/**
 * «В рейтинг игроков»: замер уходит на upfps.com одной кнопкой, без почты и без браузера.
 * Отправляем только игру, длительность, FPS и 1% low «до/после», ник, отзыв и тип графики
 * (+ случайный номер установки — его добавляет Rust). Заявку проверяет автор в Telegram.
 */
export function LeaderboardDialog({
  before,
  after,
  alias: startAlias,
  onClose,
}: {
  before: Benchmark;
  after: Benchmark;
  alias?: string;
  onClose: () => void;
}) {
  const lang = locale().slice(0, 2);
  const run = useMemo(() => {
    try {
      return leaderboardRun(before, after);
    } catch {
      return null;
    }
  }, [before, after]);
  const [alias, setAlias] = useState(startAlias || savedAlias());
  const [review, setReview] = useState("");
  const [gpu, setGpu] = useState<string | null>(null);
  const [state, setState] = useState<"edit" | "sending" | "sent">("edit");
  const [error, setError] = useState("");

  useEffect(() => {
    leaderboardGpu()
      .then(setGpu)
      .catch(() => setGpu("none"));
  }, []);
  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);

  const gpuLabel =
    gpu === "igpu"
      ? t("встроенная")
      : gpu === "laptop"
        ? t("ноутбук · дискретная")
        : gpu === "desktop"
          ? t("ПК · дискретная")
          : gpu === null
            ? "…"
            : t("не определилась");
  const pct = (a: number, b: number) => {
    const p = Math.round(((b - a) / a) * 1000) / 10;
    return `${p > 0 ? "+" : ""}${p.toLocaleString(locale())}%`;
  };
  const nick = alias.trim().replace(/ +/g, " ");
  const nickOk = nick === "" || ALIAS_RE.test(nick);

  async function send() {
    if (!run || !nickOk) return;
    setError("");
    setState("sending");
    try {
      await leaderboardSubmit({ ...run, alias: nick, review: review.trim() }, lang);
      try {
        localStorage.setItem(ALIAS_KEY, nick);
      } catch {
        // ник просто не запомнится
      }
      setState("sent");
    } catch (e) {
      setError(errorText(String(e)));
      setState("edit");
    }
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal card support" onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12 }}>
          <span className="eyebrow accent">{t("В рейтинг игроков")}</span>
          <button className="link" onClick={onClose}>
            {t("Закрыть")}
          </button>
        </div>

        {!run ? (
          <span>{t("Эту игру или длительность пока нельзя добавить в рейтинг.")}</span>
        ) : state === "sent" ? (
          <>
            <b className="ok">{t("Отправлено!")}</b>
            <span>{t("Замер появится в рейтинге после проверки — обычно в течение дня.")}</span>
          </>
        ) : (
          <>
            <div className="support-item" style={{ cursor: "default" }}>
              <b>
                {run.game} · {t("{n} с", { n: run.seconds })}
              </b>
              <span>
                {t("Средний FPS")}: {run.before} → {run.after} ({pct(run.before, run.after)})
              </span>
              <span>
                1% low: {run.lowBefore} → {run.lowAfter}
              </span>
              <span className="small dim">
                {t("Графика")}: {gpuLabel}
              </span>
            </div>
            <label style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              <span className="small dim">{t("Ник (можно пусто)")}</span>
              <input
                className="input"
                value={alias}
                maxLength={12}
                onChange={(e) => setAlias(e.target.value)}
                disabled={state === "sending"}
              />
            </label>
            {!nickOk && (
              <span className="small warn">{t("В нике можно до 12 букв и цифр, пробел, точку, дефис и подчёркивание.")}</span>
            )}
            <label style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              <span className="small dim">{t("Отзыв по желанию: что поменял, стало ли плавнее")}</span>
              <textarea
                className="input"
                rows={2}
                maxLength={240}
                value={review}
                onChange={(e) => setReview(e.target.value)}
                disabled={state === "sending"}
                style={{ resize: "vertical" }}
              />
            </label>
            <span className="small dim">
              {t(
                "Уйдут только эти цифры, ник и отзыв. Почта не нужна. Заявку проверяет автор, обычно в течение дня. Новый результат в этой игре заменит твой прошлый.",
              )}
            </span>
            {error && (
              <span className="small warn" role="alert">
                {error}
              </span>
            )}
          </>
        )}

        <div className="share-row">
          {run && state !== "sent" && (
            <button className="btn primary" onClick={send} disabled={state === "sending" || !nickOk}>
              {state === "sending" ? t("Отправляю…") : t("Отправить")}
            </button>
          )}
          <button className="btn ghost" onClick={() => openUrl(resultsUrl(lang)).catch(() => {})}>
            {t("Посмотреть рейтинг")}
          </button>
        </div>
      </div>
    </div>
  );
}
