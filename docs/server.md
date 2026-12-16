# Проверка на EPYC

## Windows, сборка и тесты без GPU

В PowerShell на win-epyc, x64 Rust MSVC 1.100.1. Пакеты для Cargo.lock есть в кэше сервера. При первой сборке на другой машине потребуется cargo fetch --locked.

```powershell
Set-Location E:\gpu-compute-lab
$env:Path = "$HOME\.cargo\bin;" + $env:Path
cargo test --locked --offline --workspace --all-targets
cargo test --locked --offline --doc
cargo build --release --locked --offline --workspace --lib --bins --examples
.\target\release\gcl.exe list
```

Для проверки [майнингового теста и совместимости](mining.md) используйте собранные примеры. Для работы с несколькими GPU см. [команды и результаты проверок](scheduler-amd.md). Журналы на EPYC находятся в `results` под именами `scheduler-tests.log`, `scheduler-oracles.log`, `vm-scheduler.log`, `amd-scheduler.log`, `multi-*.log` и `paired-*.log`. В гостевой ВМ сценарий требует подтверждения тестов планировщика, протокола и модели AMD. Доступ к физическим GPU для этого не нужен.

Тесты live_cuda и сравнение с внешними векторами nv_oracle и mmu_oracle по умолчанию пропущены. Команда list отдельно перечисляет адаптеры CUDA, OpenCL и Vulkan. Совпадение индексов не гарантируется. Windows-путь CUDA проверяет LUID и адрес через D3DKMT. Обычный Linux-путь сверяет vendor и привязку к nvidia через sysfs. Для TCC и WSL этот вариант проверки CUDA не предназначен.

Для сверки кодировщиков с закреплённой ревизией в references/nvdriver выполните без GPU

```powershell
cargo test --locked --offline --test nv_oracle --test mmu_oracle -- --ignored --nocapture
```

## Выделенная карта Windows

```powershell
powershell -NoProfile -File .\lab\smoke-gpu.ps1 -Pci 0000:21:00.0
powershell -NoProfile -File .\lab\smoke-gpu.ps1 -Pci 0000:21:00.0 -VmmOnly
powershell -NoProfile -File .\lab\smoke-gpu.ps1 -Pci 0000:21:00.0 -TimelineOnly
powershell -NoProfile -File .\lab\smoke-gpu.ps1 -Pci 0000:21:00.0 -UniversalOnly
```

Пример использует адрес, проверенный на EPYC 16 декабря. Сценарий рассчитан на NVIDIA WDDM с OpenCL и nvidia-smi. Он подбирает индексы по PCI-адресу и отказывается от нагрузки при активности, занятой памяти более 32 MiB или неоднозначном сопоставлении. Проверка состояния не резервирует устройство. GCL_REQUIRE_PCI проверяется внутри каждого дочернего процесса перед созданием контекста, включая OpenCL через cl_khr_pci_bus_info. Ручные вызовы check и compare не проверяют простой. Для повторения на общем сервере используйте сценарий.

- check выполняет каждый тест на 1, 255, 256, 257 и 65 537 словах с 1, 7 и 33 запусками. Пустые буферы и нулевое число шагов отклоняются. Сравниваются все слова.
- compare использует один контекст, один поток и общий буфер в обоих режимах. В Direct выполняется K вызовов cuLaunchKernel. В Graph те же K запусков захватываются один раз, затем исполняются через cuGraphLaunch. При смене K граф пересоздаётся. Смена входных данных сохраняет граф. Сравнение с CPU идёт вне таймера.
- Каждая серия оставляет журнал команд, stdout, stderr, измерения CSV и summary.json в отдельном подкаталоге results. Пара 0 исключена из медиан. Ошибка теста, пропущенная строка или тайм-аут прерывают сценарий.

Вариант -VmmOnly запускает две отдельные проверки управления памятью, vmm и compute-vmm. Результат включает размеры, количество запусков и проверок, успешную очистку и SHA-256 бинарника. Подробности в [отчёте](queue-vmm.md).

Вариант -TimelineOnly запускает timeline и crossing. Первый проверяет порядок между двумя потоками CUDA, включая переход через ноль. Второй повторяет на четырёх блоках CUDA VMM сценарий ядра из kernel/copy_plan.rs. Нужна поддержка 32-битных операций Stream Memory Operations V2 и VMM. Подробности и границы проверки изложены в [отчёте о канале](channel-ga10x.md).

Отдельная проверка пользовательского PTX и обработки ошибок VMM на уже проверенной свободной карте. Уточните актуальный CUDA-индекс по list. Переменные действуют только в дочернем процессе PowerShell.

