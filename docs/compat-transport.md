# Выбор транспорта в gcl_compat

В сборке 1Г вызовы CUDA Driver, OpenCL и Vulkan используют общий [транспорт](../compat/src/transport.rs). При первом обращении [библиотека](../compat/src/lib.rs) фиксирует запрос и результат открытия на весь срок своей загрузки. Смена транспорта или адреса PCI блокирует следующие операции. Освобождение ранее выделенных объектов остаётся привязанным к их владельцу. Для смены маршрута запускайте новый процесс.

| `GCL_TRANSPORT` | Идентификатор | Условия и фактическое исполнение |
|---|---:|---|
| `system-vulkan` или переменная отсутствует | 1 | Обязателен `GCL_REQUIRE_PCI`. Адаптер сверяется при выборе и при открытии Vulkan Arena. Физическую очередь предоставляет системный Vulkan. |
| `gcl-kmd` | 2 зарезервирован | Требуется PCI. В этой сборке интерфейс памяти собственного модуля ещё недоступен. Открытие завершается ошибкой до перечисления устройств Vulkan. |
| `cpu-test` | 3 | Уберите `GCL_REQUIRE_PCI`. Открывается только [память CPU](../compat/src/cpu.rs) через OpenCL. Тип устройства `CL_DEVICE_TYPE_CPU`, имя `GCL CPU test memory`. У него нет адреса PCI, поддержки CUDA, Vulkan и вычислительных ядер. |

Неизвестное значение, включая пустую строку, вызывает отказ. Ошибка открытия сохраняется. Автоматический выбор `GCL_MEMORY_MODE=auto` относится только к размещению буферов внутри выбранного транспорта. Для CPU используйте `auto` или `staged`. Лимиты CPU составляют 1 024 буфера и 128 МиБ суммарно. Один буфер OpenCL ограничен 64 МиБ. Диапазоны кратны четырём байтам.

При явном выборе библиотека пишет в stderr строку `GCL_TRANSPORT` с запрошенным и фактическим путями. `GCL_TRACE_TRANSPORT=1` добавляет строки `GCL_OP` с PID, номером обращения, целью, операцией, статусом и накопительным числом отправок GPU. Трассировку отключайте для замеров. Счётчик операций включает чтение, синхронизацию и освобождение. Он не является счётчиком аппаратных команд.

Экспорт `uint32_t gclTransportV1(void)` инициализирует выбранный транспорт и возвращает фактический идентификатор либо 0 при ошибке. При явном выборе обновлённые [abi](../examples/abi.rs) и [vk_compute](../examples/vk_compute.rs) требуют этот экспорт до выполнения задания. При отсутствии `GCL_TRANSPORT` сравнение со штатной библиотекой в `abi` по-прежнему использует стандартные вызовы. `gclQueueSubmissions()` сам устройство не открывает, до инициализации возвращает `UINT64_MAX`.

## Сборка и проверка без видеокарты

Выполняйте команды из корня проекта. Чтобы сохранить прежний клиент, соберите новую библиотеку и новые примеры в отдельный каталог.

```powershell
$env:CARGO_TARGET_DIR = 'target\transport'
cargo build --offline --locked --release -p gcl-compat
cargo build --offline --locked --release --example abi --example vk_compute
$dir = (Resolve-Path target\transport\release).Path
$dll = Join-Path $dir 'gcl_compat.dll'
$abi = Join-Path $dir 'examples\abi.exe'
$vk = Join-Path $dir 'examples\vk_compute.exe'
Remove-Item Env:GCL_REQUIRE_PCI -ErrorAction SilentlyContinue
$env:GCL_TRANSPORT = 'cpu-test'
$env:GCL_TRACE_TRANSPORT = '1'
& $abi opencl $dll cpu-test
```

В Linux или WSL команды для того же контроля

```bash
export CARGO_TARGET_DIR=target/transport
cargo build --offline --locked --release -p gcl-compat
cargo build --offline --locked --release --example abi --example vk_compute
dir="$PWD/$CARGO_TARGET_DIR/release"
env -u GCL_REQUIRE_PCI GCL_TRANSPORT=cpu-test GCL_TRACE_TRANSPORT=1 \
  "$dir/examples/abi" opencl "$dir/libgcl_compat.so" cpu-test
```

Проверка использует два буфера по 4 100 байт. После заполнения второго буфера и каждой записи в первый выполняется копия 4 088 байт со смещения 4 на смещение 8. Клиент сравнивает все слова с CPU-эталоном, включая края. В локальных прогонах Windows и WSL получены `checksum=7d6aa6d9a6f496cd` и `gpu_submissions=0`. С трассировкой на весь сеанс приходится 46 операций, включая прогрев, девять измерений и освобождение.

## Контроль через прежний бинарный файл

Сохраните SHA-256 обоих клиентов и библиотеки. Для проверки отказа можно использовать синтаксически верный тестовый адрес без физического устройства. Команды ниже продолжают пример PowerShell.

```powershell
$old = (Resolve-Path target\release\examples\abi.exe).Path
Get-FileHash -LiteralPath $old,$abi,$dll
$env:GCL_REQUIRE_PCI = '0000:ff:1f.7'
$env:GCL_TRANSPORT = 'gcl-kmd'
foreach ($exe in $old,$abi) {
    foreach ($api in 'opencl','cuda') {
        & $exe $api $dll $env:GCL_REQUIRE_PCI
        if ($LASTEXITCODE -eq 0) { throw 'Unexpected success on unavailable transport' }
    }
}
& $vk $dll
if ($LASTEXITCODE -eq 0) { throw 'Unexpected Vulkan success' }
```

С новой библиотекой ожидается `requested=gcl-kmd actual=NONE` и `status=UNAVAILABLE`, без `PASS`. Прежний клиент получает ошибку своего стандартного API. Новый клиент отклоняет также старую библиотеку без `gclTransportV1`. У прежнего клиента вместе с прежней DLL механизма принудительного выбора нет.

Для положительного аппаратного контроля задайте `GCL_REQUIRE_PCI` адресом свободной проверяемой карты, выберите `GCL_TRANSPORT=system-vulkan` и повторите вызовы обоих клиентов с теми же бинарными файлами. Сверьте адрес, фактический путь и контрольные суммы. При сравнении с библиотекой производителя уберите `GCL_TRANSPORT`. Не заменяйте системные DLL или SO.

Этот контроль отделяет маршрут исполнения от клиентского API. Для подтверждения работы собственного модуля в будущем понадобятся привязанное PCI-устройство, идентификаторы сеанса и очереди и соответствующие командам завершения в журнале ядра.
