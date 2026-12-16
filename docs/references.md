# Исходники для изучения

## Основной ориентир

[nvdriver](https://github.com/nvdriver/nvdriver/tree/3222e0c6abdaee895f7df4b52284884eafa74a8d) — альтернативный модуль ядра Linux на Rust для NVIDIA. На сервере размещён отдельный поверхностный клон в references/nvdriver. Зафиксированная ревизия 3222e0c6abdaee895f7df4b52284884eafa74a8d. Для восстановления на другой машине клонировать https://github.com/nvdriver/nvdriver.git в этот каталог и выбрать указанный коммит. Папка исключена из родительского репозитория.

Порядок изучения внутри клона:

1. README.md и docs/PARITY_AND_UNLOCKS.md — разделить проверенные авторами конфигурации, заявленную поддержку и результаты при изменённых частотах. Сравнение с CUDA не означает замену самой libcuda.
2. abi/, kernel-open/, src/nvidia/ и src/common/ — проследить создание контекста, выделение буфера, отправку работы и завершение. Для каждого перехода отметить, происходит ли он один раз, на каждую очередь или на каждое задание.
3. tests/, gpu-trials/ и reports/ — сопоставить тесты с конкретными GPU и версиями. Отдельно выписать неподдерживаемые операции и зависимости от компонентов производителя.
4. Корневой LICENSE содержит MIT. Перед переносом конкретных файлов проверить NOTICE.txt, licenses/ и заголовки файлов. В стартовый проект чужой код не включён.

## Для сопоставления

- [Официальные модули NVIDIA](https://github.com/NVIDIA/open-gpu-kernel-modules) — границы модуля ядра, совместимость с GSP и библиотеками соответствующего выпуска.
- [tinygrad](https://docs.tinygrad.org/runtime/) — разные интерфейсы выполнения для одного производителя и повторное использование общих абстракций.
- [AMD ROCm](https://github.com/ROCm/rocm-systems) и [AMDGPU](https://github.com/torvalds/linux/tree/master/drivers/gpu/drm/amd) — разделение пользовательского runtime и ядра.
- [Intel Compute Runtime](https://github.com/intel/compute-runtime) — пользовательская реализация Level Zero и OpenCL.
- [CUDA Rust](https://github.com/NVIDIA/cuda-rust) — пример Rust API для штатного пути.
- [Nsight Systems](https://docs.nvidia.com/nsight-systems/UserGuide/index.html) и [Nsight Compute](https://docs.nvidia.com/nsight-compute/ProfilingGuide/index.html) — временная шкала и отдельный анализ вычислительных ядер.

Это список ориентиров. Независимых измерений производительности перечисленных проектов пока нет.
