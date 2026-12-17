# Смена страницы в действующем адресном пространстве GA102

17 декабря 2026 года · EPYC · Ubuntu 7.3.0-11-generic · исходники `5dd0ae6`

**Две RTX 3090 прошли 3130 переключений PTE в действующем корне SYS.** На каждый GPU пришлось 1565 переключений. Карты проверялись последовательно. Работали собственный модуль GCL, его таблицы MMU и очередь CE с подписанной прошивкой GSP-RM R535. NVIDIA и Nouveau не управляли картами в этот момент. Для вычислений GCL проверил [образ запуска GR](gr-stage.md). Его корень не публиковался.

## Измерения

Каждое задание переносит 8192 байта по пути SYS → VRAM → SYS. Две операции копирования дают две метки завершения. В таблице объём полезных данных учитывается один раз за задание. Драйвер подаёт по два задания в группу и меняет отображение между группами.

| Шаг | Режим | Сеансов на карту | Заданий за сеанс | Проверено байт | Замен за сеанс |
|---|---|---:|---:|---:|---:|
| 30 | `--ce-remap` | 1 | 4 | 32 768 | 1 |
| 31 | `--ce-rotate` | 1 | 16 | 131 072 | 7 |
| 32 | `--ce-tlb-wrap` | 3 | 1040 | 8 519 680 | 519 |

Шаг 32 дал 520 подач, 2080 меток и два оборота кольца за сеанс. Во всех шести журналах записано `swaps=519 issued=519 ack=519 retired=519 active=1 scope=sys rc=0`. Время взято из `GCL_CE_STREAM.elapsed_ns`, от начала рабочего цикла до его окончания. Учтены подача, ожидание, смена страниц, подготовка повторных заданий и проверка данных на CPU. Загрузка GSP и возврат системного драйвера находятся за пределами интервала.

| PCI | Три замера, мс | Медиана, мс |
|---|---|---:|
| `0000:01:00.0` | 27,188 · 27,035 · 26,951 | 27,035 |
| `0000:21:00.0` | 27,364 · 27,398 · 27,395 | 27,395 |

Это время полного цикла с контролем целостности. Из него нельзя выделить стоимость одной инвалидации или вывести пропускную способность P2P. Для сравнения прежних копий с фиксированными отображениями есть [отдельное измерение](native-wide.md). Сравнение Pearl ожидает запуска программ через GCL.

## Почему результат проверяет смену отображения

