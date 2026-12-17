# Повторные запуски на одном канале GR

**Архивная сборка.** При выгрузке GR эта версия оставляла резервную копию VRAM в RAM. Для новых испытаний используйте [исправленную сборку](native-gr-batch.md). Журналы этой серии можно проверять без загрузки модуля.

17 декабря 2026 г. • EPYC, Ubuntu, Linux 7.3.0-11-generic • RTX 3090 GA102 • GCL `6324f9e` и `d745c49`

На каждой карте один рабочий канал C56F с объектом C7C0 провёл **519 запусков с разными данными**. Первые семь мест кольца из 512 записей использованы второй раз. После последней команды PUT и GET равнялись 7, RELEASE0 был `9c31028c`. CRC32 всех выходных страниц `ce2a3de1` совпала на обоих устройствах с независимым контрольным запуском того же кода SM86 через CUDA.

## Задержка

Все измерения в микросекундах на задание, среднее по полным сериям из 519 запусков. Первая команда каждой серии входит в расчёт.

| PCI | GCL до изменения | GCL после изменения | Снижение | CUDA | Цикл GCL с проверками |
| --- | ---: | ---: | ---: | ---: | ---: |
| `0000:01:00.0` | 15,061 | 11,610 | 22,91 % | 4,802 | 46,235 |
| `0000:21:00.0` | 15,352 | 12,022 | 21,69 % | 4,957 | 46,671 |

Для исходной сборки на каждую плату приходится одна серия, для новой сборки и CUDA по три. У всех процессов подачи одно ядро CPU 12. Устройства проверялись последовательно. В старом цикле при незавершённой команде драйвер ждал 10 мкс между опросами. В новом первые 24 мкс после уведомления проверяется слово в когерентной памяти с `cpu_relax()`. Чтение GP_GET через PCIe выполняется после появления метки или окончания этого интервала. Затем при необходимости снова действует пауза. На серию оставлен единый предел в две секунды. Все проверки получения результата сохранены. Быстрое ожидание занимает процессор, экономия энергии не измерялась.

- У GCL время начинается непосредственно перед барьером записи DMA и публикацией PUT. Заканчивается после получения GET и RELEASE0 и барьера чтения DMA. В него входят сброс записей PRAMIN, обращения через MMIO и ожидание. Данные расположены в системной памяти SYS.
- У CUDA время измерено перед вызовом `cuLaunchKernel` и после возврата `cuCtxSynchronize`. Подготовка данных, передачи между CPU и VRAM и сверка результата находятся вне интервала. На штатном драйвере 580.178.04 выделялась память устройства.
- Последний столбец охватывает цикл GCL, включая подготовку следующих команд, повторную проверку предыдущей страницы, возврат владения буферами и сверку памяти. Начальный образ подготовлен до начала цикла. Создание контекста и остановка GSP не входят в замер. Суммарная проверка затрагивает 29 761 536 байт за серию.

На этой задаче среднее время подачи и ожидания у GCL примерно в 2,42 раза больше, чем у CUDA. Различаются размещение памяти и способ синхронизации. По этим цифрам нельзя судить о чистом времени работы SM, энергопотреблении и хешрейте. Для сравнения пропускной способности нужны несколько заданий в очереди без ожидания CPU после каждого запуска и одинаковое размещение данных.

## Что именно проверено

[Первый одиночный запуск](native-gr.md) теперь дополнен тремя режимами. Числа задают длину серии в одном рабочем контексте. Шаг 41 сохранён для проверки обратной совместимости.

| Шаг | Флаг | Заданий | Активных слов | Конечный курсор | CRC32 всех выходных страниц |
| --- | --- | ---: | ---: | ---: | --- |
| 42 | `--gr-reuse` | 2 | 128 | 2 | `c77818e8` |
| 43 | `--gr-stream` | 16 | 5 508 | 16 | `a7d30154` |
| 44 | `--gr-wrap` | 519 | 178 753 | 7 | `ce2a3de1` |

Последовательность начинается с номера `s = 0`. Длины циклически принимают значения 1, 127, 128, 129, 1023, 1024, 65 и 257. Вся арифметика выполняется по модулю 2³².

```text
x[i] = (i * 0x94d049bb) XOR 0x81ff23ab XOR (s * 0x9e3779b9)
base = 0xfffffffe + s * 0x10001
tag  = 0x9c310086 + s
y[i] = (x[i] * 1664525 + 1013904223) XOR (base + i)
```

[Код на Rust](../kernel/gr_stage.rs) до подачи записывает инверсию каждого ожидаемого слова. Хвост заполняется значением `x[i] XOR tag`. Для следующего задания требуется целый образ предыдущего результата. После этого меняются запись очереди, метка, вход, выход, CB0 и QMD. Таблицы адресов, код и команды в push-буфере остаются на месте. [Адаптер Linux](../kernel/stage.c) проверяет номер слота, полученную метку и оба курсора. Одновременно в работе находится одна команда. По окончании каждой команды проверяются все 14 страниц, в том числе неактивная область. CRC32 считается последовательно по 4096 байтам каждой выходной страницы, включая хвост.

## Свидетельства и границы результата

