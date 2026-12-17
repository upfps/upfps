// Тексты и ссылки, которые меняются без правки компонентов.
// Подписи — через tk(): переводятся при выводе, t(значение).
import { tk } from "./i18n";

/** Наш VPN — FANTOMAS VPN (название — латиницей, как на сайте и в боте). */
export const VPN_NAME = "FANTOMAS";
export const VPN_FULL_NAME = "FANTOMAS VPN";

/**
 * Сайт VPN. Ссылки на бота идут через `/bot` сайта: если бот сменится, сайт сам отправит в новый.
 * Адреса серверов VPN сюда не пишем — они приходят только из ключа пользователя.
 */
export const VPN_SITE = "https://fantomas.store";
export const VPN_SITE_LABEL = "fantomas.store";
export const VPN_LINKS = {
  /** Бот: «Старт» — 3 дня бесплатно. */
  bot: `${VPN_SITE}/bot`,
  plans: `${VPN_SITE}/bot?start=plans`,
  /** Страница поддержки на сайте (бот поддержки и почта). */
  support: `${VPN_SITE}/support`,
  /** Канал новостей. */
  news: `${VPN_SITE}/news`,
  /** Запасной бот — если с основным что-то случится. */
  reserve: `${VPN_SITE}/reserve`,
  terms: `${VPN_SITE}/terms`,
  privacy: `${VPN_SITE}/privacy`,
};
export const VPN_BOT = "@Fantomasvpn_bot";
export const VPN_RESERVE_BOT = "@fantomasrez_bot";
export const VPN_CHANNEL = "@fantomasvpn";

/**
 * Тарифы — как на fantomas.store (сверено 12.12.2026). Цены меняются в боте и на сайте;
 * если поменялись там — поправить здесь.
 */
export const VPN_PLANS = [
  { tag: tk("Для себя"), name: tk("Персональный"), rub: 129, stars: 79, devices: tk("2 устройства"), traffic: tk("100 ГБ") },
  { tag: tk("Больше возможностей"), name: tk("Комфорт"), rub: 199, stars: 119, devices: tk("3 устройства"), traffic: tk("200 ГБ") },
  { tag: tk("Для близких"), name: tk("Семейный"), rub: 319, stars: 199, devices: tk("Без лимита устройств"), traffic: tk("300 ГБ") },
  { tag: tk("Для команды"), name: tk("Бизнес"), rub: 579, stars: 349, devices: tk("Без лимита устройств"), traffic: tk("500 ГБ") },
];
export const VPN_TRIAL = tk("3 дня и 15 ГБ бесплатно");

/** Код UpFPS — для «Поставить звезду» и ссылки в карточке «Поделиться». */
export const GITHUB_URL = "https://github.com/upfps/upfps";

/**
 * Ссылка, которую подставляем, когда делятся результатом: сайт UpFPS (там описание и кнопка «Скачать»).
 */
export const SHARE_URL = "https://upfps.com";

/**
 * «Скинуть монету автору» — ссылка на страницу поддержки. Пустая — пункт не показываем
 * (остаются звезда на GitHub и «рассказать друзьям»). Всё в UpFPS бесплатно и без этого.
 */
export const SUPPORT_URL = "";

/** Кошелёк автора для USDT в сети TRON (TRC20). Контрольная сумма адреса сверена 2026-12-17. */
export const USDT_TRC20 = "TAzTvcr5Jwo22kEkF6UBnWkifEnpgvretY";

/**
 * Telegram автора для подарков и звёзд (имя без @). Пусто — пункт не показываем.
 * Подарок отправляют из профиля: «⋯» → «Отправить подарок».
 */
export const TG_GIFT_USER = "t1000tt";

/** Telegram-бот самой UpFPS (не VPN). */
export const TELEGRAM_BOT = "@uupfps_bot";
export const TELEGRAM_BOT_URL = "https://t.me/uupfps_bot?start=upfps";
