import { useCallback, useEffect, useRef, useState } from "react";
import { listProcesses, type ProcessList } from "../api";

/**
 * Список процессов с автообновлением. `paused` останавливает опрос
 * (например, пока идёт закрытие).
 */
export function useProcessList(intervalMs: number, paused = false) {
  const [list, setList] = useState<ProcessList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);

  const refresh = useCallback(async () => {
    if (inFlight.current) return null;
    inFlight.current = true;
    try {
      const l = await listProcesses();
      setList(l);
      setError(null);
      return l;
    } catch (e) {
      setError(String(e));
      return null;
    } finally {
      inFlight.current = false;
    }
  }, []);

  useEffect(() => {
    if (paused) return;
    refresh();
    const id = window.setInterval(refresh, intervalMs);
    return () => window.clearInterval(id);
  }, [intervalMs, paused, refresh]);

  return { list, error, refresh };
}
