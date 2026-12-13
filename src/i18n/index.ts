// Языки интерфейса. Ключ словаря — сам русский текст из кода: t("Готовность ПК").
// Словари en.json и es.json общие с Rust (src-tauri/src/i18n.rs): русский текст → перевод.
// Нет перевода — показываем русский. Подстановка: t("Проверено {n} устройств", { n }).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import en from "./en.json";
import es from "./es.json";

export type Lang = "ru" | "en" | "es";

export const LANGS: { id: Lang; name: string }[] = [
  { id: "ru", name: "Русский" },
  { id: "en", name: "English" },
  { id: "es", name: "Español" },
];

const DICTS: Record<Lang, Record<string, string> | null> = {
  ru: null,
  en: en as Record<string, string>,
  es: es as Record<string, string>,
};

const LOCALES: Record<Lang, string> = { ru: "ru-RU", en: "en-US", es: "es-ES" };

let current: Lang = "ru";

export function getLang(): Lang {
  return current;
}

/** Локаль для дат и чисел: toLocaleString(locale(), …). */
export function locale(): string {
  return LOCALES[current];
}

/**
 * Метка ключа для текстов в константах модуля: они считаются при импорте, раньше, чем известен
 * язык. Пишем tk("Текст") в константе, а при выводе — t(значение).
 */
export const tk = (ru: string): string => ru;

export function t(ru: string, params?: Record<string, string | number>): string {
  const dict = DICTS[current];
  let s = (dict && dict[ru]) || ru;
  if (params) s = s.replace(/\{(\w+)\}/g, (m, k: string) => (k in params ? String(params[k]) : m));
  return s;
}

/**
 * Склонение по числу. Аргументы — три русские формы; в словаре ключ «одна|две|пять»,
 * перевод — «one|other» (английский, испанский).
 */
export function plural(n: number, one: string, few: string, many: string): string {
  const forms = t(`${one}|${few}|${many}`).split("|");
  if (forms.length === 3) {
    const m10 = n % 10;
    const m100 = n % 100;
    if (m10 === 1 && m100 !== 11) return forms[0];
    if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return forms[1];
    return forms[2];
  }
  const rule = new Intl.PluralRules(locale()).select(n);
  return rule === "one" ? forms[0] : (forms[1] ?? forms[0]);
}

/** До первого рендера: язык из Rust (сохранённый или язык Windows). Вне Tauri — русский. */
export async function initLang(): Promise<void> {
  try {
    const l = await invoke<string>("get_lang");
    if (l === "en" || l === "es" || l === "ru") current = l;
  } catch {
    // Открыто в обычном браузере (проверка вёрстки): язык из адреса, ?lang=en, иначе русский.
    const q = new URLSearchParams(location.search).get("lang");
    if (q === "en" || q === "es") current = q;
  }
  document.documentElement.lang = current;
  // Язык сменили в другом окне — перерисовываемся целиком.
  listen("lang-changed", () => location.reload()).catch(() => {});
}

export async function changeLang(l: Lang): Promise<void> {
  await invoke("set_lang", { lang: l });
}