- В серии на `6324f9e` шесть аппаратных сеансов, на `d745c49` двенадцать. Всего 4226 завершённых команд на двух картах, восемь полных серий по 519. Каждому сеансу соответствуют журнал системы, журнал запуска и снимок состояния после возврата платы. В журнале ядра сохранены итоговые счётчики и сумма задержек. Индивидуальные задержки GCL не сохранялись.
- Обе платы на время опыта принадлежали `gcl_pci`. В точках контроля отсутствовали модули NVIDIA, Nouveau и `gcl_direct`. Как и в предыдущем опыте необходима подписанная прошивка GSP-RM R535. На результаты не распространяется поддержка других архитектур.
- При каждом возврате контролировались привязки устройств, ресурсы PCI, группы IOMMU, кадробуфер ASPEED, версии VBIOS и драйвера, службы GDM и persistenced и taint ядра. Во всех 18 журналах подтверждены освобождение контекстов, восстановление VRAM и штатная остановка GSP. В этих журналах нет Xid и ошибок IOMMU. После последней серии выполнены проверки приложения через CUDA, OpenCL и Vulkan на штатном драйвере.
- [Эталон CUDA](../lab/gr-stream-cuda.rs) использует тот же машинный код SM86. Он проверяет все входные и выходные данные, а также защитные области, на каждой итерации. Подтверждены три контрольные суммы каждой серии. Отдельная серия без записи времени и три серии с записью дали одинаковые журналы результатов. [Скрипт сравнения](../lab/gr-stream-report.py) сопоставляет отчёты по полному адресу PCI и требует все 519 отсчётов времени CUDA в правильном порядке.
- [Тесты на Rust](../kernel/gr_stream_tests.rs) проверяют подмену метки и старого результата после перехода через границу кольца. Испорченная память и нарушение порядка не должны разрешить перезапись. Преднамеренное зависание на реальном GPU в этой серии не вызывалось.
- В финальной сборке пройдены 383 теста политики и 132 библиотечных теста при 36 пропущенных. При первом запуске Cargo трём тестам не хватало переменной `GCL_GA10X_FW_DIR`. Повтор с каталогом прошивок прошёл полностью для набора PCI. Для обеих сборок QEMU прошёл по семь сценариев модуля и две проверки инвентаризации. Предупреждения о версии pahole и пропуске BTF сохранены в журналах сборки.

## Следующий этап

1. Разнести по слотам QMD, CB0, метки и буферы. Проверить сначала две независимые команды до первого ожидания, затем несколько размеров пакетов с переходом через конец кольца. Возвращать владение каждым слотом по его собственному сигналу.
2. Выполнить на физическом канале [интерпретатор SM86](programs-gr.md) с отдельной страницей проверенных инструкций и 23 регистрами. Проверить адреса и поля констант именно для второго ядра.
3. Соединить копирование, вычисление и чтение результата событиями разных очередей. Проверить изоляцию и прекращение DMA перед освобождением ресурсов при ошибке. Затем переходить к пользовательскому интерфейсу. Распределение работ по устройствам остаётся у приложения.

## Проверка без доступа к GPU

Распаковать архив и запустить из корня под Linux с Bash, Python 3 и Rust с поддержкой edition 2024. В архив входят базовый аппаратный модуль `target/native33/baseline.ko`, заключительный `target/native/hardware/gcl_pci.ko`, лабораторный `target/native/gcl_pci.ko` и контрольные CUBIN. Модули собраны под ядро стенда. Скрипт проверяет журналы и запускает тесты без загрузки модулей. Для новых опытов с реальным железом нужны отдельные прошивки. В архив их не включали.

