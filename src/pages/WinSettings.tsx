import { useState } from "react";
import { getTweaks, revertTweak, setTweak, type Tweak, type TweaksStatus } from "../api";
import { usePoll } from "../hooks/useLive";

function windowsName(build: number): string {
  if (build >= 22000) return `Windows 11 (сборка ${build})`;
  if (build > 0) return `Windows 10 (сборка ${build})`;
  return "Windows";
}

function TweakRow({ t, busy, onSet, onRevert }: { t: Tweak; busy: boolean; onSet: (o: string) => void; onRevert: () => void }) {
  const [picked, setPicked] = useState<string | null>(null);
  const choice = picked ?? t.current;
  const label = (id: string | null) => t.options.find((o) => o.id === id)?.label ?? "";
  const disabled = busy || !!t.locked;

  return (
    <section className="card" style={{ gap: 12 }}>
      <div style={{ display: "flex", justifyContent: "space-between", gap: 12, alignItems: "baseline", flexWrap: "wrap" }}>
        <span style={{ fontWeight: 600, fontSize: 15 }}>{t.title}</span>
        {t.recommended === null ? (
          <span className="small dim">Без разницы · сейчас: {t.currentLabel}</span>
        ) : t.ok ? (
          <span className="small ok">Как советуем · {t.currentLabel}</span>
        ) : (
          <span className="small warn">Сейчас: {t.currentLabel}</span>
        )}
      </div>
      <span className="small">{t.what}</span>
      <span className="small">
        <b>Что даёт.</b> {t.effect}
      </span>
      <span className="small">
        <b>Совет.</b> {t.reason}
      </span>

      <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
        <div className="seg">
          {t.options.map((o) => (
            <button key={o.id} className={choice === o.id ? "on" : ""} disabled={disabled} onClick={() => setPicked(o.id)}>
              {o.label}
              {o.id === t.recommended && " ★"}
            </button>
          ))}
        </div>
        {choice !== null && choice !== t.current && (
          <button
            className="btn primary"
            disabled={disabled}
            onClick={() => {
              onSet(choice);
              setPicked(null);
            }}
          >
            Поставить «{label(choice)}»
          </button>
        )}
        {!t.ok && t.recommended && choice === t.current && (
          <button className="btn primary" disabled={disabled} onClick={() => onSet(t.recommended!)}>
            Как советуем: {label(t.recommended)}
          </button>
        )}
        {t.original !== null && (
          <button className="btn ghost" disabled={disabled} onClick={onRevert}>
            Вернуть как было ({t.original})
          </button>
        )}
      </div>
      {t.locked && <span className="small warn">{t.locked}</span>}
      {t.rebootPending && <span className="small warn">Заработает после перезагрузки ПК.</span>}
      {t.reboot && !t.rebootPending && !t.locked && <span className="small dim">Меняется после перезагрузки.</span>}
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

  const todo = s?.items.filter((t) => !t.ok && t.recommended && !t.locked) ?? [];
  const applyAll = () =>
    run(async () => {
      let last: TweaksStatus | null = null;
      for (const t of todo) last = await setTweak(t.id, t.recommended!);
      return last ?? (await getTweaks());
    });

  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">Настройки Windows</h1>
          <p className="sub">
            Только то, что честно влияет на игры. Советы считаются для этого компьютера
            {s && ` (${s.laptop ? "ноутбук" : "настольный ПК"}, ${windowsName(s.windowsBuild)})`}: видеокарта, процессор и монитор
            определяются сами. Любое изменение — по кнопке и возвращается как было.
          </p>
        </div>
      </div>

      {!s ? (
        <span className="skeleton" />
      ) : (
        <>
          <section className="card" style={{ flexDirection: "row", alignItems: "center", gap: 16, flexWrap: "wrap" }}>
            <span style={{ fontWeight: 600 }}>
              Как советуем: {s.items.filter((t) => t.ok).length} из {s.items.length}
            </span>
            {todo.length > 0 && (
              <button className="btn primary" disabled={busy} onClick={applyAll}>
                Поставить все советы ({todo.length})
              </button>
            )}
            {!s.isAdmin && (
              <span className="small warn">Без прав администратора часть настроек не поменять — перезапусти UpFPS от администратора.</span>
            )}
            {error && <span className="small warn">{error}</span>}
          </section>
          {s.items.map((t) => (
            <TweakRow
              key={t.id}
              t={t}
              busy={busy}
              onSet={(o) => run(() => setTweak(t.id, o))}
              onRevert={() => run(() => revertTweak(t.id))}
            />
          ))}
        </>
      )}
    </main>
  );
}
