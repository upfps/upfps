import { useState, type ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  VPN_BOT,
  VPN_CHANNEL,
  VPN_FULL_NAME,
  VPN_LINKS,
  VPN_PLANS,
  VPN_RESERVE_BOT,
  VPN_SITE,
  VPN_SITE_LABEL,
} from "../config";
import {
  plural,
  vpnCheck,
  vpnConfigure,
  vpnConnect,
  vpnDisconnect,
  vpnForget,
  vpnRefresh,
  vpnSetLink,
  type VpnMode,
  type VpnStatus,
} from "../api";
import { useVpn } from "../hooks/useLive";
import { locale, t, tk } from "../i18n";
import avatar from "../assets/fantomas/avatar.webp";
import hero from "../assets/fantomas/hero.webp";

// Тексты — как на fantomas.store, в тех же формулировках, что сайт и канал.

// Подписи в константах — tk(), перевод при выводе: t(значение, { bot, reserve, channel }).
const STEPS = [
  { title: tk("Открой бота"), text: tk("Перейди в {bot} и нажми «Старт» — 3 дня и 15 ГБ придут сразу, без оплаты.") },
  { title: tk("Скопируй ключ"), text: tk("В боте открой «Моя подписка» и нажми на ссылку — она скопируется.") },
  { title: tk("Вставь в UpFPS"), text: tk("В поле «Подключение» выше — и нажми «Включить VPN».") },
];

const FAQ = [
  {
    q: tk("Как работает пробный период?"),
    a: tk("Открой бота и нажми «Старт» — 3 дня и 15 ГБ придут сразу. Без оплаты и без карты."),
  },
  {
    q: tk("Сколько устройств можно подключить?"),
    a: tk("В «Персональном» — 2, в «Комфорте» — 3, в «Семейном» и «Бизнесе» — без лимита. Лишние отключаются в боте: «Мои устройства»."),
  },
  {
    q: tk("VPN снизит пинг?"),
    a: tk("Нет: трафик идёт через лишний сервер. Поэтому игры в UpFPS идут мимо VPN, и пинг в них как без него."),
  },
  {
    q: tk("Что UpFPS меняет в Windows?"),
    a: tk("«Только программы» — настройку прокси Windows; при выключении VPN или выходе из UpFPS она возвращается как была. «Весь компьютер» — временный сетевой адаптер, он пропадает при выключении."),
  },
  {
    q: tk("Куда уходит ключ?"),
    a: tk("Ключ хранится только на этом ПК и отправляется только на сервер подписки. Какие сайты ты открываешь, UpFPS не записывает."),
  },
  {
    q: tk("Что если бот станет недоступен?"),
    a: tk("VPN в UpFPS продолжит работать. Нажми «Старт» в запасном боте {reserve} и подпишись на канал {channel} — там всегда актуальный адрес."),
  },
];

const MODES: { id: VpnMode; title: string; badge?: string; lines: string[] }[] = [
  {
    id: "proxy",
    title: tk("Только программы"),
    badge: tk("советуем"),
    lines: [
      tk("Через VPN идут браузеры, Discord и другие программы, которые берут настройки интернета из Windows."),
      tk("Игры работают напрямую, как без VPN, — пинг не меняется."),
    ],
  },
  {
    id: "tun",
    title: tk("Весь компьютер"),
    lines: [
      tk("Через VPN идёт всё: любые программы, даже те, что не слушаются настроек Windows."),
      tk("Игры можно пустить мимо VPN — галочка ниже."),
    ],
  },
];

const fmtTime = (ms: number) => new Date(ms).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
const fmtDate = (ms: number) => new Date(ms).toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" });

function ago(ms: number): string {
  const min = Math.floor((Date.now() - ms) / 60000);
  if (min < 1) return t("только что");
  if (min < 60) return t("{n} мин назад", { n: min });
  const h = Math.floor(min / 60);
  return h < 48 ? t("{n} ч назад", { n: h }) : t("{n} дн назад", { n: Math.floor(h / 24) });
}

const modeTitle = (m: VpnMode) => t(MODES.find((x) => x.id === m)!.title);
const open = (url: string) => () => openUrl(url);

const TgIcon = ({ color = "currentColor" }: { color?: string }) => (
  <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth={2.2} aria-hidden="true">
    <path d="m21 4-18 7 6 2 2 6 3-4 5 4z" />
    <path d="m9 13 8-6" />
  </svg>
);

const icon = (d: ReactNode) => (
  <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.9} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {d}
  </svg>
);

