import { invoke } from "@tauri-apps/api/core";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { FPS_NOISE, getPc, type Benchmark, type PcInfo } from "../api";
import { SHARE_URL } from "../config";
import { locale, t } from "../i18n";
import { SupportDialog } from "./SupportDialog";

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

/**
 * Условия замера: игровой режим и что стояло в игре — «Максимум FPS» или свои настройки.
 * «Свои» пишем, только если на другой стороне был уровень UpFPS.
 */
export function setupLabel(b: Benchmark, other?: Benchmark): string {
  const mode = b.gameMode ? t("с игровым режимом") : t("без игрового режима");
  if (b.preset) return `${mode} · ${t("«{preset}»", { preset: t(b.preset) })}`;
  return other?.preset ? `${mode} · ${t("свои настройки")}` : mode;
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

// Шрифты подгружаются кусками по алфавитам: без образца текста браузер грузит только латиницу,
// и первая русская надпись («ДО») рисовалась запасным шрифтом.
const FONT_SAMPLE = "AaZz ÁáÑñ АаДдЯя 0123456789%→×·"; // i18n: нет — образец букв, не текст
const loadFonts = () =>
  Promise.all(
    [`700 40px ${HEAD}`, `500 20px ${HEAD}`, `400 20px ${BODY}`, `600 20px ${BODY}`, `700 40px ${MONO}`, `500 20px ${MONO}`].map(
      (f) => document.fonts.load(f, FONT_SAMPLE).catch(() => []),
    ),
  );

/** Логотип: молния в лаймовом квадрате и «UpFPS». size — сторона квадрата. */
function drawLogo(g: CanvasRenderingContext2D, x: number, y: number, size: number) {
  const s = size / 48;
  roundRect(g, x, y, size, size, 12 * s);
  g.fillStyle = C.accent;
  g.fill();
  g.save();
  g.translate(x + 8.4 * s, y + 8.4 * s);
  g.scale(1.3 * s, 1.3 * s);
  g.fillStyle = C.bg;
  g.fill(new Path2D(BOLT));
  g.restore();
  g.font = `700 ${28 * s}px ${HEAD}`;
  g.fillStyle = C.text;
  g.fillText("UpFPS", x + 66 * s, y + 35 * s);
}

/** «GPU · CPU · 1920×1080 · 165 Гц». */
function hwLine(pc: PcInfo | null): string {
  return [
    pc?.gpu && shortGpu(pc.gpu),
    pc?.cpu && shortCpu(pc.cpu),
    pc && pc.width > 0 && `${pc.width}×${pc.height}`,
    pc && pc.hz > 0 && t("{hz} Гц", { hz: pc.hz }),
  ]
    .filter(Boolean)
    .join("  ·  ");
}

/** Колонка «до» или «после»: подпись, условия, FPS крупно и полоска. k — масштаб (1 — карточка 1200×675). */
function drawColumn(
  g: CanvasRenderingContext2D,
  box: { x: number; y: number; w: number; k: number },
  b: Benchmark,
  title: string,
  sub: string,
  accent: boolean,
  max: number,
) {
  const { x, y, w, k } = box;
  roundRect(g, x, y, w, 204 * k, 20 * k);
  g.fillStyle = C.card;
  g.fill();
  g.lineWidth = accent ? 1.5 * k : k;
  g.strokeStyle = accent ? "rgba(184, 243, 74, 0.45)" : C.line;
  g.stroke();
  fit(g, title, (px) => `600 ${px}px ${BODY}`, 15 * k, w - 56 * k);
  g.fillStyle = accent ? C.accent : C.t4;
  g.fillText(title, x + 28 * k, y + 40 * k);
  fit(g, sub, (px) => `400 ${px}px ${BODY}`, 17 * k, w - 56 * k);
  g.fillStyle = C.t3;
  g.fillText(sub, x + 28 * k, y + 66 * k);
  const value = String(Math.round(b.avgFps));
  g.font = `700 ${80 * k}px ${MONO}`;
  g.fillStyle = accent ? C.accent : C.t2;
  g.fillText(value, x + 26 * k, y + 152 * k);
  const vw = g.measureText(value).width;
  g.font = `600 ${26 * k}px ${BODY}`;
  g.fillStyle = C.t3;
  g.fillText("FPS", x + 26 * k + vw + 12 * k, y + 152 * k);
  roundRect(g, x + 28 * k, y + 172 * k, w - 56 * k, 8 * k, 4 * k);
  g.fillStyle = C.line;
  g.fill();
  roundRect(g, x + 28 * k, y + 172 * k, Math.max(8 * k, (w - 56 * k) * (b.avgFps / max)), 8 * k, 4 * k);
  g.fillStyle = accent ? C.accent : C.t4;
  g.fill();
}

function background(g: CanvasRenderingContext2D, w: number, h: number, glowX: number, radius: number) {
  g.fillStyle = C.bg;
  g.fillRect(0, 0, w, h);
  const glow = g.createRadialGradient(glowX, -40, 0, glowX, -40, radius);
  glow.addColorStop(0, "rgba(184, 243, 74, 0.16)");
  glow.addColorStop(1, "rgba(184, 243, 74, 0)");
  g.fillStyle = glow;
  g.fillRect(0, 0, w, h);
}

const cardDate = (off: Benchmark, on: Benchmark) =>
  new Date(Math.max(off.at, on.at))
    .toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" })
    .replace(/\s*г\.$/, ""); // i18n: нет — убираем «г.» из русской даты

/** Рисует карточку «до и после». Шрифты — те же, что в программе. */
export async function drawCard(off: Benchmark, on: Benchmark, pc: PcInfo | null): Promise<HTMLCanvasElement> {
  await loadFonts();
  const cv = document.createElement("canvas");
  cv.width = W * SCALE;
  cv.height = H * SCALE;
  const g = cv.getContext("2d")!;
  g.scale(SCALE, SCALE);
  g.textBaseline = "alphabetic";

  // Фон и лаймовое свечение в углу.
  background(g, W, H, W - 120, 520);
  drawLogo(g, PAD, 48, 48);

  g.font = `400 20px ${BODY}`;
  g.fillStyle = C.t4;
  g.textAlign = "right";
  g.fillText(cardDate(off, on), W - PAD, 80);
  g.textAlign = "left";

  // Игра и компьютер.
  fit(g, on.gameName, (px) => `700 ${px}px ${HEAD}`, 44, W - PAD * 2);
  g.fillStyle = C.text;
  g.fillText(on.gameName, PAD, 170);
  const hw = hwLine(pc);
  fit(g, hw, (px) => `400 ${px}px ${BODY}`, 22, W - PAD * 2);
  g.fillStyle = C.t3;
  g.fillText(hw, PAD, 210);

  // Две колонки: до и после.
  const top = 244;
  const colW = (W - PAD * 2 - 48) / 2;
  const colH = 204;
  const max = Math.max(off.avgFps, on.avgFps) * 1.08;
  const column = (x: number, b: Benchmark, title: string, sub: string, accent: boolean) =>
    drawColumn(g, { x, y: top, w: colW, k: 1 }, b, title, sub, accent, max);
  column(PAD, off, t("ДО"), setupLabel(off, on), false);
  column(PAD + colW + 48, on, t("ПОСЛЕ"), setupLabel(on, off), true);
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

// Вертикальная картинка 1080×1920 (9:16) — для TikTok и сторис Instagram. Важное держим между 140 и ~1520 px:
// сверху и снизу эти приложения кладут свои надписи и кнопки.
const SW = 1080;
const SH = 1920;
const SPAD = 90;

/** Та же карточка «до и после», только вертикально — для TikTok и сторис. */
export async function drawStory(off: Benchmark, on: Benchmark, pc: PcInfo | null): Promise<HTMLCanvasElement> {
  await loadFonts();
  const cv = document.createElement("canvas");
  cv.width = SW;
  cv.height = SH;
  const g = cv.getContext("2d")!;
  g.textBaseline = "alphabetic";
  background(g, SW, SH, SW - 160, 900);
  drawLogo(g, SPAD, 140, 64);
  g.font = `400 26px ${BODY}`;
  g.fillStyle = C.t4;
  g.textAlign = "right";
  g.fillText(cardDate(off, on), SW - SPAD, 186);
  g.textAlign = "left";

  const inner = SW - SPAD * 2;
  fit(g, on.gameName, (px) => `700 ${px}px ${HEAD}`, 76, inner);
  g.fillStyle = C.text;
  g.fillText(on.gameName, SPAD, 330);
  const hw = hwLine(pc);
  fit(g, hw, (px) => `400 ${px}px ${BODY}`, 30, inner);
  g.fillStyle = C.t3;
  g.fillText(hw, SPAD, 380);

  const k = 1.3;
  const colH = 204 * k;
  const max = Math.max(off.avgFps, on.avgFps) * 1.08;
  const y1 = 430;
  const y2 = y1 + colH + 40;
  drawColumn(g, { x: SPAD, y: y1, w: inner, k }, off, t("ДО"), setupLabel(off, on), false, max);
  drawColumn(g, { x: SPAD, y: y2, w: inner, k }, on, t("ПОСЛЕ"), setupLabel(on, off), true, max);
  // Стрелка вниз между колонками.
  const ax = SW / 2;
  const ay = y1 + colH + 20;
  g.beginPath();
  g.arc(ax, ay, 26, 0, Math.PI * 2);
  g.fillStyle = C.bg;
  g.fill();
  g.strokeStyle = C.line;
  g.lineWidth = 1.5;
  g.stroke();
  g.strokeStyle = C.t3;
  g.lineWidth = 3;
  g.beginPath();
  g.moveTo(ax, ay - 10);
  g.lineTo(ax, ay + 10);
  g.moveTo(ax - 7, ay + 3);
  g.lineTo(ax, ay + 10);
  g.lineTo(ax + 7, ay + 3);
  g.stroke();

  // Итог крупно.
  const avg = pct(on.avgFps, off.avgFps);
  const low = pct(on.low1Fps, off.low1Fps);
  const noise = Math.abs(avg) < FPS_NOISE && Math.abs(low) < FPS_NOISE;
  const sy = y2 + colH + 76;
  const label = (text: string, x: number, y: number) => {
    g.font = `600 24px ${BODY}`;
    g.fillStyle = C.t4;
    g.fillText(text, x, y);
  };
  label(t("СРЕДНИЙ FPS"), SPAD, sy);
  g.font = `700 130px ${MONO}`;
  g.fillStyle = noise ? C.t2 : avg >= FPS_NOISE ? C.accent : avg <= -FPS_NOISE ? C.warn : C.t2;
  g.fillText(noise ? "≈0%" : signed(avg), SPAD - 6, sy + 130);
  if (noise) {
    const note = t("в пределах погрешности (до {n}%)", { n: FPS_NOISE });
    fit(g, note, (px) => `400 ${px}px ${BODY}`, 28, inner);
    g.fillStyle = C.t3;
    g.fillText(note, SPAD, sy + 180);
  }
  const ly = sy + (noise ? 240 : 210);
  label("1% LOW", SPAD, ly);
  g.font = `700 56px ${MONO}`;
  g.fillStyle = C.text;
  g.fillText(`${Math.round(off.low1Fps)} → ${Math.round(on.low1Fps)}`, SPAD, ly + 64);
  const mx = SPAD + inner / 2 + 40;
  label(t("ЗАМЕР"), mx, ly);
  g.font = `500 30px ${MONO}`;
  g.fillStyle = C.t2;
  g.fillText(t("2 × {n} с", { n: Math.round((off.seconds + on.seconds) / 2) }), mx, ly + 42);
  const how = t("PresentMon, в игре");
  fit(g, how, (px) => `400 ${px}px ${BODY}`, 22, SW - SPAD - mx);
  g.fillStyle = C.t4;
  g.fillText(how, mx, ly + 76);

  // Подвал.
  const fy = ly + 120;
  g.strokeStyle = C.line;
  g.lineWidth = 1.5;
  g.beginPath();
  g.moveTo(SPAD, fy);
  g.lineTo(SW - SPAD, fy);
  g.stroke();
  // Подвал по центру: справа поверх картинки TikTok и Instagram кладут кнопки «лайк / поделиться».
  g.textAlign = "center";
  g.font = `500 40px ${HEAD}`;
  g.fillStyle = C.accent;
  g.fillText("upfps.com", SW / 2, fy + 66);
  const tag = t("Бесплатно · без регистрации · открытый код");
  fit(g, tag, (px) => `400 ${px}px ${BODY}`, 26, inner);
  g.fillStyle = C.t4;
  g.fillText(tag, SW / 2, fy + 112);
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

/** Текст, который подставляем в сообщение, когда делятся результатом. */
function shareText(off: Benchmark, on: Benchmark): string {
  const avg = pct(on.avgFps, off.avgFps);
  const low = pct(on.low1Fps, off.low1Fps);
  const result =
    Math.abs(avg) < FPS_NOISE && Math.abs(low) < FPS_NOISE
      ? t("разница в пределах погрешности")
      : [t("средний FPS {v}", { v: signed(avg) }), `1% low ${signed(low)}`].join(", ");
  return t("Мой замер FPS в {game} с UpFPS: {result}. Бесплатно и без рекламы:", { game: on.gameName, result });
}

/** Куда можно отправить: картинку кладём в буфер, открываем мессенджер — остаётся Ctrl+V. */
const TARGETS: { name: string; url: (text: string) => string }[] = [
  {
    name: "Telegram",
    url: (text) => `https://t.me/share/url?url=${encodeURIComponent(SHARE_URL)}&text=${encodeURIComponent(text)}`,
  },
  { name: "Discord", url: () => "https://discord.com/channels/@me" },
  { name: "VK", url: () => "https://vk.com/im" },
];

/**
 * Окно с картинкой: отправить в мессенджер (картинка уже в буфере — Ctrl+V), скопировать
 * или сохранить в «Изображения» (папка сразу открывается с выделенным файлом).
 */
export function ShareDialog({ before, after, onClose }: { before: Benchmark; after: Benchmark; onClose: () => void }) {
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  const [pc, setPc] = useState<PcInfo | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string; path?: string } | null>(null);
  const [supporting, setSupporting] = useState(false);

  useEffect(() => {
    let alive = true;
    getPc()
      .catch(() => null)
      .then((pc) => {
        if (alive) setPc(pc);
        return drawCard(before, after, pc);
      })
      .then((cv) => alive && setCanvas(cv))
      .catch((e) => alive && setMsg({ ok: false, text: String(e) }));
    return () => {
      alive = false;
    };
  }, [before, after]);

  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && !supporting && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose, supporting]);

  const png = async () => new Uint8Array(await (await toBlob(canvas!)).arrayBuffer());

  const copy = async (): Promise<boolean> => {
    if (!canvas) return false;
    try {
      await invoke("fps_card_copy", await png());
      return true;
    } catch (e) {
      setMsg({ ok: false, text: t("Не удалось скопировать: {error}. Сохрани картинку и отправь файлом.", { error: String(e) }) });
      return false;
    }
  };

  const copyOnly = async () => {
    if (await copy()) setMsg({ ok: true, text: t("Скопировано. Вставь в Discord или Telegram: Ctrl+V.") });
  };

  const send = async (target: (typeof TARGETS)[number]) => {
    if (!(await copy())) return;
    try {
      await openUrl(target.url(shareText(before, after)));
      setMsg({ ok: true, text: t("Картинка уже скопирована — в {app} вставь её в сообщение: Ctrl+V.", { app: target.name }) });
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
  };

  const save = async () => {
    if (!canvas) return;
    try {
      const path = await invoke<string>("fps_card_save", await png(), { headers: { "x-name": fileName(after) } });
      setMsg({ ok: true, text: t("Сохранено: {path}", { path }), path });
      // Сразу показываем файл — так видно, что сохранилось и куда.
      revealItemInDir(path).catch(() => {});
    } catch (e) {
      setMsg({ ok: false, text: t("Не удалось сохранить: {error}", { error: String(e) }) });
    }
  };

  // TikTok и Instagram с компьютера картинку из буфера не берут: сохраняем вертикальную в «Изображения»,
  // открываем папку и сайт, а с телефона проще выложить, перекинув картинку себе.
  const story = async (app: "TikTok" | "Instagram") => {
    try {
      const cv = await drawStory(before, after, pc);
      const png = new Uint8Array(await (await toBlob(cv)).arrayBuffer());
      const name = fileName(after).replace(/[.]png$/, "-story.png");
      const path = await invoke<string>("fps_card_save", png, { headers: { "x-name": name } });
      revealItemInDir(path).catch(() => {});
      await openUrl(app === "TikTok" ? "https://www.tiktok.com/upload" : "https://www.instagram.com/");
      setMsg({
        ok: true,
        text: t("Сохранил вертикальную картинку для {app}: {path}. Загрузи её на сайте или перекинь на телефон (например, себе в Telegram, в «Избранное») и выложи оттуда.", {
          app,
          path,
        }),
        path,
      });
    } catch (e) {
      setMsg({ ok: false, text: t("Не удалось сохранить: {error}", { error: String(e) }) });
    }
  };

  const good = pct(after.avgFps, before.avgFps) >= FPS_NOISE || pct(after.low1Fps, before.low1Fps) >= FPS_NOISE;

  return (
    <>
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
          <div className="share-row">
            <span className="small">{t("Отправить:")}</span>
            {TARGETS.map((x) => (
              <button key={x.name} className="btn primary" disabled={!canvas} onClick={() => send(x)}>
                {x.name}
              </button>
            ))}
          </div>
          <div className="share-row">
            <span className="small">{t("Вертикально, для сторис:")}</span>
            {(["TikTok", "Instagram"] as const).map((app) => (
              <button key={app} className="btn" disabled={!canvas} onClick={() => story(app)}>
                {app}
              </button>
            ))}
          </div>
          <div className="share-row">
            <button className="btn" disabled={!canvas} onClick={copyOnly}>
              {t("Скопировать картинку")}
            </button>
            <button className="btn" disabled={!canvas} onClick={save}>
              {t("Сохранить картинку")}
            </button>
            {msg?.path && (
              <button className="btn ghost" onClick={() => revealItemInDir(msg.path!).catch(() => {})}>
                {t("Показать в папке")}
              </button>
            )}
          </div>
          {msg && <span className={`small ${msg.ok ? "ok" : "warn"}`}>{msg.text}</span>}
          {good && (
            <span className="small dim">
              {t("Помогло?")}{" "}
              <button className="link" onClick={() => setSupporting(true)}>
                {t("Поддержать проект")}
              </button>
            </span>
          )}
        </div>
      </div>
      {supporting && <SupportDialog onClose={() => setSupporting(false)} />}
    </>
  );
}
