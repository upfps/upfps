import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getAutostart, getGameMode, setAutostart, type GameModeStatus } from "../api";

/**
 * Состояние игрового режима. Rust присылает событие `game-mode` при каждом изменении
 * (включили из трея, сам при запуске игры и т. п.), так что все окна видят одно и то же.
 */
export function useGameMode() {
  const [status, setStatus] = useState<GameModeStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    const load = () =>
      getGameMode()
        .then((s) => alive && setStatus(s))
        .catch((e) => alive && setError(String(e)));
    load();
    const unlisten = listen<GameModeStatus>("game-mode", (e) => setStatus(e.payload));
    // Настройки Windows могут поменять и снаружи (например, схему питания) — перечитываем.
    const id = window.setInterval(load, 15000);
    return () => {
      alive = false;
      window.clearInterval(id);
      unlisten.then((f) => f());
    };
  }, []);

  /** Выполняет команду и берёт из ответа новое состояние. */
  const run = useCallback(async (p: Promise<GameModeStatus>) => {
    try {
      setError(null);
      setStatus(await p);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  return { status, error, run };
}

/** Автозапуск с Windows: состояние и переключатель. */
export function useAutostart() {
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    getAutostart().then(setEnabled).catch(() => setEnabled(false));
    const unlisten = listen<boolean>("autostart", (e) => setEnabled(e.payload));
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  const toggle = useCallback(async (on: boolean) => {
    setBusy(true);
    setError(null);
    try {
      setEnabled(await setAutostart(on));
    } catch (e) {
      setError(String(e));
      getAutostart().then(setEnabled).catch(() => {});
    } finally {
      setBusy(false);
    }
  }, []);

  return { enabled, error, busy, toggle };
}