const BENEFITS = [
  {
    icon: icon(<path d="M13 2 4 14h7l-1 8 9-12h-7z" />),
    title: tk("Быстро и стабильно"),
    text: tk("Серверы в Европе и российский узел для стабильной связи."),
  },
  {
    icon: icon(
      <>
        <path d="M3 10h18L12 4z" />
        <path d="M5 10v8M9.5 10v8M14.5 10v8M19 10v8M3 20h18" />
      </>,
    ),
    title: tk("Банки без выключения VPN"),
    text: tk("Госуслуги и банки открываются как обычно."),
  },
  {
    icon: icon(
      <>
        <rect x="2" y="4" width="14" height="10" rx="1.5" />
        <path d="M6 18h6" />
        <rect x="17" y="8" width="5" height="12" rx="1.2" />
      </>,
    ),
    title: tk("Устройства под контролем"),
    text: tk("Видишь все и отключаешь лишние в один тап."),
  },
  {
    icon: icon(
      <>
        <path d="M6 11h4M8 9v4" />
        <circle cx="15.5" cy="12" r="0.6" fill="currentColor" />
        <circle cx="17.5" cy="10" r="0.6" fill="currentColor" />
        <path d="M7.5 6h9A5.5 5.5 0 0 1 22 11.5v.5a4 4 0 0 1-7.2 2.4L14 13.5h-4l-.8.9A4 4 0 0 1 2 12v-.5A5.5 5.5 0 0 1 7.5 6z" />
      </>,
    ),
    title: tk("Игры мимо VPN"),
    text: tk("UpFPS пускает игры напрямую — пинг как без VPN."),
  },
];

