# MouthPark

The style name is kept for compatibility with existing .cls files. The [vector artwork](../../src/mouthpark.rs) is part of Cartoon Lip Sync and is covered by the [MIT license](../../LICENSE). No external MouthPark sprites are used. The original [MouthPark project](https://github.com/jgravelle/MouthPark) inspired the name and the earlier experiments.

![MouthPark poses rendered by Cartoon Lip Sync](../../docs/images/mouthpark.png)

Стиль сохранён для совместимости проектов. Рисунки строятся векторно на общем поле 200×200. Покой и смыкание используют один рисунок, U и WQ тоже совпадают. В старых проектах после открытия новый вариант может выглядеть иначе.

## Привязка ONNX

Первичный выбор даёт выход rhubarb9_logits. Для B и C уточняем вид по наиболее вероятному классу viseme15_logits. Это оценка положения губ, точная буква на входе неизвестна.

| Класс | Рисунок |
|---|---|
| X, A | closed для покоя и смыкания |
| B или C с DD, kk, nn | slightly_open, узкая щель без зубов |
| B или C с SS | clenched, сжатые зубы |
| B или C с CH | sh, округлённые губы с верхним краем зубов |
| B или C с TH | tongue |
| B или C с ih | ee |
| B или C с E | medium_open |
| B, C или E с RR | rr |
| Остальные B | slightly_open |
| Остальные C | medium_open |
| D | ah, при jawOpen ниже 0,6 используется uh |
| Остальные E | oh |
| F, ручная WQ | woo |
| G | bite |
| H | tongue |

Для усиленной артикуляции серии B определяются до уточнения формы. Смыкания сохраняются после выбора рисунка. Детектор тишины имеет приоритет.
