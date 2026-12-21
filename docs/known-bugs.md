# Реестр дефектов

Записи 001-005 описывают период до открытия исходников. Старые SHA относятся
к отдельной архивной истории, отчёты `tasks/` хранятся локально. Для повторной
проверки текущей версии см. [обработку пауз](../src/articulation.rs),
[рисунки MouthPark](../src/mouthpark.rs), [тесты CLI и подсистемы Windows](../tests/cli.rs)
и [проверку EXE](portable.md#перед-ручной-публикацией).

## 001. Видны зубы в паузах
Подтверждено 19.12.2026 на main без коммитов, Windows dev. На записи из локального теста A в паузах около 0,69, 3,44 и 8,81 с модель оставляла etc или E. В MouthPark видны зубы вместо закрытого рта. Ожидается rest независимо от модели. Проверить тест silence_overrides_every_style_and_articulation_mode и повторить экспорт. Локальные измерения в tasks/mvp/mvp.md.

Исправлено и проверено 19.12.2026 в рабочем дереве main, dev без коммитов. Тесты silence_overrides_every_style_and_articulation_mode и silence_requires_both_channels_and_full_duration прошли. В двух экспортированных MP4 рот закрыт на всех 14 кадрах семи пауз. Локальный отчёт pauses.log в материалах теста A. Шумный фон выше порога не считается тишиной.

Исправление вошло в `b14e52f`. Регрессии в [src/studio.rs](../src/studio.rs) - `silence_overrides_every_style_and_articulation_mode` и `silence_requires_both_channels_and_full_duration`.

## 002. Два ряда зубов у разных визем MouthPark
19.12.2026, main без коммитов, dev. B и C приводят к похожим рисункам clenched и ee, у rr есть посторонний белый овал. На записи из теста A два ряда зубов в 117 из 214 кадров. Ожидаются отличимые согласные и среднее раскрытие для C, чистая прозрачность R. Проверить тесты mouthpark и повторный рендер. Исходная проверка в tasks/mvp/visual-qa/mouthpark-audit.png и tasks/mvp/mvp.md.

Исправлено и проверено 19.12.2026 в рабочем дереве main, dev без коммитов. Прошли mouthpark_distinguishes_consonants_and_vowels и mouthpark_r_has_no_detached_white_halo. В контрольном MP4 без усиления 45 из 214 кадров с clenched или ee. См. [привязку](../assets/mouthpark/README.md) и локальные материалы tasks/mvp/visual-qa/mouthpark-v2.png, v2.log в материалах теста A.

Исправление вошло в `b14e52f`. Регрессии - `mouthpark_distinguishes_consonants_and_vowels` в [src/neural.rs](../src/neural.rs) и `mouthpark_r_has_no_detached_white_halo` в [src/mouthpark.rs](../src/mouthpark.rs).

## 003. Неполная справка CLI
На 5fa87a1 в Windows запуск `target/debug/cartoon-lipsync.exe --help` возвращает 1 и упоминает только compare и render. Из подсказки нельзя узнать о gui и generate. Ожидается код 0 для -h и --help со всеми четырьмя режимами и параметрами экспорта. Неизвестная команда должна завершаться ошибкой. Проверка в tasks/retro-cartoon/retro-cartoon.md.

Исправлено в ветке `chore/cartoon-retro`. На исходной версии тест падал на коде выхода --help. После исправления [help_and_invalid_commands_share_usage](../tests/cli.rs) прошёл. Воспроизведение - `cargo test --locked --test cli help_and_invalid_commands_share_usage`. Исправление вошло в main через fast-forward на 0dea9a9. Закрыто после проверки на main 5df7951. Справка --help и -h возвращает 0, неизвестная команда возвращает 1 с общей подсказкой. Интеграционный тест прошёл.

## 004. Пути профиля сборщика в портативном EXE

Подтверждено на Windows x64 в рабочем дереве feat/portable-release от c27cf9f, версия 0.5.0. SHA-256 исходного ZIP `533be13a10cb320dedd68b3fb8874d24a4a5ea237509d9518a4cb5165106a60b`. В EXE найдено 1005 вхождений абсолютного пути профиля, включая 805 путей Cargo, 198 Rustup и 2 временных. При передаче файла можно узнать имя профиля сборочной машины.

Для воспроизведения прочитай CartoonLipSync.exe внутри исходного ZIP. Сосчитай вхождения пути домашней папки сборщика без учёта регистра в UTF-8 и UTF-16LE с обоими видами разделителей. Записывай только количество. Ожидается ноль. Локальные доказательства в `tasks/portable-release/portable-release.md`, исходный архив в `tasks/portable-release/apply-and-commit/before.zip`.

Закрыто после проверки на main `c80bccf`. Переназначение путей и контроль до и после упаковки вошли в `79d5bef`. Повторный [make release](portable.md) прошёл, проверка отклонила старый EXE и не обнаружила путей в новом. Локальный отчёт в `tasks/portable-release/v0.5.0/guard.log`.

## 005. Лишнее консольное окно при запуске редактора в Windows

Пользователь заметил консоль рядом с окном редактора в портативной версии 0.5.0. В сборке от 79d5bef с удалённым Rhubarb (SHA-256 ZIP `666b851f7b9cf95cad891a7a2c23e152baca10777d9c100c1e4f370f5231bff9`) поле Subsystem в PE было равно 3 и в release, и в debug. Для открытия редактора из Проводника ожидается одно окно.

Исправлено и проверено на main `c80bccf`. Release использует подсистему 2, консоль debug сохранена. Проверки - `windows_subsystem_matches_profile` в [tests/cli.rs](../tests/cli.rs) и [упаковщик](../scripts/build_release.py). Локальный отчёт в tasks/portable-release/portable-release.md. После слияния проверены запуск из ZIP без аргументов и с проектом, отсутствие консоли у обоих процессов, вывод версии, справки и ошибки CLI. Закрыто.

## 006. Сливались брови Suspicious при малом расстоянии

При Spacing 65% внутренние кончики бровей пересекались, хотя у персонажа должны оставаться две отдельные брови. Пользователь заметил это на обзорном листе. В исправленном рисунке при сближении глаз укорачиваются только внутренние кончики. При 100% рисунок остался прежним.

Исправление принято в `0df20bb` и вошло в 0.7.0 (`16846ee`). [Тест suspicious_brows_keep_a_clear_gap](../src/eyes.rs) проверяет зазор на каждом целом значении от 65% до 100%. При выпуске кадры проекта Suspicious из ZIP совпали с контрольными. Локальные доказательства в `tasks/eyes/visual-qa/report.md` и `tasks/eyes/v0.7.0/eyes-zip.log`. Закрыто.

## 007. Прокрутка холста влияла на масштаб времени

В первой реализации на базе 568865f после быстрого уменьшения холста колесо над открытой шкалой не давало ожидаемого приближения. Сглаживание egui переносило часть предыдущего движения между областями. Теперь каждая область реагирует только на новые события колеса под указателем.

Исправлено и повторно проверено в main на 57a5f8f. В Windows dev прошёл [тест wheel_respects_canvas_limits_and_open_track](../src/gui/canvas.rs). Локальные журналы до и после исправления в tasks/preview-canvas/check.log и final.log. После слияния тест прошёл повторно, журнал в tasks/preview-canvas/main.log. Закрыто.

## 008. Редактор отклонял замену файла после выбора в окне сохранения

Пользователь не мог повторно экспортировать ролик по тому же пути. На базе 113955b обработчик выбора выдавал "The file already exists. Choose a different name." до запуска FFmpeg. Общая проверка существования применялась и к пути, выбранному в диалоге.

Исправлено в ветке feat/eye-timeline. Файлы видео и DAT заменяются после успешной записи временного результата. CLI и каталоги PNG сохраняют запрет перезаписи. Проверки Windows dev в [gui/qa.rs](../src/gui/qa.rs) охватывают замену MP4, ошибку повторного экспорта, DAT и защиту папки. Подробности в tasks/export-formats/export-formats.md. После слияния повторить make check и тест replace_selected_video с FFmpeg в main.