/** Ввод ключа: пока ключа нет. */
function LinkForm({ s, busy, run }: { s: VpnStatus; busy: boolean; run: (f: () => Promise<unknown>) => void }) {
  const [link, setLink] = useState("");
  const save = () => link.trim() && run(() => vpnSetLink(link));
  return (
    <>
      <span className="small">
        {t("Вставь ключ из бота — ссылку из «Моя подписка», она начинается с")} <span className="mono">https://</span>.
      </span>
      <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
        <input
          className="input"
          style={{ flex: "1 1 320px" }}
          placeholder="https://…"
          value={link}
          spellCheck={false}
          disabled={busy || s.fetching}
          onChange={(e) => setLink(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && save()}
        />
        <button className="btn" disabled={busy || s.fetching || !link.trim()} onClick={save}>
          {s.fetching ? t("Загружаю серверы…") : t("Сохранить ключ")}
        </button>
      </div>
      <div style={{ display: "flex", alignItems: "center", gap: 12, flexWrap: "wrap" }}>
        <span className="small dim">{t("Нет ключа?")}</span>
        <button className="fx-btn ghost sm" onClick={open(VPN_LINKS.bot)}>
          <TgIcon /> {t("Получить 3 дня бесплатно")}
        </button>
      </div>
    </>
  );
}

/** Состояние, кнопка вкл/выкл, сервер, режим. */
function Connection({ s, busy, run }: { s: VpnStatus; busy: boolean; run: (f: () => Promise<unknown>) => void }) {
  const on = s.phase === "on";
  const connecting = s.phase === "connecting";
  const needAdmin = s.mode === "tun" && !s.isAdmin;
  const expired = s.expire !== null && s.expire < Date.now();
  const expiresSoon = s.expire !== null && !expired && s.expire - Date.now() < 3 * 86400000;
  const configure = (patch: Partial<{ mode: VpnMode; gamesDirect: boolean; server: string | null }>) =>
    run(() =>
      vpnConfigure(
        patch.mode ?? s.mode,
        patch.gamesDirect ?? s.gamesDirect,
        "server" in patch ? (patch.server ?? null) : s.server,
      ),
    );
  // Имя первого сервера приходит из подписки — сравниваем как есть.
  const autoSelect = (s.servers[0] ?? "").includes("Автовыбор"); // i18n: нет

  return (
    <>
      <div style={{ display: "flex", alignItems: "center", gap: 20, flexWrap: "wrap" }}>
        <div style={{ display: "flex", flexDirection: "column", gap: 6, flex: "1 1 300px" }}>
          <span className={"eyebrow" + (on ? " ok" : "")}>{on ? t("Включён") : connecting ? t("Подключаюсь") : t("Выключен")}</span>
          <span className={"fx-state" + (on ? " on" : "")}>
            {on ? t("VPN работает") : connecting ? t("Подключаюсь…") : t("VPN выключен")}
          </span>
          {on && s.activeMode && (
            <span className="small">
              {t(s.activeServer ?? "")} · {modeTitle(s.activeMode)} · {t("с {time}", { time: fmtTime(s.connectedAt) })}
            </span>
          )}
          {on && s.check && s.check.ok && (
            <span className="small ok">{t("Интернет через VPN есть · ответ за {ms} мс", { ms: s.check.ms })}</span>
          )}
          {on && s.check && !s.check.ok && (
            <span className="small warn">
              {t("Через VPN нет ответа ({error}). Попробуй другой сервер.", { error: s.check.error ?? "" })}{" "}
              <button className="link" disabled={busy} onClick={() => run(vpnCheck)}>
                {t("Проверить ещё раз")}
              </button>
            </span>
          )}
        </div>
        {on || connecting ? (
          <button className="btn" style={{ height: 52, padding: "0 24px" }} disabled={busy || connecting} onClick={() => run(vpnDisconnect)}>
            {t("Выключить VPN")}
          </button>
        ) : (
          <button
            className="btn primary"
            disabled={busy || s.fetching || !s.engineFound || needAdmin || expired}
            onClick={() => run(vpnConnect)}
          >
            {t("Включить VPN")}
          </button>
        )}
      </div>

      {expired && (
        <div className="banner warn" style={{ alignItems: "center", flexWrap: "wrap" }}>
          <span style={{ flex: "1 1 260px" }}>
            {t("Подписка закончилась {date}. Продли её в боте и нажми «Обновить список».", { date: fmtDate(s.expire!) })}
          </span>
          <button className="fx-btn sm" onClick={open(VPN_LINKS.plans)}>
            {t("Продлить")}
          </button>
        </div>
      )}
      {expiresSoon && (
        <span className="small warn">
          {t("Подписка заканчивается {date}.", { date: fmtDate(s.expire!) })}{" "}
          <button className="link" onClick={open(VPN_LINKS.plans)}>
            {t("Продлить в боте")}
          </button>
        </span>
      )}

      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <span style={{ fontWeight: 600, fontSize: 14 }}>{t("Сервер")}</span>
        <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
          <select
            className="input"
            style={{ flex: "0 1 360px" }}
            value={s.server ?? ""}
            disabled={busy || connecting || s.servers.length === 0}
            onChange={(e) => configure({ server: e.target.value || null })}
          >
            {s.servers.map((name, i) => (
              <option key={name + i} value={i === 0 ? "" : name}>
                {/* Имена — из подписки; переводится только запасное «Сервер» у безымянных. */}
                {t(name)}
              </option>
            ))}
          </select>
          {autoSelect && (
            <span className="small dim">{t("«Автовыбор» сам берёт самый быстрый сервер и переключается, если тот упал.")}</span>
          )}
        </div>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <span style={{ fontWeight: 600, fontSize: 14 }}>{t("Что пускать через VPN")}</span>
        <div className="vpn-modes">
          {MODES.map((m) => (
            <button
              key={m.id}
              className={"vpn-mode" + (s.mode === m.id ? " on" : "")}
              disabled={busy || connecting}
              onClick={() => s.mode !== m.id && configure({ mode: m.id })}
            >
              <span className="vpn-mode-head">
                <span className="vpn-radio" />
                {t(m.title)}
                {m.badge && <span className="fx-pill">{t(m.badge)}</span>}
              </span>
              {m.lines.map((l) => (
                <span key={l} className="small">
                  {t(l)}
                </span>
              ))}
            </button>
          ))}
        </div>
        <span className="small dim">
          {t("Не знаешь, что выбрать, — бери «Только программы». Если нужная программа всё равно идёт мимо VPN, переключи на «Весь компьютер».")}
          {on && " " + t("Смена режима или сервера переподключит VPN на пару секунд.")}
        </span>
        {needAdmin && (
          <span className="small warn">
            {t("Режиму «Весь компьютер» нужны права администратора: закрой UpFPS и запусти её от имени администратора.")}
          </span>
        )}
      </div>

      {s.mode === "tun" && (
        <label className="check" style={{ alignItems: "flex-start", minHeight: 0 }}>
          <input
            type="checkbox"
            checked={s.gamesDirect}
            disabled={busy || connecting}
            onChange={(e) => configure({ gamesDirect: e.target.checked })}
            style={{ marginTop: 1 }}
          />
          <span style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span style={{ fontWeight: 600 }}>{t("Игры — мимо VPN (советуем)")}</span>
            <span className="small">
              {t("Игры, Steam, лаунчеры и античиты идут напрямую: пинг как без VPN, античит не ругается. Без галочки игры тоже пойдут через VPN — пинг вырастет.")}
            </span>
          </span>
        </label>
      )}

      <div className="fx-foot">
        <span className="small dim" style={{ flex: "1 1 320px" }}>
          {t("Ключ")} <span className="mono">{s.linkHint}</span> · {s.servers.length}{" "}
          {plural(s.servers.length, "сервер", "сервера", "серверов")}
          {s.expire !== null && !expired && " · " + t("подписка до {date}", { date: fmtDate(s.expire) })}
          {s.fetchedAt > 0 && " · " + t("список обновлён {ago}", { ago: ago(s.fetchedAt) })}
          <br />
          {t("В боте это устройство называется «{name}» («Мои устройства»).", { name: s.deviceName })}
        </span>
        <button className="btn ghost" disabled={busy || s.fetching} onClick={() => run(vpnRefresh)}>
          {s.fetching ? t("Обновляю…") : t("Обновить список")}
        </button>
        <button
          className="btn ghost"
          disabled={busy || connecting}
          onClick={() => window.confirm(t("Удалить ключ с этого ПК? VPN выключится.")) && run(vpnForget)}
        >
          {t("Удалить ключ")}
        </button>
      </div>
    </>
  );
}

function Hero() {
  return (
    <section className="fx-hero" style={{ backgroundImage: `url(${hero})` }}>
      <div className="fx-hero-in">
        <div className="fx-brand">
          <img src={avatar} alt="" width={40} height={40} />
          <span className="fx-logo">
            FANTOMAS <b>VPN</b>
          </span>
        </div>
        <span className="fx-eyebrow">{t("Твой маршрут. Твои правила.")}</span>
        <h1 className="fx-h1">
          {t("Защищённый")}
          <br />
          <span>{t("интернет.")}</span>
        </h1>
        <p className="fx-lead">
          {t("Безопасное соединение для компьютера — прямо в UpFPS. Включается одной кнопкой, игры идут мимо VPN.")}
        </p>
        <div className="fx-trial">
          <span className="fx-trial-icon">✦</span>
          <span>
            <b>{t("3 дня бесплатно")}</b>
            <br />
            <span className="small">{t("Попробуй {name} — без оплаты и без карты", { name: VPN_FULL_NAME })}</span>
          </span>
        </div>
        <div style={{ display: "flex", gap: 12, flexWrap: "wrap" }}>
          <button className="fx-btn" onClick={open(VPN_LINKS.bot)}>
            <TgIcon color="#06111f" /> {t("Попробовать бесплатно")}
          </button>
          <button className="fx-btn ghost" onClick={open(VPN_SITE)}>
            {t("Сайт {site}", { site: VPN_SITE_LABEL })}
          </button>
        </div>
      </div>
    </section>
  );
}

function Heading({ eyebrow, title }: { eyebrow: string; title: ReactNode }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
      <span className="fx-eyebrow">{eyebrow}</span>
      <h2 className="fx-h2">{title}</h2>
    </div>
  );
}

