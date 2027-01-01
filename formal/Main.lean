import GclVerify

open GclVerify

def checkBool (label : String) (ok : Bool) : IO Nat := do
  if ok then
    IO.println s!"  [PASS] {label}"
    return 0
  else
    IO.println s!"  [FAIL] {label}"
    return 1

def main : IO UInt32 := do
  IO.println "=== GCL6 Lean 4 Formal Verification Conformance Vectors ==="
  let mut fails : Nat := 0

  -- 1. MMU PTE / Walk (480 GiB PA roundtrip & VA bijection)
  let pa480g : BitVec 64 := (480#64 <<< 30) - (2#64 <<< 20)
  fails := fails + (← checkBool "MMU pteVid 480 GiB roundtrip" (MmuPte.decodePteVidPa (MmuPte.pteVid pa480g) == pa480g))
  fails := fails + (← checkBool "MMU vaIndices max valid (504*256*512-1)" (MmuPte.mmuVaIndices (MmuPte.GCL_MMU_BIG_MAX_PAGES - 1) == some (503, 255, 511)))
  fails := fails + (← checkBool "MMU vaIndices OOB rejected" (MmuPte.mmuVaIndices MmuPte.GCL_MMU_BIG_MAX_PAGES == none))

  -- 2. GPU Unlock Gates (RTX 3090 0xb72000a1, TU106, TU116, GB202, GB21x, TPC, BME)
  let q3090 := UnlockGates.quadroPlan 0xB72000A1#32 0xFFFFFFFF#32 0#32
  fails := fails + (← checkBool "UnlockGates RTX 3090 (0xb72000a1) Quadro 0x823808" (q3090.supported && q3090.canWrite && q3090.quadroReg == 0x00823808#32))
  fails := fails + (← checkBool "UnlockGates RTX 3090 verify 0x300" (UnlockGates.quadroVerify 0x03900888#32 0x300#32))
  fails := fails + (← checkBool "UnlockGates TU106 Quadro 0x409654" ((UnlockGates.quadroPlan 0x166000A1#32 0xFF#32 0#32).quadroReg == 0x00409654#32))
  fails := fails + (← checkBool "UnlockGates TU116 skipped" (!(UnlockGates.quadroPlan 0x168000A1#32 0xFF#32 0#32).supported))
  fails := fails + (← checkBool "UnlockGates GB202 skipped" (!(UnlockGates.quadroPlan 0x1B2000A1#32 0xFF#32 0#32).supported))
  fails := fails + (← checkBool "UnlockGates GB21x skipped" (!(UnlockGates.quadroPlan 0x212000A1#32 0xFF#32 0#32).supported))
  fails := fails + (← checkBool "UnlockGates TPC safe mask filters defective+cp" (UnlockGates.tpcSafeMask 0xFF#32 0x05#32 0x12#32 0xFF#32 == 0xE8#32))
  fails := fails + (← checkBool "UnlockGates BridgeMaster 0x0003->0x0007->0x0003" (
    match UnlockGates.bmePlanNewCmd 0x0003#16 with
    | some (0x0007#16, true) => (UnlockGates.bmeRestorePlan 0x0003#16 0x0007#16) == some (0x0003#16, true)
    | _ => false))

  -- 3. BAR1 Window (24 GiB RTX 3090 & 480 GiB ReBAR)
  let bPlan := Bar1Window.bar1Plan (256 * 1024 * 1024) (24 * 1024 * 1024 * 1024)
    (512 * 1024 * 1024) (23 * 1024 * 1024 * 1024) (512 * 256) ((23 * 1024 - 512) * 256)
  fails := fails + (← checkBool "BAR1 24 GiB RTX 3090 plan valid" bPlan.isSome)

  -- 4. VaspaceLayout (4..480 GiB)
  let gib := 1024 * 1024 * 1024
  let mib := 1024 * 1024
  let v4 := VaspaceLayout.planArenas (4 * gib) (4 * gib - 512 * mib) (64 * mib) (4 * mib) 64 true
  let v480 := VaspaceLayout.planArenas (480 * gib) (480 * gib - 512 * mib) (64 * mib) (4 * mib) 64 true
  fails := fails + (← checkBool "VaspaceLayout 4 GiB & 480 GiB ready" (v4.arenasReady && v4.vramReady && v480.arenasReady && v480.vramReady))

  -- 5. GPFIFO / Quotas / WDDM
  let enc := QuotasGpfifoPolicy.gpfifoEncode 0x100000#64 0x400#32 true
  fails := fails + (← checkBool "GPFIFO encode valid" enc.isSome)
  fails := fails + (← checkBool "Quota pick first-fit 0b0101 -> slot 2" (QuotasGpfifoPolicy.quotaPick 5#8 5#8 4#8 2 3 == 2))
  fails := fails + (← checkBool "WDDM segments 480 GiB" (QuotasGpfifoPolicy.wddmPlanSegments (480 * gib) (256 * mib)).isSome)

  -- 6. Post-Fix Verification Checks (all 6 former findings now eliminated!)
  IO.println "=== Post-Fix Verification (Lean 4 Re-Check) ==="
  fails := fails + (← checkBool "FIX 1 elf_info.rs: frame_sz=16384 then u32::MAX stays 16384"
    (ElfInfo.computeLmemBytes 0 (ElfInfo.updateMaxFieldFixed 16384 ElfInfo.U32_MAX) 0 0 0 == 16384))
  fails := fails + (← checkBool "FIX 2 unlock_policy.rs: GB21x (0x212000a1) + dev=0x2204 -> BLACKWELL (5)"
    (UnlockGates.policyClassifyArch 0x212000A1#32 0x2204#16 == 5))
  fails := fails + (← checkBool "FIX 3 mmu_pte.rs + mmu_walk.rs: pteSysCached(0x80) VOL=0, pteVid(2^57) kind=6, pfnCheckedPa(2^52)=none"
    ((MmuPte.pteSysCached 0x80#64 &&& (1#64 <<< 3)) == 0#64
     && ((MmuPte.pteVid (1#64 <<< 57) >>> 56) &&& 0xFF#64) == 6#64
     && MmuPte.pfnCheckedPa (1#64 <<< 52) == none))
  fails := fails + (← checkBool "FIX 4 bar1_window.rs: SLIDE_HIT rejects curBase+mapBytes > vramFreeLimit"
    (Bar1Window.bar1SlideBase (100 * Bar1Window.HUGE_PAGE_BYTES) (128 * Bar1Window.HUGE_PAGE_BYTES) (50 * Bar1Window.HUGE_PAGE_BYTES) (101 * Bar1Window.HUGE_PAGE_BYTES) 4096 == .invalid))
  fails := fails + (← checkBool "FIX 5 unlock_fsm.rs: booter_hi rejects >= 1 TiB + 128 KiB"
    (UnlockGates.ufsmBooterHiChecked 0x0000010000020000#64 == none))
  fails := fails + (← checkBool "FIX 6 vaspace_layout.rs: smallVaStartChecked rejects lo_pt=2^23"
    (VaspaceLayout.smallVaStartChecked (2 ^ 23) == none))

  if fails == 0 then
    IO.println "ALL_CONFORMANCE_VECTORS_PASSED"
    return 0
  else
    IO.println s!"FAILED_VECTORS={fails}"
    return 1
