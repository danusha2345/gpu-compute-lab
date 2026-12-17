# Внешние программы на канале GR

17 декабря 2026 г. • EPYC, Ubuntu 7.3.0-11-generic • две RTX 3090 GA102 • шаг 52

**Один аппаратный модуль GCL без пересборки выполнил три разных программы на каждой карте.** В шести сеансах через параметр загрузки переданы инструкции извне. Код SM86 общий для всех запусков. В момент работы канала GR обе карты принадлежали GCL, системные драйверы NVIDIA, Nouveau и gcl_direct были выгружены. Для запуска по-прежнему требуются подписанные прошивки NVIDIA GSP-RM. Платы выполняли вычисления по очереди.

| Вход | Инструкций | CRC32 всей DST на обеих платах | PCI 01, мкс | PCI 21, мкс |
|---|---:|---|---:|---:|
| XOR, сравнение и выбор направления сдвига | 7 | `72eadef3` | 137,262 | 137,982 |
| Возврат входного слова | 1 | `8a965cb4` | 137,311 | 137,932 |
| 255 сложений и возврат | 256 | `101aebc1` | 204,242 | 203,822 |

Один замер подачи и ожидания на каждое сочетание программы и платы. Времена включают первое обращение к каналу. Сравнение производительности требует отдельных серий. Результат первой программы совпал с [контролем CUDA](native-gr-client.md). Две другие сверены с независимым расчётом CPU. Суммы отличаются от старых встроенных профилей из-за метки в неактивном хвосте.

## Интерфейс и ограничения

[Утилита Rust](../lab/gr-client.rs) читает из stdin двоичные инструкции по 8 байт в формате [клиента GCL](../src/native_queue.rs). Максимум 256 инструкций. Выводит строку hex в stdout и ожидаемую CRC32 в stderr. Например, после сборки командой `rustc --edition 2024 -O lab/gr-client.rs -o /tmp/gr-client` можно проверить файл через `/tmp/gr-client < program.bin`. В архиве сохранены три точные последовательности в `results/native37/*-code.log`.

В [стендовом сценарии](../lab/bind-test.sh) режим `--gr-client=HEX` передаёт байткод в `gr_client` при загрузке модуля. Этот интерфейс предназначен только для выделенного стенда с простаивающими картами. Сценарий временно останавливает графический вход. Байткод виден в аргументах процесса. В нём не следует размещать секреты.

[PCI-адаптер](../kernel/stage.c) декодирует отдельную копию до привязки устройств. [Код Rust](../kernel/gr_program.rs) проверяет инструкции и заранее вычисляет CRC32. Перед передачей проверяются границы, отсутствие пересечения памяти команд с образом и содержимое страниц. После запуска обязательны GET, RELEASE0 `9c310089`, барьер DMA и сверка всех 61 440 байт образа. Во всех сеансах освободилась резервная копия GR, снимки устройств совпали с исходными, обе карты вернулись в NVIDIA 580.178.04. Шесть проверок CUDA, OpenCL и Vulkan прошли.

В каждом сеансе запускается одна программа, 129 активных слов, две группы по 128 потоков, тестовые данные в SYS. Адреса и дескрипторы принадлежат драйверу. Обработчик постоянной клиентской очереди Store пока не связан с этим входом. Следующий этап предполагает хранение снимка до завершения задания и повторные запуски на одном канале. Параллельная задача для VRAM — резервировать по две страницы на слот и проверить загрузку и чтение через PRAMIN до объединения CE и GR.

## Повторная проверка без GPU

Команды выполняются в Linux из корня распакованного архива. Они сверяют журналы с независимым расчётом, пересобирают клиент и проверяют подготовку образа. Файлы модулей не загружаются. В журнале сборки есть предупреждение о различии версий pahole с ядром стенда. Для других ядер требуется отдельная сборка.

```bash
sha256sum --quiet -c SHA256SUMS || exit 1
set -euo pipefail
export PYTHONDONTWRITEBYTECODE=1
d=results/native37
ko=target/native37/hardware/gcl_pci.ko
test "$(sha256sum "$ko" | cut -d' ' -f1)" = a8148cced754582d3ab7636502f3fc70922dc0796ea27246c931ddd9af9e0933
python3 lab/gr-client-report.py --module "$ko" --dir "$d" 0000:01:00.0 0000:21:00.0
python3 lab/test-live-log.py --gr-client --module "$ko" "$d"/native37-client{a,b}.log
python3 lab/gr-backup-check.py --self-test
bash lab/test-bind-recovery.sh
cmp "$d/memory.log" "$d/memory-post.log"
test "$(grep -c '^PASS synthetic' "$d/synthetic.log")" = 99
for f in hardware lab policy; do grep -q '393 passed; 0 failed' "$d/$f.log"; done
temp=$(mktemp -d)
trap 'rm -f "$temp/encode" "$temp/tests" "$temp/reference"; rmdir "$temp"' EXIT
rustc --edition 2024 -D warnings -O lab/gr-client.rs -o "$temp/encode"
rustc --edition 2024 -D warnings --test lab/gr-client.rs -o "$temp/tests"
"$temp/tests"
for name in one client full; do
    f="$d/$name-code.log"
    python3 -c 'import sys; sys.stdout.buffer.write(bytes.fromhex(sys.stdin.read()))' < "$f" | "$temp/encode" 2>"$temp/reference" | cmp - "$f"
    grep -Fq "$(cat "$temp/reference")" <(python3 lab/gr-client-report.py --module "$ko" --dir "$d" 0000:01:00.0 0000:21:00.0)
done
rustc --edition 2024 -D warnings -O --test lab/gr-program-plan.rs -o "$temp/tests"
"$temp/tests" --include-ignored
for b in 01 21; do
    for api in cuda opencl vulkan; do
        grep -Fq "PASS universal pci=0000:$b:00.0 backend=$api " "$d/control1.log"
    done
done
grep '^PASS universal' "$d/control1.log"
```