export function Vpn() {
  const s = useVpn();
  const [busy, setBusy] = useState(false);
  const [localErr, setLocalErr] = useState<string | null>(null);

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setLocalErr(null);
    try {
      await f();
    } catch (e) {
      setLocalErr(String(e));
    } finally {
      setBusy(false);
    }
  };
  const error = localErr ?? s?.error ?? null;

  return (
    <main className="page fx">
      <Hero />

      <section className="card" style={{ gap: 18 }}>
        <Heading eyebrow={t("В UpFPS")} title={t("Подключение")} />
        {!s ? (
          <div className="skeleton" style={{ height: 120 }} />
        ) : !s.engineFound ? (
          <div className="banner warn">{t("Не найден движок VPN рядом с программой. Переустанови UpFPS.")}</div>
        ) : s.linkSet && s.servers.length > 0 ? (
          <Connection s={s} busy={busy} run={run} />
        ) : s.linkSet ? (
          <>
            <span className="small">
              {t("Ключ")} <span className="mono">{s.linkHint}</span> {t("сохранён, но список серверов ещё не загружен.")}
            </span>
            <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
              <button className="btn" disabled={busy || s.fetching} onClick={() => run(vpnRefresh)}>
                {s.fetching ? t("Загружаю серверы…") : t("Загрузить серверы")}
              </button>
              <button className="btn ghost" disabled={busy} onClick={() => run(vpnForget)}>
                {t("Ввести другой ключ")}
              </button>
            </div>
          </>
        ) : (
          <LinkForm s={s} busy={busy} run={run} />
        )}
        {error && <div className="banner warn">{error}</div>}
      </section>

      <div className="fx-benefits">
        {BENEFITS.map((b) => (
          <div key={b.title} className="fx-benefit">
            <span className="fx-benefit-icon">{b.icon}</span>
            <span style={{ fontWeight: 700, fontSize: 14 }}>{t(b.title)}</span>
            <span className="small">{t(b.text)}</span>
          </div>
        ))}
      </div>

      <section className="card" style={{ gap: 18 }}>
        <Heading
          eyebrow={t("Твой выбор")}
          title={
            <>
              {t("Один VPN.")} <span>{t("Разные маршруты.")}</span>
            </>
          }
        />
        <span className="small">
          {t("Для себя, семьи или команды. Во всех тарифах ты сам видишь подключённые устройства и отключаешь лишние.")}
        </span>
        <div className="fx-plans">
          {VPN_PLANS.map((p) => (
            <div key={p.name} className="fx-plan">
              <span className="fx-eyebrow sm">{t(p.tag)}</span>
              <span className="fx-plan-name">{t(p.name)}</span>
              <span style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                <span className="fx-price">{p.rub} ₽</span>
                <span className="small">{t("или {stars} ⭐ · 30 дней", { stars: p.stars })}</span>
              </span>
              <span className="small">
                {t(p.devices)} · {t("{traffic} трафика", { traffic: t(p.traffic) })}
              </span>
              <button className="fx-btn ghost sm" style={{ marginTop: "auto" }} onClick={open(VPN_LINKS.plans)}>
                {t("Купить")}
              </button>
            </div>
          ))}
        </div>
        <span className="small dim">
          {t("На 3, 6 и 12 месяцев — дешевле до 35%. Оплата по СБП и банковской картой, в боте — ещё звёздами Telegram, через CryptoBot, xRocket или USDT. UpFPS остаётся бесплатной: VPN — отдельная подписка.")}
        </span>
      </section>

      <section className="card" style={{ gap: 18 }}>
        <Heading
          eyebrow={t("Проще, чем кажется")}
          title={
            <>
              {t("Три шага —")} <span>{t("и ты в деле.")}</span>
            </>
          }
        />
        <div className="fx-steps">
          {STEPS.map((st, i) => (
            <div key={st.title} className="fx-step">
              <span className="fx-step-n">{String(i + 1).padStart(2, "0")}</span>
              <span style={{ fontWeight: 700, fontSize: 14 }}>{t(st.title)}</span>
              <span className="small">{t(st.text, { bot: VPN_BOT })}</span>
            </div>
          ))}
        </div>
        <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 16 }}>
          <button className="fx-btn" onClick={open(VPN_LINKS.bot)}>
            <TgIcon color="#06111f" /> {t("Открыть Telegram-бота")}
          </button>
          <span className="mono dim" style={{ fontSize: 13 }}>
            {VPN_BOT}
          </span>
        </div>
      </section>

      <section className="card" style={{ gap: 16 }}>
        <Heading
          eyebrow={t("Есть вопросы?")}
          title={
            <>
              {t("Всё по делу.")} <span>{t("Без лишнего.")}</span>
            </>
          }
        />
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(260px, 1fr))", gap: 20 }}>
          {FAQ.map((f) => (
            <div key={f.q} style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              <span style={{ fontWeight: 600, fontSize: 14 }}>{t(f.q)}</span>
              <span className="small" style={{ lineHeight: 1.5 }}>
                {t(f.a, { reserve: VPN_RESERVE_BOT, channel: VPN_CHANNEL })}
              </span>
            </div>
          ))}
        </div>
      </section>

      <footer className="fx-footer">
        <span className="fx-logo sm">
          FANTOMAS <b>VPN</b>
        </span>
        <span className="small dim">{t("Выбирай свой маршрут.")}</span>
        <span style={{ flex: 1 }} />
        {[
          [t("Сайт"), VPN_SITE],
          [t("Новости"), VPN_LINKS.news],
          [t("Запасной бот"), VPN_LINKS.reserve],
          [t("Поддержка"), VPN_LINKS.support],
          [t("Соглашение"), VPN_LINKS.terms],
          [t("Конфиденциальность"), VPN_LINKS.privacy],
        ].map(([label, url]) => (
          <button key={label} className="link" onClick={open(url)}>
            {label}
          </button>
        ))}
      </footer>
    </main>
  );
}