```bash
sha256sum --quiet -c SHA256SUMS || exit 1
set -eu
set -o pipefail
export PYTHONDONTWRITEBYTECODE=1
d=results/native33
ko=target/native/hardware/gcl_pci.ko
base=target/native33/baseline.ko
old=("$d"/native33-{reuse,stream,wrap}{a,b}.log)
new=("$d"/native33-v{single,reuse,stream,wrap1,wrap2,wrap3}{a,b}.log)
all=("${old[@]}" "${new[@]}")
python3 lab/check-stage.py --self-test --module "$base" "${old[@]}"
python3 lab/check-stage.py --self-test --module "$ko" "${new[@]}"
python3 lab/test-live-log.py --module "$base" "${old[@]}"
python3 lab/test-live-log.py --module "$ko" "${new[@]}"
python3 lab/test-live-log.py
python3 lab/gr-report.py --self-test
test "$(grep -c '34 passed; 0 failed' "$d/gr-stream-cuda-tests.log")" = 1
test "$(grep -c '^GCL_INVENTORY_PASS' "$d/inventory33-1.log")" = 2
test "$(grep -c '^GCL_STAGE_VM_PASS' "$d/stage33-1.log")" = 7
test "$(sed -n '2s/ .*//p' "$d/inventory33-1.log")" = "$(sha256sum "$base" | cut -d' ' -f1)"
cmp "$d/pre.log" "$d/steady.log"
for f in "${all[@]}"; do
    cmp "$d/pre.log" "${f%.log}.post"
    test "$(grep -c 'GCL_WPR .*normal_unload=1 after=00000000' "${f%.log}.kernel.log")" = 1
    if grep -Ei 'NVRM: Xid|AMD-Vi|IO_PAGE_FAULT|IOMMU|BUG:|AER:|WARNING:|GCL_CE_ERROR' "${f%.log}.kernel.log"; then exit 1; fi
done
cmp "$d/pre.log" "$d/post.log"
test ! -s "$d/control1-stderr.log"
test ! -s "$d/gr-stream-cuda-stderr.log"
test ! -s "$d/timed-stderr.log"
test "$(grep -c '^PASS replay' "$d/previous.log")" = 22
test "$(grep -c '383 passed; 0 failed' "$d/policy-tests.log")" = 1
test "$(grep -c '132 passed; 0 failed' "$d/api-tests.log")" = 1
test "$(grep -c '32 passed; 0 failed' "$d/gr-cuda-tests.log")" = 1
test "$(grep -c '^GCL_INVENTORY_PASS' "$d/inventory33-2.log")" = 2
test "$(grep -c '^GCL_STAGE_VM_PASS' "$d/stage33-2.log")" = 7
test "$(grep -c '^PASS universal' "$d/control1.log")" = 6
test "$(sed -n '2s/ .*//p' "$d/inventory33-2.log")" = "$(sha256sum "$ko" | cut -d' ' -f1)"
test "$(sed -n '2s/ .*//p' "$d/stage33-2.log")" = "$(sha256sum target/native/gcl_pci.ko | cut -d' ' -f1)"
logs=()
for f in "${all[@]}"; do logs+=("${f%.log}.kernel.log"); done
for bus in 01 21; do
    id="0000:$bus:00.0"
    for step in {41..44}; do
        count=1
        if [[ $step == 42 || $step == 43 ]]; then count=2; fi
        if [[ $step == 44 ]]; then count=4; fi
        test "$(grep -hF "GCL_ENGINE bdf=$id step=$step " "${logs[@]}" | wc -l)" = "$count"
    done
    for api in cuda opencl vulkan; do
        grep -Fq "PASS universal pci=$id backend=$api " "$d/control1.log"
    done
done
grep '^PASS universal' "$d/control1.log"
test "$(grep -hF 'GCL_GR_CONTEXT golden=1 compute=1 enabled=1 disabled=1 freed=2 restored=1 rc=0' "${logs[@]}"|wc -l)" = 18
test "$(grep -hF 'put=7 get=7 release=9c31028c checked=29761536' "${logs[@]}"|wc -l)" = 8
test "$(grep -hF 'dst_crc32=ce2a3de1 rc=0' "${logs[@]}"|wc -l)" = 8
for i in 1 2 3; do cmp "$d/cuda-$i.log" "$d/gr-stream-cuda.log"; done
test "$(sha256sum kernel/transform.sm86 | cut -d' ' -f1)" = 936232143ad19b73262708c9390bba291ab45a3a0f3972cbf8d74bc7af4bc1aa
test "$(sha256sum target/ga102-cubins/transform.cubin |cut -d' ' -f1)" = 95e076695f75f1a153034cfe0548833051c1c83d9ea1e9112c65cdd300ca5949
test "$(grep -c '19 passed; 0 failed' "$d/plan-tests.log")" = 1
python3 -c 'from pathlib import Path as P; import sys; k=P(sys.argv[1]).read_bytes(); t=P("kernel/transform.sm86").read_bytes(); i=P("kernel/interpreter.sm86").read_bytes(); sys.exit(0 if k.count(t)==1 and i not in k and P("target/ga102-cubins/transform.cubin").read_bytes().count(t)==1 and P("target/ga102-cubins/interpreter.cubin").read_bytes().count(i)==1 else 1)' "$ko"
tmp=$(mktemp -d)
trap 'rm -f -- "$tmp/gr-replay" "$tmp/gr-tests"; rmdir -- "$tmp"' EXIT
rustc --edition 2024 -O -D warnings --test lab/gr-program-plan.rs -o "$tmp/gr-tests"
"$tmp/gr-tests" --include-ignored >/dev/null
rustc --edition 2024 -O -D warnings --test lab/gr-cuda.rs -o "$tmp/gr-tests"
"$tmp/gr-tests" --include-ignored >/dev/null
rustc --edition 2024 -O -D warnings --test lab/gr-stream-cuda.rs -o "$tmp/gr-tests"
"$tmp/gr-tests" --include-ignored >/dev/null
rustc --edition 2024 -O -D warnings --cfg replay_only lab/gr-stream-cuda.rs -o "$tmp/gr-replay"
"$tmp/gr-replay" --replay "$d/gr-stream-cuda.log" 0000:01:00.0 0000:21:00.0
python3 lab/gr-stream-report.py --baseline-module "$base" --module "$ko" --cuda "$d/gr-stream-cuda.log" --times "$d"/time-{1..3}-{01,21}.log --baseline "$d"/native33-wrap{a,b}.log --runs "$d"/native33-vwrap{1..3}{a,b}.log | cmp "$d/comparison.log" -
cat "$d/comparison.log"
```
