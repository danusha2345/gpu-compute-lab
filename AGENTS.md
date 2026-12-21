# GPU Compute Lab — Правила разработки

## Язык разработки: Rust-first (обязательное правило)

**Драйвер `gpu-compute-lab` пишется на Rust.**

- **Ядро (kernel-mode):** `no_std` модули в `kernel/` (компилируются `rustc` в `gcl_policy.obj` через `win/gcl_kmdf/build.cmd` с пустым `GCL_NO_RUSTC`; на Linux — freestanding объектный модуль через `kernel/Makefile`).
- **User-mode рантайм, утилиты и новые подсистемы:** пишутся на Rust (`src/`, `compat/`, `win/gcl_nvml_rs`, `win/gcl_cuda_rs` и последующие крейты, линкуемые как `staticlib`/`rlib`).
- **Граница C:** C допускается **только** для тонкой FFI-прослойки к Windows KMDF/WDF API (`win/gcl_kmdf/driver.c`, `win/gcl_kmdf/policy_shim.c`), минимальных `.def`/FFI-обёрток DLL и уже существующих legacy-файлов (`gcl_hw.c`, `gcl_nvcuda.c`, `gcl_nvml.c`) в процессе их постепенного переноса на Rust.
- **Запрещено** добавлять новые C-утилиты, C-пробники (`test_*.c`), новые парсеры или конечные автоматы на C. Любые новые модули, тесты и probe-бинарники пишутся на Rust (допускаются только минимальные `.cu` тестовые ядра для `nvcc`).

## Универсальность (ноль хардкодов под RTX 3090)

- Все телеметрические запросы, лимиты питания/частот/напряжения/температур/вентиляторов, P-state, а также размеры VRAM-арен (включая Graph Arena) должны выводиться динамически из аппаратных возможностей и ответов GSP-RM для любых архитектур Turing / Ampere / Ada / Hopper / Blackwell (`4..80+ GiB` VRAM).

## Сборка и тестирование

- Юнит-тесты Rust:
  - `cargo test --lib`
  - `cargo test --test pci_policy`
  - `cargo test --workspace`
- Сборка Windows-драйвера (`gcl_kmdf.sys`):
  - Обязательно очищать `GCL_NO_RUSTC` перед сборкой при любых правках `kernel/*.rs`:
    `set GCL_NO_RUSTC= && call win\gcl_kmdf\build.cmd`
  - Увеличивать `DriverVer` в `win/gcl_kmdf/gcl_kmdf.inf` при каждой новой сборке ядра.
- Сборка user-mode DLL:
  - `win\gcl_kmdf\build_nvml.cmd` (собирает Rust-крейт `win/gcl_nvml_rs` и линкует `nvml.dll`).
  - `win\gcl_kmdf\build_nvcuda.cmd` (линкует `nvcuda.dll`, включая Rust-крейт `win/gcl_cuda_rs` при его подключении).

## Безопасность на тестовом хосте (`win-epyc`)

- Не модифицировать системные NVIDIA DLL в `C:\Windows\System32`.
- Держать GPU 0 постоянно на `nv_dispi.inf`; переключать только тестовую GPU 1 через `win\gcl_kmdf\bind_pci.exe` (пауза 5 с после `gcl_kmdf.inf`, 3 с после `nv_dispi.inf`).
- После любой аппаратной проверки обязательно возвращать **обе** GPU на `nv_dispi.inf` и проверять обе в `nvidia-smi -L`.
- Не коммитить временные логи, артефакты сборки, probe-бинарники и посторонние untracked-файлы (`lab/*`).