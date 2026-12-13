import { useCallback, useEffect, useState } from "react";
import { getSensors, installSensors, uninstallSensors, type SensorsStatus } from "../api";
import { t } from "../i18n";

/** Драйвер датчиков PawnIO: температура процессора. Ставится галочкой в установщике или кнопкой здесь, удаляется кнопкой. */
export function CpuSensorsCard() {
  const [s, setS] = useState<SensorsStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    getSensors()
      .then(setS)
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    refresh();
    const id = window.setInterval(refresh, 5000);
    return () => window.clearInterval(id);
  }, [refresh]);

  const run = (f: () => Promise<SensorsStatus>) => {
    setBusy(true);
    setError(null);
    f()
      .then(setS)
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };

  if (!s) return null;

  return (
    <section className="card" style={{ gap: 10 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 8, flexWrap: "wrap" }}>
        <span style={{ fontWeight: 600, fontSize: 15 }}>{t("Температура процессора")}</span>
        {s.working && s.temp != null && <span className="mono ok">{Math.round(s.temp)}°</span>}
      </div>

      {!s.supported ? (
        <span className="small dim">
          {t("Для этого процессора ({cpu}) температуру пока не читаем.", { cpu: s.cpu ?? t("неизвестный") })}
        </span>
      ) : s.working ? (
        <>
          <span className="small">
            {t("Драйвер датчиков PawnIO{version} работает. UpFPS только читает датчик температуры — ничего в процессоре не меняет.", {
              version: s.version ? ` ${s.version}` : "",
            })}
          </span>
          {s.installedByUs ? (
            <button className="btn ghost self-start" disabled={busy} onClick={() => run(uninstallSensors)}>
              {busy ? t("Удаляю…") : t("Удалить драйвер")}
            </button>
          ) : (
            <span className="small dim">
              {t("PawnIO поставила другая программа (LibreHardwareMonitor, FanControl и т. п.) — UpFPS им просто пользуется и не удаляет.")}
            </span>
          )}
        </>
      ) : (
        <>
          <span className="small">
            {t("Windows не отдаёт температуру процессора без драйвера. UpFPS читает её через PawnIO — открытый драйвер (автор namazso), на который перешли LibreHardwareMonitor и FanControl вместо опасного WinRing0. Он выполняет только подписанные автором модули с закрытым списком действий; UpFPS вызывает лишь чтение датчика.")}
          </span>
          <span className="small dim">
            {t("Античиты: FACEIT не пускал в игру со старыми версиями PawnIO (до 2.1), ставим 2.2.0 — с ней FACEIT работает. Про Vanguard, EAC и BattlEye жалоб не нашли. Удалить драйвер можно здесь же.")}
          </span>
          {s.installed ? (
            <span className="small warn">
              {!s.admin
                ? t("Драйвер установлен, но открыть его может только администратор — запусти UpFPS от администратора.")
                : s.reboot
                  ? t("Драйвер установлен — Windows просит перезагрузить ПК.")
                  : t("Драйвер установлен, но не отвечает. Перезагрузка ПК обычно помогает.")}
            </span>
          ) : (
            <div className="dev-inline">
              <button className="btn self-start" disabled={busy || !s.admin || !s.available} onClick={() => run(installSensors)}>
                {busy ? t("Устанавливаю…") : t("Установить драйвер (3,4 МБ)")}
              </button>
              {!s.admin && <span className="small warn">{t("Нужны права администратора.")}</span>}
              {!s.available && <span className="small warn">{t("Установщик не найден рядом с программой.")}</span>}
            </div>
          )}
          {s.installed && s.installedByUs && (
            <button className="btn ghost self-start" disabled={busy} onClick={() => run(uninstallSensors)}>
              {busy ? t("Удаляю…") : t("Удалить драйвер")}
            </button>
          )}
        </>
      )}
      {error && <span className="small warn">{error}</span>}
    </section>
  );
}