```powershell
powershell -NoProfile -Command {
    $env:GCL_REQUIRE_PCI = "0000:21:00.0"
    $env:GCL_CUDA_INDEX = "1"
    cargo test --release --locked --offline --test live_cuda -- --ignored --test-threads=1
}
```

Вариант `-VulkanOnly` выполняет три проверки Vulkan с привязкой по PCI, включая [подбор группы](vulkan.md). Вариант -UniversalOnly проверяет автоматический выбор, OpenCL и CUDA на одной свободной NVIDIA. Для каждого режима он также запускает examples/portable.rs и сравнивает контрольную сумму. Нужна сборка с --examples. Для AMD и других устройств без nvidia-smi используйте [переносимый CLI](universal.md).

Контракт библиотеки в src/driver.rs. Adapter::queue_with_program принимает доверенный OpenCL C и опциональный PTX. Прямой интерфейс Queue::with_ptx сохранён. Размер блока CUDA 256, одна сетка по X. Хвост проверяет ядро. Ответственность за память и завершение внешнего кода несёт вызывающая сторона.

## Модуль ядра в изолированной ВМ

```powershell
powershell -NoProfile -File .\lab\smoke-vm.ps1
```

На сервере подготовлены target/vm/vmlinuz, initrd.gz, gcl_pci.ko и gcl-tests. Сценарий запускает QEMU x86_64 TCG с 384 MiB RAM, без дисков, сети, общих каталогов и передачи физических PCI-устройств. Тайм-аут 90 секунд. Хеши модуля и тестовой программы внутри initrd сверяются с отдельными файлами. Образ включает статические тесты Rust, в том числе транспорт Nouveau на memfd. После изменения kernel/, src/ или lab/init.sh пересоберите образ. Для сборки нужны также Cargo, статическая libc и закэшированные зависимости Cargo.lock. cargo clean удалит и target/vm.

Пересборка в Linux x86_64. На этой машине применялся WSL Ubuntu, на EPYC WSL не установлен. Нужны Bash, make, gcc-12, binutils, curl, dpkg-deb, libelf, gzip, Rust и компоненты x86_64-unknown-none. Из корня копии проекта на Linux:

```bash
rustup target add x86_64-unknown-none
bash lab/build-vm.sh
scp target/vm/{vmlinuz,initrd.gz,gcl_pci.ko,gcl-tests} epyc-windows:E:/gpu-compute-lab/target/vm/
```

Для scp нужен настроенный SSH-алиас. При запуске из WSL передачу можно выполнить через scp.exe на стороне Windows. Скрипт загружает пакеты Debian с фиксированными SHA-256 и распаковывает их в отдельный временный каталог. Сборка привязана к Linux 6.1.0-50-cloud-amd64, без установки пакетов и модулей на хост. Kbuild собирает мост и ассемблер Rust с макросом возврата RET ядра. Без отладочного vmlinux сборка пропускает BTF. Кэш можно задать через GCL_CACHE. Флаг --pack-only упаковывает имеющийся kernel/gcl_pci.ko без проверки свежести исходников.

## Границы модуля

По умолчанию таблица PCI пуста. Режим lab=1 разрешает 1234:1111 в гостевой системе. Использованы [карта регистров QEMU](https://www.qemu.org/docs/master/specs/standard-vga.html) и [интерфейсы ввода-вывода Linux](https://docs.kernel.org/driver-api/device-io.html). Модуль проверяет DISPI ID через BAR2, отображает последние 4096 байт BAR0 и принимает только числовой seed. Для каждого слова он сохраняет значение, записывает два противоположных шаблона с чтением и восстанавливает исходное значение с проверкой. При несовпадении останавливает тест до повторной загрузки. Ввод произвольных адресов отсутствует.

Дополнительно в lab=1 модуль обслуживает virtio-gpu-pci 1af4:1050 на 0000:00:03.0. В initrd включены пять модулей virtio из того же пакета ядра. Проверяются немедленная отправка, искусственное прерывание с четырьмя неподтверждёнными командами, сброс и повторная отправка пакетами по четыре. В обеих строках GCL_QUEUE и в GCL_INJECT сценарий проверяет поле shadow_bytes=6912. Это отдельная проверка модели NVIDIA на CPU внутри гостевого ядра.

Режим bdf для свободного физического устройства ограничен обнаружением и gcl_info. Он не выполняет MMIO и не снимает действующую привязку. lab и bdf несовместимы. Не использовать рабочую карту для отладки PCI-привязки. Следующий физический стенд требует Linux с отдельной картой, сохранённым доступом к консоли хоста и проверенным возвратом к штатной загрузке. Сначала сверить PCI ID, класс и BAR без записи. Прямой доступ к очередям физических NVIDIA собственный модуль пока не выполняет.
