import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import type { Benchmark } from "../api";
import { locale } from "../i18n";
import { buttonTitle, launch } from "../upfps-challenge/app.mjs";
import "../upfps-challenge/host.css";
import { copyText } from "./SupportDialog";

/** Куда модулю «Бросить вызов» можно уходить из программы: поделиться в Telegram и отправить замер в таблицу игроков. */
const ALLOWED = /^https:\/\/(?:t\.me\/share\/url\?|upfps\.com\/(?:(?:en|es)\/)?results\/#submit=u1\.)/;

/**
 * «Бросить вызов» — карточка под игру с QR-кодом и ссылкой: друг вписывает свой замер, получается таблица до 6 человек.
 * Модуль `upfps-challenge` (свой язык ru/en/es, свои тексты) — из пакета UpFPS-Challenge; сеть не трогает,
 * всё, что знает о замере, лежит в ссылке после «#».
 */
export function ChallengeButton({ before, after }: { before: Benchmark; after: Benchmark }) {
  const [error, setError] = useState("");
  const lang = locale();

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
      });
    } catch (e) {
      setError(String((e as Error).message));
    }
  }

  return (
    <>
      <button type="button" className="btn ghost" onClick={show}>
        {buttonTitle(lang)}
      </button>
      {error && (
        <span className="small warn" role="alert">
          {error}
        </span>
      )}
    </>
  );
}
