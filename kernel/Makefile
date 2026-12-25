# External x86-64 module. Use rustc from PATH, not Kbuild's kernel Rust sysroot.
obj-m := gcl_pci.o
ifeq ($(GCL_HARDWARE),1)
gcl_pci-y := bridge.o stage.o bar1_linux.o gcl_policy.o
ccflags-y += -DGCL_HARDWARE
gcl_rust_profile := --cfg gcl_hardware
else
gcl_pci-y := bridge.o stage.o bar1_linux.o virtio.o edu.o gcl_policy.o
endif
targets += gcl_policy.S policy-raw.s
clean-files += gcl_policy.S policy-raw.s

# Some distro kernels backport the combined queue descriptor API.
ifneq ($(shell grep -E '^struct virtqueue_info[[:space:]]*\{' $(srctree)/include/linux/virtio_config.h),)
CFLAGS_virtio.o += -DGCL_HAS_VIRTQUEUE_INFO
endif

# Override only the freestanding compiler, e.g. for an isolated --sysroot.
GCL_RUSTC ?= rustc
gcl_frame_flags := $(if $(filter y,$(CONFIG_FRAME_POINTER)),-C force-frame-pointers=yes)
quiet_cmd_gclrs = RUST    $@
      cmd_gclrs = $(GCL_RUSTC) $(gcl_rust_profile) --edition=2024 --target=x86_64-unknown-none --crate-type=lib \
                  -C opt-level=2 -C panic=abort -C no-redzone=yes -C code-model=kernel -C jump-tables=no $(gcl_frame_flags) \
                  -C relocation-model=static --emit=asm -o $(obj)/policy-raw.s $< && \
                  (echo '\#include <asm/linkage.h>'; \
                   sed -E '/[.]prefalign/d; s/^[[:space:]]*retq?[[:space:]]*$$/ RET/; s/\*(memset|memcmp|memcpy)@GOTPCREL\(%rip\)/\1/; s/jmpq([[:space:]]+)(memset|memcmp|memcpy)/jmp\1\2/' $(obj)/policy-raw.s) > $@ && \
                  awk '/GOTPCREL|(call|jmp)q?[[:space:]]+\*/ { print; exit 1 }' $@ || exit 1

# Linux modules use direct calls to exported memory routines, not a userspace
# GOT. Reject any unexpected indirect branches before objtool checks the object.

$(obj)/gcl_policy.S: $(src)/policy.rs $(src)/bootstrap.rs $(src)/ga10x_link.rs $(src)/edu.rs $(src)/gsp.rs $(src)/gsp_static.rs $(src)/gsp_cold.rs $(src)/gsp_registry.rs $(src)/gsp_system.rs $(src)/gsp_sequencer.rs $(src)/gsp_startup.rs $(src)/gsp_lab.rs $(src)/gsp_packet.rs $(src)/gsp_libos.rs $(src)/ga10x.rs $(src)/ga10x_start.rs $(src)/ga10x_boot.rs $(src)/ga10x_wpr.rs $(src)/trace.rs $(src)/trace_io.rs $(src)/gpfifo.rs $(src)/queue.rs $(src)/quotas.rs $(src)/upload.rs $(src)/retained.rs $(src)/peer.rs $(src)/pair_io.rs $(src)/virtio_wire.rs $(src)/nv_mmu.rs $(src)/nv_space.rs $(src)/nv_tables.rs $(src)/vram.rs $(src)/vram_lab.rs $(src)/nv_channel.rs $(src)/channel_layout.rs $(src)/channel_memory.rs $(src)/app_queue.rs $(src)/app_memory.rs $(src)/app_io.rs $(src)/compute_ga10x.rs $(src)/app_compute.rs $(src)/app_gr.rs $(src)/app_dependency.rs $(src)/app_pipeline.rs $(src)/app_exchange.rs $(src)/app_program.rs $(src)/program_code.rs $(src)/interpreter.sm86 $(src)/app_recovery.rs $(src)/transform.sm86 $(src)/byte_plan.rs $(src)/copy_plan.rs $(src)/ce.rs FORCE
	$(call if_changed,gclrs)

$(obj)/gcl_policy.o: $(obj)/gcl_policy.S
$(obj)/gcl_policy.S: $(src)/ga102_falcon.rs $(src)/ga102_booter.rs $(src)/mmu_live.rs $(src)/gsp_live.rs $(src)/gsp_seq_live.rs $(src)/gsp_vm.rs $(src)/gsp_rm_wire.rs $(src)/gsp_ce_info.rs $(src)/ce_vram.rs $(src)/pramin.rs $(src)/ce_context.rs $(src)/ce_channel.rs $(src)/ce_bind.rs $(src)/mmu_root.rs $(src)/channel_stage.rs $(src)/ce_stream.rs $(src)/ce_batch.rs $(src)/ce_tlb.rs $(src)/gr_stage.rs $(src)/gr_program.rs $(src)/gr_groups.rs $(src)/gr_batch.rs $(src)/gr_progress.rs $(src)/gr_irq.rs $(src)/irq_wake.rs $(src)/gr_context.rs $(src)/gr_wire.rs $(src)/ce_workload.rs $(src)/ga102_sec2.rs $(src)/ga102_rom.rs $(src)/inventory.rs $(src)/gsp_host.rs $(src)/qmd_v3.rs $(src)/qmd_graph.rs $(src)/ce_pushbuf.rs $(src)/mmu_pte.rs $(src)/span_alloc.rs $(src)/bar1_window.rs
