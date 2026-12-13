"""Переводы UpFPS: проверка и сборка словарей.

  python -X utf8 scripts/i18n.py check [файлы…] — каких переводов нет (с учётом parts/), какие лишние,
                                                 где русский текст не обёрнут; можно только по своим файлам
  python -X utf8 scripts/i18n.py merge   — влить src/i18n/parts/*.json в en.json и es.json (части удаляются)
  python -X utf8 scripts/i18n.py keys    — все ключи без перевода (en/es) в src/i18n/missing.json

Ключ словаря — русский текст из кода:
  интерфейс: t("…"), plural(n, "одна", "две", "пять") (ключ «одна|две|пять», перевод «one|other»);
  Rust: tr("…"), trf!("… {n} …", n);
  данные игр: все русские строки из src-tauri/src/games_data.json.
Части (parts/*.json) — {"русский": {"en": "…", "es": "…"}}.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
I18N = ROOT / "src" / "i18n"
CYR = re.compile(r"[А-Яа-яЁё]")

STR = r'"((?:[^"\\]|\\.)*)"'
TS_T = re.compile(r"\btk?\(\s*" + STR)
TS_PLURAL = re.compile(r"\bplural\([^\"]*?" + STR + r"\s*,\s*" + STR + r"\s*,\s*" + STR + r"\s*\)")
RS_TR = re.compile(r"\bt[rk]\(\s*" + STR)
RS_TRF = re.compile(r"\btrf!\(\s*" + STR)


def unescape(s: str, rust: bool) -> str:
    if rust:
        # Перенос строки с «\» в Rust съедает перевод строки и отступ следующей.
        s = re.sub(r"\\\n\s*", "", s)
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c != "\\" or i + 1 >= len(s):
            out.append(c)
            i += 1
            continue
        n = s[i + 1]
        if n == "n":
            out.append("\n")
        elif n == "t":
            out.append("\t")
        elif n == "u" and rust and s[i + 2 : i + 3] == "{":
            end = s.index("}", i)
            out.append(chr(int(s[i + 3 : end], 16)))
            i = end + 1
            continue
        elif n == "u":
            out.append(chr(int(s[i + 2 : i + 6], 16)))
            i += 6
            continue
        else:
            out.append(n)
        i += 2
    return "".join(out)


def code_files():
    for p in sorted((ROOT / "src").rglob("*.ts*")):
        if "i18n" not in p.parts:
            yield p, False
    for p in sorted((ROOT / "src-tauri" / "src").glob("*.rs")):
        if p.name != "i18n.rs":  # сам модуль перевода: в комментариях — примеры, не ключи
            yield p, True


def strip_tests(text: str) -> str:
    """Тесты Rust не переводим: отрезаем модуль #[cfg(test)] в конце файла."""
    i = text.find("#[cfg(test)]")
    return text if i < 0 else text[:i]


def keys_from_code():
    keys = {}
    for p, rust in code_files():
        text = p.read_text(encoding="utf-8")
        if rust:
            text = strip_tests(text)
            pats = [RS_TR, RS_TRF]
        else:
            pats = [TS_T]
        for pat in pats:
            for m in pat.finditer(text):
                k = unescape(m.group(1), rust)
                keys.setdefault(k, f"{p.relative_to(ROOT)}")
        if not rust:
            for m in TS_PLURAL.finditer(text):
                k = "|".join(unescape(g, False) for g in m.groups())
                keys.setdefault(k, f"{p.relative_to(ROOT)}")
    return keys


def keys_from_data():
    data = json.loads((ROOT / "src-tauri" / "src" / "games_data.json").read_text(encoding="utf-8"))
    found = set()

    def walk(x):
        if isinstance(x, str):
            if CYR.search(x):
                found.add(x)
        elif isinstance(x, dict):
            for v in x.values():
                walk(v)
        elif isinstance(x, list):
            for v in x:
                walk(v)

    walk(data)
    return {k: "games_data.json" for k in found}


def matches(path: str, only) -> bool:
    path = path.replace("\\", "/")
    return not only or any(o.replace("\\", "/") in path for o in only)


