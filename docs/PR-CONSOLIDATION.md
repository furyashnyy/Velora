# Velora: сводный PR

[PR №19](https://github.com/furyashnyy/Velora/pull/19) — единая ветка для ревью и тестового развёртывания: `feat/velora-control-integration` → `main`.

Ветка сохраняет историю PR №11. Компонентные ветки оригинальных PR остаются в GitHub; закрытие их карточек не удаляет коммиты и не изменяет `main`. Не сливайте компонентные PR отдельно: часть решений уже обновлена при интеграции.

| Исходный PR | Что входит в общую ветку |
| --- | --- |
| [#11](https://github.com/furyashnyy/Velora/pull/11) | Полная история ветки интерфейсов, банка, Telegram, терминала и Merchant. Удалённая устаревшая админка не возвращается. |
| [#12](https://github.com/furyashnyy/Velora/pull/12) | Лимиты, тарифы, казначейство и антифрод. |
| [#13](https://github.com/furyashnyy/Velora/pull/13) | Поддержка, уведомления, мониторинг, эксплуатация и отчётность. |
| [#14](https://github.com/furyashnyy/Velora/pull/14), [#21](https://github.com/furyashnyy/Velora/pull/21) | Роли, аудит и допуск в консоль только из подписанного Telegram Mini App с дополнительным подтверждением. |
| [#15](https://github.com/furyashnyy/Velora/pull/15) | Процессинг, расчёты, резервы, выплаты, возвраты и споры. |
| [#16](https://github.com/furyashnyy/Velora/pull/16) | Новая административная консоль и детали операций; интерфейс продолжает получать данные с сервера. |
| [#17](https://github.com/furyashnyy/Velora/pull/17), [#18](https://github.com/furyashnyy/Velora/pull/18) | Реестры и ручные финансовые операции с независимым подтверждением. |
| [#20](https://github.com/furyashnyy/Velora/pull/20) | Банки-участники Velora Fast Pay и статические платёжные ссылки. |
| [#22](https://github.com/furyashnyy/Velora/pull/22) | Статистика использования API-ключей без сохранения содержимого запросов. |
| [#23](https://github.com/furyashnyy/Velora/pull/23), [#26](https://github.com/furyashnyy/Velora/pull/26), [#30](https://github.com/furyashnyy/Velora/pull/30) | Согласие на тариф эквайринга, добровольное автопродление, распределение и возвраты тарифных взносов. |
| [#24](https://github.com/furyashnyy/Velora/pull/24) | Расследование и независимое подтверждение устранения расхождений. |
| [#25](https://github.com/furyashnyy/Velora/pull/25) | Распределение и обратный учёт комиссии эквайринга. |
| [#27](https://github.com/furyashnyy/Velora/pull/27) | Операционные расходы и раздельный результат по валютам. |
| [#28](https://github.com/furyashnyy/Velora/pull/28), [#29](https://github.com/furyashnyy/Velora/pull/29) | Явное согласие на рассылки, UTF-8 в письмах и проверки SMTP/TLS и Telegram на локальных приёмниках. |
| [#31](https://github.com/furyashnyy/Velora/pull/31) | Нижние панели деталей и постраничная история в банкинге и Merchant. |

Docker-проверка готовности описана в [руководстве Coolify](COOLIFY.md). Перед первым тестовым запуском этой ветки создайте резервную копию существующего файла SQLite так, как указано в руководстве. Не инициализируйте существующий том заново.
