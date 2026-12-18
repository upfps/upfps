# Как выпустить новую версию

## Один раз

1. **Ключ автообновления** лежит в `%USERPROFILE%\.upfps-keys\updater.key`, открытая часть — в `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
   - Закрытый ключ никому не отдавать и в репозиторий не класть.
   - Сделать копию (флешка, зашифрованное облако). Если ключ потерять, уже установленные UpFPS перестанут принимать обновления — их придётся переустанавливать вручную.
2. **Секрет на GitHub**: Settings → Secrets and variables → Actions → New repository secret. Имя `TAURI_SIGNING_PRIVATE_KEY`, значение — всё содержимое файла `updater.key`.
3. **Адреса проверки обновлений** (в `tauri.conf.json`, по очереди): `https://upfps.com/latest.json`, на сайте он должен вести (редирект 302) на `https://github.com/upfps/upfps/releases/latest/download/latest.json`; если сайт не ответил — сразу этот адрес GitHub. Версия 0.1.1 знает только адрес upfps.com: обновиться она сможет, когда заработает сайт.

## Каждый выпуск

1. Поднять версию — одинаковую в `package.json`, `package-lock.json` (два поля вверху), `src-tauri/tauri.conf.json` и `src-tauri/Cargo.toml`.
   Если меняли что-то в `src-tauri/binaries` (новая версия xray, OpenRGB и т. п.) — сверить новый файл с официальным выпуском и его лицензию, потом обновить хэш в `scripts/payload-sha256.json`: сборка сверяет все эти файлы (`scripts/verify-payload.mjs`) и не пойдёт, если что-то не совпало.
2. Закоммитить, поставить тег и отправить:
   ```
   git tag v0.2.0
   git push origin main --tags
   ```
   GitHub Actions соберёт черновик выпуска: установщик, `.sig` и `latest.json` (вкладка Actions → «Выпуск»).
   Без GitHub Actions: `powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Repo "upfps/upfps"` — файлы появятся в `src-tauri\target\release\bundle\nsis`.
3. Проверить черновик:
   - установщик на [VirusTotal](https://www.virustotal.com/) — чисто;
   - установка на чистую Windows 10 и 11, запуск с ярлыка без окна UAC, игровой режим вкл/выкл с откатом;
   - обновление с прошлой версии (кнопка «Обновить» в боковом меню);
   - удаление: задачи «UpFPS» и «UpFPS Launch» пропали из Планировщика.
4. Опубликовать черновик. Через минуту-другую у пользователей в боковом меню появится «Вышла версия …».

## Цифровая подпись

Пока её нет, Windows при первом запуске установщика покажет «Windows защитила ваш компьютер» → «Подробнее» → «Выполнить в любом случае». Рядом с выпуском стоит выкладывать SHA-256 установщика и ссылку на отчёт VirusTotal.

Бесплатная подпись для открытых проектов — [SignPath Foundation](https://signpath.org/). Заявку подавать после выхода 1.0, когда будут загрузки и отзывы: без них новым проектам отказывают.