def unwrapped(only=()):
    """Строки с русским текстом, которые не прошли через t()/tr()/trf!/plural()."""
    out = []
    for p, rust in code_files():
        if not matches(str(p), only):
            continue
        text = p.read_text(encoding="utf-8")
        if rust:
            text = strip_tests(text)
        # Обёрнутые строки стираем по всему файлу сразу: форматировщик переносит длинный текст
        # на строку после «tr(» / «t(», и построчно его уже не узнать. Переводы строк оставляем,
        # чтобы номера строк в отчёте не сдвинулись.
        for pat in [RS_TR, RS_TRF] if rust else [TS_T, TS_PLURAL]:
            text = pat.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)
        in_block = False
        for no, line in enumerate(text.splitlines(), 1):
            s = line
            if in_block:
                if "*/" in s:
                    s = s.split("*/", 1)[1]
                    in_block = False
                else:
                    continue
            s = re.sub(r"/\*.*?\*/", "", s)
            if "/*" in s:
                s = s.split("/*", 1)[0]
                in_block = True
            s = re.sub(r"(^|[^:\"'])//.*$", r"\1", s)
            if not CYR.search(s):
                continue
            for pat in ([RS_TR, RS_TRF] if rust else [TS_T, TS_PLURAL]):
                s = pat.sub("", s)
            # Тексты, которые программа ищет или сравнивает (имена процессов, ответы Windows),
            # помечены комментарием «i18n: нет» на той же строке.
            if "i18n: нет" in line:
                continue
            if CYR.search(s):
                out.append(f"{p.relative_to(ROOT)}:{no}: {line.strip()[:110]}")
    return out


def load(lang, with_parts=True):
    d = json.loads((I18N / f"{lang}.json").read_text(encoding="utf-8"))
    if with_parts:
        for p in sorted((I18N / "parts").glob("*.json")):
            for k, v in json.loads(p.read_text(encoding="utf-8")).items():
                if v.get(lang):
                    d[k] = v[lang]
    return d


def save(lang, d):
    (I18N / f"{lang}.json").write_text(
        json.dumps(dict(sorted(d.items())), ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def check(only=()):
    keys = keys_from_code() | keys_from_data()
    if only:
        keys = {k: f for k, f in keys.items() if matches(f, only)}
    bad = 0
    for lang in ("en", "es"):
        d = load(lang)
        missing = [k for k in keys if not d.get(k)]
        unused = [] if only else [k for k in d if k not in keys]
        print(f"{lang}: ключей {len(keys)}, нет перевода {len(missing)}, лишних {len(unused)}")
        for k in missing[:40]:
            print(f"   нет: {k[:90]!r}  ({keys[k]})")
        for k in unused[:10]:
            print(f"   лишний: {k[:90]!r}")
        # Подстановки {n} должны совпадать, иначе в переводе останется «{n}».
        for k in keys:
            v = d.get(k)
            if v and sorted(re.findall(r"\{\w+\}", k)) != sorted(re.findall(r"\{\w+\}", v)):
                print(f"   подстановки не совпадают: {k[:60]!r} → {v[:60]!r}")
                bad += 1
            if v and "|" in k and k.count("|") == 2 and v.count("|") != 1:
                print(f"   склонение: ждём «one|other»: {k!r} → {v!r}")
                bad += 1
        bad += len(missing)
    left = unwrapped(only)
    print(f"не обёрнуто: {len(left)}")
    for line in left[:80]:
        print("  ", line)
    return 1 if bad or left else 0


def merge():
    parts = sorted((I18N / "parts").glob("*.json"))
    en, es = load("en", False), load("es", False)
    for p in parts:
        d = json.loads(p.read_text(encoding="utf-8"))
        for k, v in d.items():
            if v.get("en"):
                en[k] = v["en"]
            if v.get("es"):
                es[k] = v["es"]
        p.unlink()
    save("en", en)
    save("es", es)
    print(f"влито частей: {len(parts)}; en {len(en)}, es {len(es)}")


def missing_keys():
    keys = keys_from_code() | keys_from_data()
    en, es = load("en"), load("es")
    miss = {k: {"en": en.get(k, ""), "es": es.get(k, ""), "from": keys[k]} for k in keys if not en.get(k) or not es.get(k)}
    (I18N / "missing.json").write_text(json.dumps(miss, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"без перевода: {len(miss)} → src/i18n/missing.json")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "check"
    if cmd == "merge":
        merge()
    elif cmd == "keys":
        missing_keys()
    else:
        sys.exit(check(tuple(sys.argv[2:])))
