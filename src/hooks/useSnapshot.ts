import { useEffect, useState } from "react";
import { getSnapshot, type Snapshot } from "../api";

/** Опрашивает загрузку CPU и ОЗУ раз в секунду, пока компонент на экране. */
export function useSnapshot(intervalMs = 1000): Snapshot | null {
  const [snap, setSnap] = useState<Snapshot | null>(null);

  useEffect(() => {
    let alive = true;
    const tick = () =>
      getSnapshot()
        .then((s) => alive && setSnap(s))
        .catch(() => {});
    tick();
    const id = window.setInterval(tick, intervalMs);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [intervalMs]);

  return snap;
}
