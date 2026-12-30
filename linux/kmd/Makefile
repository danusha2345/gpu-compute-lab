obj-m := gcl_kmd.o
gcl_kmd-y := gcl_kmd_linux.o gcl_hw.o gcl_policy_shim_linux.o gcl_policy.o \
             gcl_gpu_unlock_linux.o \
             gpu_unlock/falcon.o gpu_unlock/firmware_610.o gpu_unlock/gfw_eval.o \
             gpu_unlock/layout_610.o gpu_unlock/payload.o gpu_unlock/prep_610.o \
             gpu_unlock/recipes.o gpu_unlock/unlock_610.o gpu_unlock/vbios_610.o

ccflags-y += -I$(src) -I$(src)/gpu_unlock -DGCL_HARDWARE -Wno-unused-function -Wno-unused-variable -Wno-missing-prototypes -Wno-missing-declarations -Wno-declaration-after-statement -Wno-multichar
ifeq ($(GCL_ENABLE_DRM_KMS),1)
ccflags-y += -DGCL_ENABLE_DRM_KMS
endif

targets += gcl_policy.S policy-raw.s
clean-files += gcl_policy.S policy-raw.s

GCL_RUSTC ?= rustc
gcl_frame_flags := $(if $(filter y,$(CONFIG_FRAME_POINTER)),-C force-frame-pointers=yes)

quiet_cmd_gclrs = RUST    $@
      cmd_gclrs = $(GCL_RUSTC) --cfg gcl_hardware --edition=2024 --target=x86_64-unknown-none --crate-type=lib \
                  -C opt-level=2 -C panic=abort -C no-redzone=yes -C code-model=kernel -C jump-tables=no $(gcl_frame_flags) \
                  -C target-feature=+retpoline,+retpoline-external-thunk -C relocation-model=static --emit=asm -o $(obj)/policy-raw.s $< && \
                  (echo '\#include <asm/linkage.h>'; \
                   sed -E '/[.]prefalign/d; s/^[[:space:]]*retq?[[:space:]]*$$/ RET/; s/movq[[:space:]]+(memset|memcmp|memcpy)@GOTPCREL\(%rip\),/leaq\t\1(%rip),/; s/\*(memset|memcmp|memcpy)@GOTPCREL\(%rip\)/\1/; s/jmpq([[:space:]]+)(memset|memcmp|memcpy)/jmp\1\2/' $(obj)/policy-raw.s) > $@ && \
                  awk '/GOTPCREL|(call|jmp)q?[[:space:]]+\*/ { print; exit 1 }' $@ || exit 1

$(obj)/gcl_policy.S: $(src)/rs/policy.rs FORCE
	$(call if_changed,gclrs)

$(obj)/gcl_policy.o: $(obj)/gcl_policy.S
