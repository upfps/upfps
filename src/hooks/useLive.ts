import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  getDevices,
  getDrivers,
  getFps,
  getPing,
  getRgb,
  getVpn,
  type DevicesStatus,
  type DriversStatus,
  type FpsStatus,
  type PingStatus,
  type RgbStatus,
  type VpnStatus,
} from "../api";

/** Начальное значение по команде, дальше — по событию из Rust (фоновый опрос там). */
function useLive<T>(load: () => Promise<T>, event: string): T | null {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let alive = true;
    load()
      .then((v) => alive && setValue(v))
      .catch(() => {});
    const unlisten = listen<T>(event, (e) => alive && setValue(e.payload));
    return () => {
      alive = false;
      unlisten.then((f) => f());
    };
  }, [load, event]);
  return value;
}

/** Пинг до серверов, обновляется раз в 5 секунд. */
export const usePing = () => useLive<PingStatus>(getPing, "ping");

/** Заряд мышей и наушников, обновляется раз в 15–60 секунд. */
export const useDevices = () => useLive<DevicesStatus>(getDevices, "devices");

/** Подсветка (OpenRGB): поиск, устройства, выбранные цвета. */
export const useRgb = () => useLive<RgbStatus>(getRgb, "rgb");

/** Замер FPS: ход замера и сохранённые результаты. */
export const useFps = () => useLive<FpsStatus>(getFps, "fps");

/** Значение, которое перечитываем раз в `ms` (для того, что меняется вне UpFPS: настройки Windows). */
export function usePoll<T>(load: () => Promise<T>, ms: number): [T | null, (v: T) => void] {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let alive = true;
    const tick = () =>
      load()
        .then((v) => alive && setValue(v))
        .catch(() => {});
    tick();
    const id = window.setInterval(tick, ms);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [load, ms]);
  return [value, setValue];
}

/** Драйверы: список устройств, поиск в Windows Update, установка. */
export const useDrivers = () => useLive<DriversStatus>(getDrivers, "drivers");

/** VPN: ключ, серверы, подключение. */
export const useVpn = () => useLive<VpnStatus>(getVpn, "vpn");
