import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import type { Benchmark } from "../api";
import { locale } from "../i18n";
import { launch } from "../upfps-challenge/app.mjs";
import { mountSocial } from "../upfps-challenge/social.mjs";
import "../upfps-challenge/host.css";
import { LeaderboardDialog } from "./LeaderboardDialog";
import { copyText } from "./SupportDialog";
import { destinations, openSocial } from "./UpFPSLinks";

/** Куда окну вызова можно уходить из программы: только поделиться в Telegram (в рейтинг — своим окном, без браузера). */
const ALLOWED = /^https:\/\/t\.me\/share\/url\?/;

/**
 * Под итогом замера: «Ну что, меряемся FPS?» — «Бросить вызов» (карточка с QR и ссылкой, таблица друзей до 6 человек)
 * и «Рейтинг» (своё окно LeaderboardDialog: замер уходит на upfps.com одной кнопкой, без почты). Если стало лучше —
 * подсказка «Мне на хлеб?» с крестиком (скрытие — в localStorage).
 * Модуль `upfps-challenge` (свои тексты ru/en/es) — из пакетов UpFPS-Challenge и UpFPS-Social; сеть не трогает,
 * замер лежит в ссылке после «#». Только для двух замеров одной игры одной длительности.
 */
export function ChallengeButton({ before, after }: { before: Benchmark; after: Benchmark }) {
  const [error, setError] = useState("");
  const [ranking, setRanking] = useState<{ alias: string } | null>(null);
  const lang = locale();
  const ref = useRef<HTMLDivElement>(null);

  function show() {
    setError("");
    try {
      launch(before, after, lang, {
        async save(bytes, name) {
          const path = await invoke<string>("fps_card_save", bytes, { headers: { "x-name": name } });
          await revealItemInDir(path).catch(() => {});
        },
        async copy(bytes) {
          await invoke("fps_card_copy", bytes);
        },
        async copyText(text: string) {
          if (!(await copyText(text))) throw Error("clipboard");
        },
        async open(url) {
          if (!ALLOWED.test(url)) throw Error("URL");
          await openUrl(url);
        },
      }, {
        // «В таблицу игроков» в окне вызова: закрываем его и открываем своё окно с ником из карточки.
        publish(board) {
          document.querySelectorAll<HTMLDialogElement>("dialog.ufx-dialog[open]").forEach((d) => d.close());
          setRanking({ alias: board.players[0]?.alias ?? "" });
        },
      });
    } catch (e) {
      setError(String((e as Error).message));
    }
  }
  const open = useRef(show);
  useEffect(() => {
    open.current = show;
  });

  const a = before.avgFps,
    b = after.avgFps,
    loA = before.low1Fps,
    loB = after.low1Fps;
  const same = before.gameKey === after.gameKey && Math.abs(before.seconds - after.seconds) <= 2;
  useEffect(() => {
    if (!ref.current || !same) return;
    try {
      return mountSocial(ref.current, {
        mode: "desktop",
        lang,
        author: destinations,
        open: openSocial,
        challenge: () => open.current(),
        showSubmit: () => setRanking({ alias: "" }),
        run: { before: a, after: b, lowBefore: loA, lowAfter: loB },
      });
    } catch {
      return;
    }
  }, [a, b, loA, loB, lang, same]);

  return (
    <>
      <div ref={ref} hidden={!same} style={{ width: "100%", minWidth: 0 }} />
      {error && (
        <span className="small warn" role="alert">
          {error}
        </span>
      )}
      {ranking && (
        <LeaderboardDialog before={before} after={after} alias={ranking.alias} onClose={() => setRanking(null)} />
      )}
    </>
  );
}
