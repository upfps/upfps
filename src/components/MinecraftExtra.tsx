import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { useState } from "react";
import {
  getMinecraft,
  revertMinecraftGpu,
  revertMinecraftMemory,
  setMinecraftGpu,
  setMinecraftMemory,
  type McBanned,
  type MinecraftStatus,
} from "../api";
import { usePoll } from "../hooks/useLive";

const gb = (mb: number) => `${(mb / 1024).toLocaleString("ru-RU", { maximumFractionDigits: 1 })} ГБ`;

const SODIUM_URL = "https://modrinth.com/mod/sodium";

const HOW: Record<McBanned["kind"], string> = {
  pack: "В игре: Настройки → Пакеты ресурсов → убери пак из правого списка.",
  shader: "В игре: Настройки → Настройки графики → Шейдеры → «Выкл».",
  mod: "Закрой игру и убери файл из папки mods (можно перенести в другую папку).",
};

const KIND: Record<McBanned["kind"], string> = { pack: "ресурспак", shader: "шейдеры", mod: "мод" };

/** Включено то, за что на публичных серверах банят. Сами ничего не меняем — только показываем, где это. */
function BannedWarning({ items }: { items: McBanned[] }) {
  return (
    <div className="banner warn" style={{ flexDirection: "column", alignItems: "stretch", gap: 10 }}>
      <span style={{ fontWeight: 600 }} className="warn">
        За это банят на серверах
      </span>
      <span className="small">
        На FunTime, HolyWorld, ReallyWorld, MineBlaze, SkyBars, Cristalix и VimeWorld за X-ray (в том числе ресурспаком или
        шейдерами), FreeCam, Baritone и чит-клиенты банят — бывает, навсегда. В одиночной игре это не важно. UpFPS
        напомнит, когда Minecraft запустится и при входе на сервер.
      </span>
      {items.map((b) => (
        <div key={b.path + b.name} className="subpanel" style={{ gap: 6 }}>
          <span className="small">
            <b>{b.what}</b> — {KIND[b.kind]} «{b.name}»{b.build && ` · сборка «${b.build}»`}
          </span>
          <span className="small dim">{HOW[b.kind]}</span>
          <div>
            <button className="btn ghost" onClick={() => revealItemInDir(b.path)}>
              Показать в папке
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}

/** Minecraft: то, что не про файл настроек игры, — память в TLauncher, видеокарта на ноутбуке, совет про Sodium. */
export function MinecraftExtra() {
  const [s, setS] = usePoll(getMinecraft, 5000);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (!s?.found) return null;

  const run = async (f: () => Promise<MinecraftStatus>, ok: string) => {
    setDone(null);
    setError(null);
    try {
      setS(await f());
      setDone(ok);
    } catch (e) {
      setError(String(e));
    }
  };

  const m = s.memory;
  const g = s.gpu;
  const busy = s.tlauncherRunning;

  return (
    <section className="card" style={{ gap: 16 }}>
      {s.banned.length > 0 && <BannedWarning items={s.banned} />}
      <span className="eyebrow accent">Minecraft · память и видеокарта</span>
      <span className="small dim">
        {s.tlauncher ? "TLauncher" : "Лаунчер"}
        {s.versions.length > 0 && ` · версии: ${s.versions.join(", ")}`}
        {s.mods > 0 && ` · модов: ${s.mods}`}
      </span>

      {m && (
        <div className="subpanel">
          <span style={{ fontWeight: 600 }}>Память для игры</span>
          <span className="small">
            {m.currentMb == null ? (
              <>{m.launcher} выбирает память сам.</>
            ) : (
              <>
                Игре выделено <b>{gb(m.currentMb)}</b> из {gb(m.totalMb)}.{" "}
                {m.verdict === "high" &&
                  `Столько Minecraft не нужно: ${m.mods >= 100 ? "даже большой сборке модов" : "без модов, с OptiFine или Sodium"} хватает ${gb(m.recommendedMb)}. Лишняя память FPS не прибавляет (Mojang советует не больше половины памяти ПК), а Windows, Discord и браузеру остаётся меньше.`}
                {m.verdict === "low" &&
                  `Это мало${m.mods > 0 ? " для сборки с модами" : ""}: мир будет подгружаться рывками. Советуем ${gb(m.recommendedMb)}.`}
                {m.verdict === "ok" && "Нормально. Больше памяти FPS не прибавит."}
              </>
            )}
          </span>
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
            {m.currentMb !== m.recommendedMb && (
              <button
                className="btn primary"
                disabled={busy}
                onClick={() =>
                  run(() => setMinecraftMemory(m.recommendedMb), `Готово: в ${m.launcher} выделено ${gb(m.recommendedMb)}.`)
                }
              >
                Поставить {gb(m.recommendedMb)}
              </button>
            )}
            {m.changed && (
              <button
                className="btn ghost"
                disabled={busy}
                onClick={() => run(revertMinecraftMemory, "Память в TLauncher возвращена как была.")}
              >
                Вернуть как было
              </button>
            )}
            {busy && <span className="small warn">Закрой TLauncher: при выходе он перезапишет свои настройки.</span>}
          </div>
          <span className="small dim">
            Это настройка «Выделение памяти» в TLauncher, действует со следующего запуска игры. У сборки модов в TLauncher может быть своя память — тогда она задаётся в настройках самой сборки.
          </span>
        </div>
      )}

      {g && (
        <div className="subpanel">
          <span style={{ fontWeight: 600 }}>Видеокарта для Minecraft</span>
          <span className="small">
            В компьютере {g.adapters.length} видеокарты: {g.adapters.join(", ")}. Minecraft на ноутбуках часто запускается на
            встроенной — тогда FPS в разы ниже. Закрепим за ним мощную, как в Windows: Параметры → Дисплей → Графика.
          </span>
          <span className="small dim">
            {g.javas === 0
              ? "Не нашёл Java, на которой запускается игра: запусти Minecraft хотя бы раз."
              : g.set === g.javas
                ? "Закреплено: Minecraft запускается на мощной видеокарте."
                : `Закреплено ${g.set} из ${g.javas}.`}
          </span>
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
            {g.javas > 0 && g.set < g.javas && (
              <button
                className="btn primary"
                onClick={() => run(setMinecraftGpu, "Готово: со следующего запуска Minecraft пойдёт на мощной видеокарте.")}
              >
                Запускать на мощной видеокарте
              </button>
            )}
            {g.changed && (
              <button className="btn ghost" onClick={() => run(revertMinecraftGpu, "Выбор видеокарты возвращён как был.")}>
                Вернуть как было
              </button>
            )}
          </div>
        </div>
      )}

      {!s.sodium && (
        <div className="subpanel">
          <span style={{ fontWeight: 600 }}>Больше всего FPS даёт мод Sodium</span>
          <span className="small">
            Sodium заменяет отрисовку мира — по вики Minecraft, это самый большой прирост FPS. В демонстрации разработчиков на
            встроенной графике Intel — 74 → 239 FPS (их собственный замер, на других ПК меньше). Ставится на версию «Fabric» в
            TLauncher; с OptiFine и сборками на Forge не работает. Шейдеры — через мод Iris. UpFPS его не ставит — только советует:
            качать с официальной страницы.
          </span>
          <div>
            <button className="btn ghost" onClick={() => openUrl(SODIUM_URL)}>
              Sodium на Modrinth
            </button>
          </div>
        </div>
      )}

      {done && <div className="banner ok">{done}</div>}
      {error && <span className="small warn">{error}</span>}
    </section>
  );
}
