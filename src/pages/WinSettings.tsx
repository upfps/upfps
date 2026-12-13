import { useState } from "react";
import { getTweaks, revertTweak, setTweak, type Tweak, type TweaksStatus } from "../api";
import { usePoll } from "../hooks/useLive";
import { t } from "../i18n";

function windowsName(build: number): string {
  if (build >= 22000) return t("Windows 11 (сборка {build})", { build });
  if (build > 0) return t("Windows 10 (сборка {build})", { build });
  return "Windows";
}

function TweakRow({ tw, busy, onSet, onRevert }: { tw: Tweak; busy: boolean; onSet: (o: string) => void; onRevert: () => void }) {
  const [picked, setPicked] = useState<string | null>(null);
  const choice = picked ?? tw.current;
  const label = (id: string | null) => tw.options.find((o) => o.id === id)?.label ?? "";
  const disabled = busy || !!tw.locked;

  return (
    <section className="card" style={{ gap: 12 }}>
      <div style={{ display: "flex", justifyContent: "space-between", gap: 12, alignItems: "baseline", flexWrap: "wrap" }}>
        <span style={{ fontWeight: 600, fontSize: 15 }}>{tw.title}</span>
        {tw.recommended === null ? (
          <span className="small dim">{t("Без разницы · сейчас: {value}", { value: tw.currentLabel })}</span>
        ) : tw.ok ? (
          <span className="small ok">{t("Как советуем · {value}", { value: tw.currentLabel })}</span>
        ) : (
          <span className="small warn">{t("Сейчас: {value}", { value: tw.currentLabel })}</span>
        )}
      </div>
      <span className="small">{tw.what}</span>
      <span className="small">
        <b>{t("Что даёт.")}</b> {tw.effect}
      </span>
      <span className="small">
        <b>{t("Совет.")}</b> {tw.reason}
      </span>

      <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
        <div className="seg">
          {tw.options.map((o) => (
            <button key={o.id} className={choice === o.id ? "on" : ""} disabled={disabled} onClick={() => setPicked(o.id)}>
              {o.label}
              {o.id === tw.recommended && " ★"}
            </button>
          ))}
        </div>
        {choice !== null && choice !== tw.current && (
          <button
            className="btn primary"
            disabled={disabled}
            onClick={() => {
              onSet(choice);
              setPicked(null);
            }}
          >
            {t("Поставить «{option}»", { option: label(choice) })}
          </button>
        )}
        {!tw.ok && tw.recommended && choice === tw.current && (
          <button className="btn primary" disabled={disabled} onClick={() => onSet(tw.recommended!)}>
            {t("Как советуем: {option}", { option: label(tw.recommended) })}
          </button>
        )}
        {tw.original !== null && (
          <button className="btn ghost" disabled={disabled} onClick={onRevert}>
            {t("Вернуть как было ({value})", { value: tw.original })}
          </button>
        )}
      </div>
      {tw.locked && <span className="small warn">{tw.locked}</span>}
      {tw.rebootPending && <span className="small warn">{t("Заработает после перезагрузки ПК.")}</span>}
      {tw.reboot && !tw.rebootPending && !tw.locked && <span className="small dim">{t("Меняется после перезагрузки.")}</span>}
    </section>
  );
}

export function WinSettings() {
  const [s, setS] = usePoll<TweaksStatus>(getTweaks, 5000);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async (p: () => Promise<TweaksStatus>) => {
    setBusy(true);
    setError(null);
    try {
      setS(await p());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const todo = s?.items.filter((tw) => !tw.ok && tw.recommended && !tw.locked) ?? [];
  const applyAll = () =>
    run(async () => {
      let last: TweaksStatus | null = null;
      for (const tw of todo) last = await setTweak(tw.id, tw.recommended!);
      return last ?? (await getTweaks());
    });

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Настройки Windows")}</h1>
          <p className="sub">
            {s
              ? t("Только то, что честно влияет на игры. Советы считаются для этого компьютера ({pc}, {windows}): видеокарта, процессор и монитор определяются сами. Любое изменение — по кнопке и возвращается как было.",
                  { pc: s.laptop ? t("ноутбук") : t("настольный ПК"), windows: windowsName(s.windowsBuild) },
                )
              : t("Только то, что честно влияет на игры. Советы считаются для этого компьютера: видеокарта, процессор и монитор определяются сами. Любое изменение — по кнопке и возвращается как было.")}
          </p>
        </div>
      </div>

      {!s ? (
        <span className="skeleton" />
      ) : (
        <>
          <section className="card" style={{ flexDirection: "row", alignItems: "center", gap: 16, flexWrap: "wrap" }}>
            <span style={{ fontWeight: 600 }}>
              {t("Как советуем: {ok} из {total}", { ok: s.items.filter((tw) => tw.ok).length, total: s.items.length })}
            </span>
            {todo.length > 0 && (
              <button className="btn primary" disabled={busy} onClick={applyAll}>
                {t("Поставить все советы ({n})", { n: todo.length })}
              </button>
            )}
            {!s.isAdmin && (
              <span className="small warn">
                {t("Без прав администратора часть настроек не поменять — перезапусти UpFPS от администратора.")}
              </span>
            )}
            {error && <span className="small warn">{error}</span>}
          </section>
          {s.items.map((tw) => (
            <TweakRow
              key={tw.id}
              tw={tw}
              busy={busy}
              onSet={(o) => run(() => setTweak(tw.id, o))}
              onRevert={() => run(() => revertTweak(tw.id))}
            />
          ))}
        </>
      )}
    </main>
  );
}
