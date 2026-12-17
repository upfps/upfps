import { invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { applyCs2, applyGame, getCs2, getGames, type GamePreset } from "./api";
import { t } from "./i18n";

/**
 * «Применить после выхода из игры». Дети нажимали «Применить» при запущенной игре и не понимали,
 * почему кнопка серая. Теперь можно нажать сразу: UpFPS ждёт, пока игра закроется (она при выходе
 * перезаписывает свой файл настроек), и только потом пишет уровень — и присылает уведомление.
 * Живёт вне страницы, чтобы ожидание не терялось при переходе в другой раздел.
 */
export type Pending = { key: string; game: string; preset: GamePreset["id"]; presetName: string };
export type Result = { key: string; ok: boolean; text: string; at: number };

type State = { pending: Pending | null; result: Result | null };
let state: State = { pending: null, result: null };
let timer: number | null = null;
const subs = new Set<() => void>();

function set(next: Partial<State>) {
  state = { ...state, ...next };
  subs.forEach((f) => f());
}

export function usePendingApply(): State {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => subs.delete(f);
    },
    () => state,
  );
}

export function scheduleApply(p: Pending) {
  set({ pending: p, result: null });
  if (timer === null) timer = window.setInterval(tick, 3000);
}

export function cancelApply() {
  set({ pending: null });
  stop();
}

function stop() {
  if (timer !== null) window.clearInterval(timer);
  timer = null;
}

let checking = false;

async function tick() {
  const p = state.pending;
  if (!p) return stop();
  if (checking) return;
  checking = true;
  try {
    const running =
      p.key === "cs2" ? (await getCs2()).running : (await getGames()).games.find((g) => g.key === p.key)?.running;
    // Ещё идёт или игру не нашли — ждём дальше; передумали за время проверки — ничего не делаем.
    if (running !== false || state.pending !== p) return;
    set({ pending: null });
    stop();
    try {
      if (p.key === "cs2") await applyCs2(p.preset);
      else await applyGame(p.key, p.preset);
      const text = t("Готово: «{preset}» записан в настройки {game}.", { preset: p.presetName, game: p.game });
      set({ result: { key: p.key, ok: true, text, at: Date.now() } });
      notify(t("Настройки {game} применены", { game: p.game }), t("Уровень «{preset}» записан. Запускай игру и сделай замер FPS, чтобы увидеть разницу.", { preset: p.presetName }));
    } catch (e) {
      const text = t("Не удалось применить настройки {game}: {error}", { game: p.game, error: String(e) });
      set({ result: { key: p.key, ok: false, text, at: Date.now() } });
      notify("UpFPS", text);
    }
  } catch {
    // Не ответил Rust — попробуем на следующем круге.
  } finally {
    checking = false;
  }
}

function notify(title: string, body: string) {
  invoke("toast_notify", { title, body }).catch(() => {});
}
