# External x86-64 module. Use rustc from PATH, not Kbuild's kernel Rust sysroot.
obj-m := gcl_pci.o
gcl_pci-y := bridge.o gcl_policy.o
targets += gcl_policy.S policy-raw.s
clean-files += gcl_policy.S policy-raw.s

quiet_cmd_gclrs = RUST    $@
      cmd_gclrs = rustc --edition=2021 --target=x86_64-unknown-none --crate-type=lib \
                  -C opt-level=2 -C panic=abort -C no-redzone=yes -C code-model=kernel \
                  -C relocation-model=static --emit=asm -o $(obj)/policy-raw.s $< && \
                  (echo '\#include <asm/linkage.h>'; \
                   sed -E '/[.]prefalign/d; s/^[[:space:]]*retq?[[:space:]]*$$/ RET/' $(obj)/policy-raw.s) > $@

$(obj)/gcl_policy.S: $(src)/policy.rs FORCE
	$(call if_changed,gclrs)

$(obj)/gcl_policy.o: $(obj)/gcl_policy.S
