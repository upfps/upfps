import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { FPS_NOISE, getPc, type Benchmark, type PcInfo } from "../api";
import { locale, t } from "../i18n";

// Картинка 1200×675 (16:9 — так её целиком показывают Discord и Telegram), рисуем в 2 раза крупнее для чёткости.
const W = 1200;
const H = 675;
const SCALE = 2;
const PAD = 56;

const C = {
  bg: "#0E1013",
  card: "#15181D",
  line: "#23272E",
  accent: "#B8F34A",
  warn: "#FFB547",
  text: "#E8EAED",
  t2: "#C9CDD4",
  t3: "#A3A9B2",
  t4: "#8A9099",
};
const HEAD = '"Unbounded", "Inter", sans-serif';
const BODY = '"Inter", system-ui, sans-serif';
const MONO = '"JetBrains Mono", ui-monospace, monospace';
const BOLT = "M13 2 4 14h7l-1 8 9-12h-7z";

/** «NVIDIA GeForce RTX 4070 SUPER» → «RTX 4070 SUPER». */
export function shortGpu(name: string): string {
  return name
    .replace(/\((R|TM)\)/gi, "")
    .replace(/^NVIDIA\s+/i, "")
    .replace(/^GeForce\s+/i, "")
    .replace(/^AMD\s+/i, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** «AMD Ryzen 7 7800X3D 8-Core Processor» → «Ryzen 7 7800X3D», «12th Gen Intel(R) Core(TM) i5-12400F» → «Core i5-12400F». */
export function shortCpu(name: string): string {
  return name
    .replace(/\((R|TM)\)/gi, "")
    .replace(/\s+\d+-Core Processor.*$/i, "")
    .replace(/\s+CPU\s*@.*$/i, "")
    .replace(/\s+Processor$/i, "")
    .replace(/^\d+(st|nd|rd|th) Gen\s+/i, "")
    .replace(/^(AMD|Intel)\s+/i, "")
    .replace(/\s+/g, " ")
    .trim();
}

function pct(after: number, before: number): number {
  return ((after - before) / before) * 100;
}

function signed(v: number): string {
  const r = Math.round(v);
  return r > 0 ? `+${r}%` : r < 0 ? `−${Math.abs(r)}%` : "0%";
}

/** Что стояло в игре: «Максимум FPS» или свои настройки. «Свои» пишем, только если на другой стороне был уровень UpFPS. */
function settingsNote(own: string | null, other: string | null): string {
  if (own) return ` · ${t("«{preset}»", { preset: t(own) })}`;
  return other ? ` · ${t("свои настройки")}` : "";
}

function fit(g: CanvasRenderingContext2D, text: string, font: (px: number) => string, px: number, max: number): number {
  let size = px;
  g.font = font(size);
  while (size > 14 && g.measureText(text).width > max) {
    size -= 2;
    g.font = font(size);
  }
  return size;
}

function roundRect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath();
  g.roundRect(x, y, w, h, r);
}

/** Рисует карточку «до и после». Шрифты — те же, что в программе. */
export async function drawCard(off: Benchmark, on: Benchmark, pc: PcInfo | null): Promise<HTMLCanvasElement> {
  await Promise.all(
    [`700 40px ${HEAD}`, `500 20px ${HEAD}`, `400 20px ${BODY}`, `600 20px ${BODY}`, `700 40px ${MONO}`, `500 20px ${MONO}`].map(
      (f) => document.fonts.load(f).catch(() => []),
    ),
  );
  const cv = document.createElement("canvas");
  cv.width = W * SCALE;
  cv.height = H * SCALE;
  const g = cv.getContext("2d")!;
  g.scale(SCALE, SCALE);
  g.textBaseline = "alphabetic";

  // Фон и лаймовое свечение в углу.
  g.fillStyle = C.bg;
  g.fillRect(0, 0, W, H);
  const glow = g.createRadialGradient(W - 120, -40, 0, W - 120, -40, 520);
  glow.addColorStop(0, "rgba(184, 243, 74, 0.16)");
  glow.addColorStop(1, "rgba(184, 243, 74, 0)");
  g.fillStyle = glow;
  g.fillRect(0, 0, W, H);

  // Логотип: молния в лаймовом квадрате.
  roundRect(g, PAD, 48, 48, 48, 12);
  g.fillStyle = C.accent;
  g.fill();
  g.save();
  g.translate(PAD + 8.4, 48 + 8.4);
  g.scale(1.3, 1.3);
  g.fillStyle = C.bg;
  g.fill(new Path2D(BOLT));
  g.restore();
  g.font = `700 28px ${HEAD}`;
  g.fillStyle = C.text;
  g.fillText("UpFPS", PAD + 66, 83);

  const date = new Date(Math.max(off.at, on.at)).toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" });
  g.font = `400 20px ${BODY}`;
  g.fillStyle = C.t4;
  g.textAlign = "right";
  g.fillText(date.replace(/\s*г\.$/, ""), W - PAD, 80); // i18n: нет — убираем «г.» из русской даты
  g.textAlign = "left";

  // Игра и компьютер.
  fit(g, on.gameName, (px) => `700 ${px}px ${HEAD}`, 44, W - PAD * 2);
  g.fillStyle = C.text;
  g.fillText(on.gameName, PAD, 170);
  const hw = [
    pc?.gpu && shortGpu(pc.gpu),
    pc?.cpu && shortCpu(pc.cpu),
    pc && pc.width > 0 && `${pc.width}×${pc.height}`,
    pc && pc.hz > 0 && t("{hz} Гц", { hz: pc.hz }),
  ]
    .filter(Boolean)
    .join("  ·  ");
  fit(g, hw, (px) => `400 ${px}px ${BODY}`, 22, W - PAD * 2);
  g.fillStyle = C.t3;
  g.fillText(hw, PAD, 210);

  // Две колонки: до и после.
  const top = 244;
  const colW = (W - PAD * 2 - 48) / 2;
  const colH = 204;
  const max = Math.max(off.avgFps, on.avgFps) * 1.08;
  const column = (x: number, b: Benchmark, title: string, sub: string, accent: boolean) => {
    roundRect(g, x, top, colW, colH, 20);
    g.fillStyle = C.card;
    g.fill();
    g.lineWidth = accent ? 1.5 : 1;
    g.strokeStyle = accent ? "rgba(184, 243, 74, 0.45)" : C.line;
    g.stroke();
    fit(g, title, (px) => `600 ${px}px ${BODY}`, 15, colW - 56);
    g.fillStyle = accent ? C.accent : C.t4;
    g.fillText(title, x + 28, top + 40);
    fit(g, sub, (px) => `400 ${px}px ${BODY}`, 17, colW - 56);
    g.fillStyle = C.t3;
    g.fillText(sub, x + 28, top + 66);
    const value = String(Math.round(b.avgFps));
    g.font = `700 80px ${MONO}`;
    g.fillStyle = accent ? C.accent : C.t2;
    g.fillText(value, x + 26, top + 152);
    const vw = g.measureText(value).width;
    g.font = `600 26px ${BODY}`;
    g.fillStyle = C.t3;
    g.fillText("FPS", x + 26 + vw + 12, top + 152);
    roundRect(g, x + 28, top + 172, colW - 56, 8, 4);
    g.fillStyle = C.line;
    g.fill();
    roundRect(g, x + 28, top + 172, Math.max(8, (colW - 56) * (b.avgFps / max)), 8, 4);
    g.fillStyle = accent ? C.accent : C.t4;
    g.fill();
  };
  column(PAD, off, t("ДО"), `${t("без игрового режима")}${settingsNote(off.preset, on.preset)}`, false);
  column(PAD + colW + 48, on, t("ПОСЛЕ"), `${t("игровой режим UpFPS")}${settingsNote(on.preset, off.preset)}`, true);
  // Стрелка между колонками.
  const ax = PAD + colW + 24;
  const ay = top + colH / 2;
  g.beginPath();
  g.arc(ax, ay, 18, 0, Math.PI * 2);
  g.fillStyle = C.bg;
  g.fill();
  g.strokeStyle = C.line;
  g.lineWidth = 1;
  g.stroke();
  g.strokeStyle = C.t3;
  g.lineWidth = 2;
  g.beginPath();
  g.moveTo(ax - 7, ay);
  g.lineTo(ax + 7, ay);
  g.moveTo(ax + 2, ay - 5);
  g.lineTo(ax + 7, ay);
  g.lineTo(ax + 2, ay + 5);
  g.stroke();

  // Итог: прирост, 1% low, как мерили.
  const avg = pct(on.avgFps, off.avgFps);
  const low = pct(on.low1Fps, off.low1Fps);
  const noise = Math.abs(avg) < FPS_NOISE && Math.abs(low) < FPS_NOISE;
  const sy = top + colH + 52;
  const label = (text: string, x: number) => {
    g.font = `600 15px ${BODY}`;
    g.fillStyle = C.t4;
    g.fillText(text, x, sy);
  };
  label(t("СРЕДНИЙ FPS"), PAD);
  g.font = `700 46px ${MONO}`;
  g.fillStyle = noise ? C.t2 : avg >= FPS_NOISE ? C.accent : avg <= -FPS_NOISE ? C.warn : C.t2;
  const main = noise ? "≈0%" : signed(avg);
  g.fillText(main, PAD, sy + 52);
  if (noise) {
    const mw = g.measureText(main).width;
    const note = t("в пределах погрешности (до {n}%)", { n: FPS_NOISE });
    fit(g, note, (px) => `400 ${px}px ${BODY}`, 17, colW + 24 - mw - 16);
    g.fillStyle = C.t3;
    g.fillText(note, PAD + mw + 16, sy + 46);
  }
  const x2 = PAD + colW + 48;
  label("1% LOW", x2);
  g.font = `700 40px ${MONO}`;
  g.fillStyle = C.text;
  const lows = `${Math.round(off.low1Fps)} → ${Math.round(on.low1Fps)}`;
  g.fillText(lows, x2, sy + 50);
  label(t("ЗАМЕР"), x2 + 300);
  g.font = `500 20px ${MONO}`;
  g.fillStyle = C.t2;
  g.fillText(t("2 × {n} с", { n: Math.round((off.seconds + on.seconds) / 2) }), x2 + 300, sy + 30);
  const how = t("PresentMon, в игре");
  fit(g, how, (px) => `400 ${px}px ${BODY}`, 15, W - PAD - (x2 + 300));
  g.fillStyle = C.t4;
  g.fillText(how, x2 + 300, sy + 52);

  // Подвал.
  g.strokeStyle = C.line;
  g.lineWidth = 1;
  g.beginPath();
  g.moveTo(PAD, H - 64);
  g.lineTo(W - PAD, H - 64);
  g.stroke();
  g.font = `400 17px ${BODY}`;
  g.fillStyle = C.t4;
  g.fillText(t("Бесплатно · без регистрации · открытый код"), PAD, H - 30);
  g.font = `500 19px ${HEAD}`;
  g.fillStyle = C.accent;
  g.textAlign = "right";
  g.fillText("upfps.com", W - PAD, H - 30);
  g.textAlign = "left";
  return cv;
}

const toBlob = (cv: HTMLCanvasElement) =>
  new Promise<Blob>((ok, fail) => cv.toBlob((b) => (b ? ok(b) : fail(new Error(t("не удалось нарисовать")))), "image/png"));

function fileName(b: Benchmark): string {
  const d = new Date(b.at);
  const p = (n: number) => String(n).padStart(2, "0");
  const key = b.gameKey.replace(/[^a-z0-9_-]/gi, "") || "game";
  return `UpFPS-${key}-${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}.png`;
}

/** Окно с картинкой: скопировать в буфер (вставить в Discord / Telegram) или сохранить в «Изображения». */
export function ShareDialog({ off, on, onClose }: { off: Benchmark; on: Benchmark; onClose: () => void }) {
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string; path?: string } | null>(null);

  useEffect(() => {
    let alive = true;
    getPc()
      .catch(() => null)
      .then((pc) => drawCard(off, on, pc))
      .then((cv) => alive && setCanvas(cv))
      .catch((e) => alive && setMsg({ ok: false, text: String(e) }));
    return () => {
      alive = false;
    };
  }, [off, on]);

  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);

  const copy = async () => {
    if (!canvas) return;
    try {
      const bytes = new Uint8Array(await (await toBlob(canvas)).arrayBuffer());
      await invoke("fps_card_copy", bytes);
      setMsg({ ok: true, text: t("Скопировано. Вставь в Discord или Telegram: Ctrl+V.") });
    } catch (e) {
      setMsg({ ok: false, text: t("Не удалось скопировать: {error}. Сохрани картинку и отправь файлом.", { error: String(e) }) });
    }
  };

  const save = async () => {
    if (!canvas) return;
    try {
      const bytes = new Uint8Array(await (await toBlob(canvas)).arrayBuffer());
      const path = await invoke<string>("fps_card_save", bytes, { headers: { "x-name": fileName(on) } });
      setMsg({ ok: true, text: t("Сохранено: {path}", { path }), path });
    } catch (e) {
      setMsg({ ok: false, text: t("Не удалось сохранить: {error}", { error: String(e) }) });
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal card" onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 12 }}>
          <span className="eyebrow accent">{t("Поделиться результатом")}</span>
          <button className="link" onClick={onClose}>
            {t("Закрыть")}
          </button>
        </div>
        {canvas ? (
          <img className="share-preview" src={canvas.toDataURL("image/png")} alt={t("Карточка замера FPS")} />
        ) : (
          <div className="share-preview share-wait small dim">{t("Рисую карточку…")}</div>
        )}
        <span className="small dim">
          {t("На карточке — только твои замеры, без округлений в свою пользу. Разницу меньше {n}% честно пишем как погрешность.", {
            n: FPS_NOISE,
          })}
        </span>
        <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
          <button className="btn primary" disabled={!canvas} onClick={copy}>
            {t("Скопировать картинку")}
          </button>
          <button className="btn" disabled={!canvas} onClick={save}>
            {t("Сохранить в «Изображения»")}
          </button>
          {msg?.path && (
            <button className="btn ghost" onClick={() => revealItemInDir(msg.path!)}>
              {t("Показать в папке")}
            </button>
          )}
        </div>
        {msg && <span className={`small ${msg.ok ? "ok" : "warn"}`}>{msg.text}</span>}
      </div>
    </div>
  );
}