1. [Rust](../kernel/ce_batch.rs) проверяет обе копии и четыре метки каждой группы, включая байты в конце страниц. Перед следующей подачей проверены GET и PUT. Канал остаётся зарегистрированным, на момент правки очередь пуста.
2. [Планировщик смены PTE](../kernel/ce_tlb.rs) принимает только ожидаемое старое отображение, номер завершённой группы и согласованные счётчики. Меняется единственная запись с индексом 10. У первого задания чередуются страницы 12 и 16 в выделении SYS. Вторая половина назначения и соседнее задание сохраняют свои отображения.
3. [Адаптер Linux](../kernel/stage.c) записывает выровненную PTE, выполняет DMA-барьер и указывает корень SYS через регистры PDB. Команда `0x80000001` сбрасывает переводы всех страниц выбранного корня. Перед новой подачей драйвер ждёт снятия Trigger и заново проверяет PTE и подготовленный образ. Поля кодируются по [описанию NVIDIA](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/535.113.01/src/common/inc/swref/published/turing/tu102/dev_vm.h#L102-L119), [выбору корня в R535](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/535.113.01/src/nvidia/src/kernel/gpu/mmu/arch/turing/kern_gmmu_tu102.c#L131-L150) и [реализации Linux](https://github.com/torvalds/linux/blob/v7.3/drivers/gpu/drm/nouveau/nvkm/subdev/mmu/vmmtu102.c#L27-L51).
4. Новая страница до запуска содержит инверсию результата. После выполнения следующей группы требуется полное совпадение новых данных и сохранность всех 4096 байт прежней страницы. `ack` учитывает снятие Trigger и проверку PTE. `retired` отмечает проверку сохранности прежних данных после очередной копии. Обе страницы остаются закреплёнными до завершения сессии.

При ошибке следующая подача запрещена. Откат PTE в работающем канале не выполняется. Драйвер запрашивает остановку и удерживает память до её подтверждения. Случаи пропущенной замены, записи через старое отображение с верными метками и повреждения сохранённой страницы проверены в [эмуляторе на CPU](../kernel/ce_wide_tests.rs). На платах намеренная ошибка MMU не создавалась.

## Что проверено дополнительно

- Получено 14 успешных аппаратных журналов, включая по одному повтору шагов 28 и 29 на каждой плате. В каждом случае штатно снята защита WPR, обе карты возвращены под NVIDIA. Нет Xid, AER, ошибок IOMMU или предупреждений ядра в сохранённых интервалах. Тесты не охватывают одновременную работу двух корней или отзыв памяти у активного клиента.
- В 10 сеансах шагов 30–32 образ GR сохранил все 53 248 байт. Отдельно под NVIDIA проведены [проверка вычислений и чтение CB0](gr-stage.md). Обе серии контрольных запусков CUDA, OpenCL и Vulkan прошли для каждого PCI-адреса.
- В аппаратной и лабораторной сборках прошли по 365 проверок. В отдельном запуске библиотеки прошли 132 теста, 36 пропущены. Сборщик предупредил о различии версий pahole. В QEMU проверены семь сценариев подготовки и два обхода устройств. Оба анализатора повторно приняли все 28 журналов предыдущей серии со старым модулем.
- SHA-256 аппаратного модуля равен `3e31d27f60ee9b20f962ceb528b29dad8dafb6d5a53c79e21119562ed4564a20`. В архив включены исходники, два модуля, cubin, журналы и контрольные суммы. Для сборки с нуля прошивки нужны отдельно.

## Проверка архива без GPU

Запустить в Bash из корня распакованного архива на Linux с Python 3 и Rust, поддерживающим редакцию 2024. Код проверяет хеши, воспроизводит анализ журналов и запускает CPU-тесты. Модули ядра не загружаются.

```bash
sha256sum --quiet -c SHA256SUMS || exit 1
set -eu
set -o pipefail
d=results/native31
ko=target/native/hardware/gcl_pci.ko
all=("$d"/native31-{remap1,remap2,rotate1,rotate2,tlb1,tlb2,tlb3,tlb4,tlb5,tlb6,striped1,striped2,scatter1,scatter2}.log)
python3 lab/check-stage.py --self-test --module "$ko" "${all[@]}"
python3 lab/test-live-log.py --module "$ko" "${all[@]}"
python3 lab/test-live-log.py
python3 lab/ce-stream-report.py --self-test
for f in "${all[@]}"; do
    cmp "$d/pre.log" "${f%.log}.post"
    test "$(grep -c 'GCL_WPR .*normal_unload=1 after=00000000' "${f%.log}.kernel.log")" = 1
    if grep -Ei 'NVRM: Xid|AMD-Vi|IO_PAGE_FAULT|IOMMU|BUG:|AER:|WARNING:|GCL_CE_ERROR' "${f%.log}.kernel.log"; then exit 1; fi
done
cmp "$d/pre.log" "$d/post.log"
test ! -s "$d/control1-stderr.log"
test ! -s "$d/gr-cuda-stderr.log"
test ! -s "$d/control2-stderr.log"
test "$(grep -c '^PASS universal' "$d/control2.log")" = 6
test "$(grep -c '^PASS replay' "$d/previous.log")" = 28
test "$(grep -c '365 passed; 0 failed' "$d/policy-tests.log")" = 1
test "$(grep -c '132 passed; 0 failed' "$d/api-tests.log")" = 1
test "$(grep -c '24 passed; 0 failed' "$d/gr-tests.log")" = 1
test "$(grep -c '^GCL_INVENTORY_PASS' "$d/inventory31-1.log")" = 2
test "$(grep -c '^GCL_STAGE_VM_PASS' "$d/stage31-1.log")" = 7
test "$(grep -c '^PASS universal' "$d/control1.log")" = 6
test "$(sed -n '2s/ .*//p' "$d/inventory31-1.log")" = "$(sha256sum "$ko" | cut -d' ' -f1)"
test "$(sed -n '2s/ .*//p' "$d/stage31-1.log")" = "$(sha256sum target/native/gcl_pci.ko | cut -d' ' -f1)"
logs=()
for f in "${all[@]}"; do logs+=("${f%.log}.kernel.log"); done
for bus in 01 21; do
    id="0000:$bus:00.0"
    for step in 28 29 30 31 32; do
        count=1
        if [[ $step == 32 ]]; then count=3; fi
        test "$(grep -hF "GCL_ENGINE bdf=$id step=$step " "${logs[@]}" | wc -l)" = "$count"
    done
    for api in cuda opencl vulkan; do
        grep -Fq "PASS universal pci=$id backend=$api " "$d/control1.log"
        grep -Fq "PASS universal pci=$id backend=$api " "$d/control2.log"
    done
done
grep '^PASS universal' "$d/control1.log"
test "$(grep -hF 'GCL_GR_STAGE pages=13 mapped=8 text=512 words=1024 checked=53248 published=0 submitted=0 rc=0' "${logs[@]}"|wc -l)" = 10
test "$(grep -hF 'GCL_CE_TLB swaps=519 issued=519 ack=519 retired=519 active=1 scope=sys rc=0' "${logs[@]}"|wc -l)" = 6
test "$(sha256sum kernel/transform.sm86 | cut -d' ' -f1)" = 936232143ad19b73262708c9390bba291ab45a3a0f3972cbf8d74bc7af4bc1aa
test "$(sha256sum target/ga102-cubins/transform.cubin |cut -d' ' -f1)" = 95e076695f75f1a153034cfe0548833051c1c83d9ea1e9112c65cdd300ca5949
tmp=$(mktemp -d)
trap 'rm -f -- "$tmp/gr-replay" "$tmp/gr-tests"; rmdir -- "$tmp"' EXIT
rustc --edition 2024 -O -D warnings --test lab/gr-cuda.rs -o "$tmp/gr-tests"
"$tmp/gr-tests" --include-ignored >/dev/null
rustc --edition 2024 -O -D warnings --cfg replay_only lab/gr-cuda.rs -o "$tmp/gr-replay"
"$tmp/gr-replay" --replay "$d/gr-cuda.log" 3 0000:01:00.0 0000:21:00.0
for bus in 01 21; do
    "$tmp/gr-replay" --check-debug "$d/gr-debug-$bus.log" "0000:$bus:00.0"
done
```
