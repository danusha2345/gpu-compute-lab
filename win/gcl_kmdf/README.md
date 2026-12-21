# Windows KMDF Driver & Runtime (`win/gcl_kmdf`)

## Политика Rust-first

Драйвер `gpu-compute-lab` пишется на **Rust** (`no_std` в ядре + Rust `staticlib`/`rlib` крейты в user-mode). Подробные правила зафиксированы в [../../AGENTS.md](../../AGENTS.md).

- `../../kernel/policy.rs` и подмодули (`gsp*.rs`, `gr_wire.rs`, ...) — ядро протокола GSP-RM, очередей, MMU и политик безопасности; компилируется `rustc` в `gcl_policy.obj`.
- `../gcl_nvml_rs` — pure-Rust (`#![cfg_attr(not(test), no_std)]`, без внешних зависимостей) крейт для NVML-телеметрии, управления питанием/частотами/напряжением/вентиляторами/термалимитами и трансляции R580/R595 ↔ R535 для приватной таблицы экспорта Rigel.
- `driver.c`, `policy_shim.c` — тонкая FFI-прослойка к Windows KMDF 1.33 / WDF API.
- `gcl_hw.c`, `gcl_nvcuda.c`, `gcl_nvml.c` — существующие legacy C-файлы, поэтапно переносимые на Rust. Новая логика, тесты и утилиты на C не добавляются.

## Сборка

```bat
:: Обязательно сбрасывать GCL_NO_RUSTC при изменениях в kernel\*.rs
set GCL_NO_RUSTC=
call win\gcl_kmdf\build.cmd

:: NVML (собирает Rust-крейт win\gcl_nvml_rs и линкует nvml.dll)
call win\gcl_kmdf\build_nvml.cmd

:: CUDA driver shim (nvcuda.dll)
call win\gcl_kmdf\build_nvcuda.cmd
```

## Безопасное тестирование на dual-GPU стенде

- **Не изменять** системные DLL в `C:\Windows\System32`.
- GPU 0 всегда оставлять на `nv_dispi.inf`.
- Переключать только тестовую GPU 1 через `bind_pci.exe` (пауза 5 с после `gcl_kmdf.inf`, 3 с после `nv_dispi.inf`).
- По завершении тестов вернуть **обе** карты на `nv_dispi.inf` и убедиться, что обе видны в `nvidia-smi -L`.