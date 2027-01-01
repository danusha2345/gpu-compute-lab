import Std.Tactic.BVDecide

/-!
  GclVerify.MmuPte
  Formal verification of `kernel/mmu_pte.rs` and `kernel/mmu_walk.rs`
  (MMU v2 PTE/PDE encoding, split PT, BAR1 rebind check, VA walk bijection,
  4..480 GiB scaling, and high-PA overflow boundaries).
-/

namespace GclVerify.MmuPte

-- ============================================================================
-- Exact BitVec 64 / BitVec 32 models of kernel/mmu_pte.rs
-- ============================================================================

def VID_MASK : BitVec 64 := (((1#64 <<< 25) - 1#64) <<< 8)
def SYS_PA_MASK : BitVec 64 := 0x000FFFFFFFFFF000#64

def pteSys (pa : BitVec 64) : BitVec 64 :=
  (6#64 <<< 56) ||| (((pa &&& SYS_PA_MASK) >>> 4) ||| 4#64) ||| (1#64 <<< 3) ||| 1#64

def pteSysCached (pa : BitVec 64) : BitVec 64 :=
  (6#64 <<< 56) ||| (((pa &&& SYS_PA_MASK) >>> 4) ||| 4#64) ||| 1#64

def pteVid (pa : BitVec 64) : BitVec 64 :=
  let loc := ((pa >>> 4) &&& VID_MASK) ||| (((pa >>> 37) &&& 0xF#64) <<< 36)
  (6#64 <<< 56) ||| loc ||| 1#64

def pdeSys (pa : BitVec 64) : BitVec 64 :=
  (pa >>> 4) ||| (1#64 <<< 3) ||| 4#64

def pdeVid (pa : BitVec 64) : BitVec 64 :=
  (pa >>> 4) ||| 2#64

def bar1PteVid (pa : BitVec 64) : BitVec 64 :=
  (pa >>> 4) ||| 1#64

/-- Recover VRAM physical address bits [40:12] from a `pteVid` entry. -/
def decodePteVidPa (pte : BitVec 64) : BitVec 64 :=
  let lowBits := (pte &&& VID_MASK) <<< 4
  let hiBits  := ((pte >>> 36) &&& 0xF#64) <<< 37
  lowBits ||| hiBits

/-- FIXED: For EVERY `pa : BitVec 64` (even unaligned or > 2^52), `pteSys` and `pteSysCached`
    differ strictly in the VOL bit (bit 3) and NEVER corrupt `kind = 6` in bits [63:56]. -/
theorem pte_sys_xor_cached (pa : BitVec 64) :
    (pteSys pa ^^^ pteSysCached pa) = (1#64 <<< 3)
    ∧ ((pteSys pa >>> 56) &&& 0xFF#64) = 6#64
    ∧ (pteSys pa &&& 0xD#64) = 0xD#64
    ∧ ((pteSysCached pa >>> 56) &&& 0xFF#64) = 6#64
    ∧ (pteSysCached pa &&& 0xD#64) = 0x5#64 := by
  unfold pteSys pteSysCached SYS_PA_MASK
  bv_decide

/-- FIXED: For EVERY `pa : BitVec 64` (even `pa ≥ 2^57`), `pteVid` NEVER corrupts `kind = 6`,
    valid bit 0 = 1, or gap bits [35:33] = 0. -/
theorem pte_vid_never_corrupts_header (pa : BitVec 64) :
    (pteVid pa &&& 1#64) = 1#64
    ∧ ((pteVid pa >>> 56) &&& 0xFF#64) = 6#64
    ∧ ((pteVid pa >>> 33) &&& 0x7#64) = 0#64 := by
  unfold pteVid VID_MASK
  bv_decide

/-- For any 4 KiB-aligned VRAM PA below 2 TiB (covers all 4..480 GiB GPUs),
    `pteVid` encodes valid=1, kind=6, gap bits [35:33]=0, and roundtrips PA exactly. -/
theorem pte_vid_roundtrip_2tib (pa : BitVec 64)
    (hAlign : (pa &&& 0xFFF#64) = 0#64)
    (hBound : pa < (1#64 <<< 41)) :
    decodePteVidPa (pteVid pa) = pa
    ∧ (pteVid pa &&& 1#64) = 1#64
    ∧ ((pteVid pa >>> 56) &&& 0xFF#64) = 6#64
    ∧ ((pteVid pa >>> 33) &&& 0x7#64) = 0#64 := by
  unfold decodePteVidPa pteVid VID_MASK
  bv_decide

/-- `pteVid` is strictly injective on 4 KiB-aligned VRAM PAs below 2 TiB (no aliasing). -/
theorem pte_vid_injective_2tib (pa1 pa2 : BitVec 64)
    (hA1 : (pa1 &&& 0xFFF#64) = 0#64) (hB1 : pa1 < (1#64 <<< 41))
    (hA2 : (pa2 &&& 0xFFF#64) = 0#64) (hB2 : pa2 < (1#64 <<< 41))
    (hEq : pteVid pa1 = pteVid pa2) : pa1 = pa2 := by
  have r1 := (pte_vid_roundtrip_2tib pa1 hA1 hB1).1
  have r2 := (pte_vid_roundtrip_2tib pa2 hA2 hB2).1
  rw [← r1, ← r2, hEq]

/-- FIXED: `gcl_rs_mmu_fill_pt0_pfns` rejects any PFN with `(pfn >> 52) != 0`,
    guaranteeing lossless `pfn << 12` roundtrip for all accepted PFNs. -/
def pfnCheckedPa (pfn : BitVec 64) : Option (BitVec 64) :=
  if (pfn >>> 52) != 0#64 then none else some (pfn <<< 12)

theorem pfn_checked_pa_no_truncation (pfn pa : BitVec 64) (h : pfnCheckedPa pfn = some pa) :
    (pa >>> 12) = pfn ∧ (pa &&& 0xFFF#64) = 0#64 := by
  unfold pfnCheckedPa at h
  split at h
  · cases h
  · simp only [Option.some.injEq] at h
    subst h
    bv_decide

/-- Model of `gcl_mmu_fill_split_pt` entry k. -/
def splitPtEntry (leafPte : BitVec 64) (k : BitVec 64) : BitVec 64 :=
  (leafPte &&& ~~~(0x1FF#64 <<< 8)) ||| (k <<< 8)

/-- Every split 4 KiB slot k ∈ [0, 512) preserves all flags outside bits [16:8]
    and uniquely encodes slot k. -/
theorem fill_split_pt_preserves_flags_and_distinct (leaf : BitVec 64) (k1 k2 : BitVec 64)
    (hk1 : k1 < 512#64) (hk2 : k2 < 512#64) :
    (splitPtEntry leaf k1 &&& ~~~(0x1FF#64 <<< 8)) = (leaf &&& ~~~(0x1FF#64 <<< 8))
    ∧ ((splitPtEntry leaf k1 >>> 8) &&& 0x1FF#64) = k1
    ∧ (splitPtEntry leaf k1 = splitPtEntry leaf k2 → k1 = k2) := by
  unfold splitPtEntry
  bv_decide

-- ============================================================================
-- BAR1_BLOCK validation (`gcl_bar1_rebind_check`)
-- ============================================================================

def bar1RebindCheck (blockReg : BitVec 32) (fbLen : BitVec 64) : BitVec 64 :=
  if (blockReg >>> 31) != 1#32 || ((blockReg >>> 28) &&& 3#32) != 0#32 then
    0#64
  else
    let block : BitVec 64 := ((blockReg &&& 0x0FFFFFFF#32).zeroExtend 64) <<< 12
    let sum := block + 0x208#64
    if sum < block then 0#64 -- checked_add overflow
    else if sum <= fbLen then block
    else 0#64

/-- Whenever `bar1RebindCheck` returns a non-zero instance-block PA:
    enable bit 31 = 1, aperture = VRAM (0), PA is 4 KiB-aligned, and `[PA, PA+0x208)` ⊆ VRAM. -/
theorem bar1_rebind_check_sound (blockReg : BitVec 32) (fbLen : BitVec 64)
    (hOk : bar1RebindCheck blockReg fbLen ≠ 0#64) :
    (blockReg >>> 31) = 1#32
    ∧ ((blockReg >>> 28) &&& 3#32) = 0#32
    ∧ (bar1RebindCheck blockReg fbLen &&& 0xFFF#64) = 0#64
    ∧ bar1RebindCheck blockReg fbLen + 0x208#64 ≤ fbLen
    ∧ bar1RebindCheck blockReg fbLen < bar1RebindCheck blockReg fbLen + 0x208#64 := by
  unfold bar1RebindCheck at hOk ⊢
  bv_decide

-- ============================================================================
-- VA walk index decomposition (`gcl_rs_mmu_va_indices` in mmu_walk.rs)
-- ============================================================================

def GCL_MMU_PT0_ENTRIES : Nat := 512
def GCL_MMU_PDE0_ENTRIES : Nat := 256
def GCL_MMU_BIG_PDE1_COUNT : Nat := 504
def GCL_MMU_BIG_MAX_PAGES : Nat := GCL_MMU_BIG_PDE1_COUNT * GCL_MMU_PDE0_ENTRIES * GCL_MMU_PT0_ENTRIES

def mmuVaIndices (va4kPage : Nat) : Option (Nat × Nat × Nat) :=
  if va4kPage >= GCL_MMU_BIG_MAX_PAGES then none
  else
    let ptAbs := va4kPage >>> 9
    let p1 := ptAbs >>> 8
    let p0 := ptAbs &&& 0xFF
    let slot := va4kPage &&& 0x1FF
    some (p1, p0, slot)

/-- Exact bounds and lossless reconstruction for ALL valid 4 KiB pages in the 252 GiB Big VA arena. -/
theorem va_indices_bijection (va : Nat) (h : va < GCL_MMU_BIG_MAX_PAGES) :
    ∃ p1 p0 slot,
      mmuVaIndices va = some (p1, p0, slot)
      ∧ p1 < GCL_MMU_BIG_PDE1_COUNT
      ∧ p0 < GCL_MMU_PDE0_ENTRIES
      ∧ slot < GCL_MMU_PT0_ENTRIES
      ∧ p1 * 256 * 512 + p0 * 512 + slot = va := by
  refine ⟨(va / 512) / 256, (va / 512) % 256, va % 512, ?_, ?_, ?_, ?_, ?_⟩
  · unfold mmuVaIndices
    have hGe : ¬ (va >= GCL_MMU_BIG_MAX_PAGES) := by omega
    rw [ite_eq_right hGe]
    have hS9 : va >>> 9 = va / 512 := Nat.shiftRight_eq_div_pow va 9
    have hS8 : (va / 512) >>> 8 = (va / 512) / 256 := Nat.shiftRight_eq_div_pow (va / 512) 8
    have hM256 : (va / 512) &&& 0xFF = (va / 512) % 256 := by
      have := Nat.and_two_pow_sub_one_eq_mod (va / 512) 8
      simpa using this
    have hM512 : va &&& 0x1FF = va % 512 := by
      have := Nat.and_two_pow_sub_one_eq_mod va 9
      simpa using this
    simp [hS9, hS8, hM256, hM512]
  · unfold GCL_MMU_BIG_MAX_PAGES GCL_MMU_BIG_PDE1_COUNT GCL_MMU_PDE0_ENTRIES GCL_MMU_PT0_ENTRIES at h
    unfold GCL_MMU_BIG_PDE1_COUNT
    omega
  · unfold GCL_MMU_PDE0_ENTRIES; omega
  · unfold GCL_MMU_PT0_ENTRIES; omega
  · omega

/-- Out-of-bounds VA pages are always rejected. -/
theorem va_indices_rejects_oob (va : Nat) (h : va ≥ GCL_MMU_BIG_MAX_PAGES) :
    mmuVaIndices va = none := by
  unfold mmuVaIndices
  simp [h]

/-- Finding: in `gcl_rs_mmu_fill_pt0_pfns`, unvalidated `pfn <<< 12` silently drops top 12 bits. -/
theorem finding_pfn_shift_truncates_top_12_bits :
    let pfn : BitVec 64 := 1#64 <<< 52
    (pfn <<< 12) = 0#64 := by
  decide

-- ============================================================================
-- Arena chunk sizing & SLM layout alignment
-- ============================================================================

def graphArenaChunks (vramBytes : Nat) : Nat :=
  let gib := vramBytes / (1024 * 1024 * 1024)
  if gib <= 6 then 24
  else if gib <= 12 then 32
  else if gib <= 20 then 48
  else 64

def codeArenaChunks (vramBytes : Nat) : Nat :=
  if vramBytes >= 12 * (1024 * 1024 * 1024) then 64
  else if vramBytes >= 4 * (1024 * 1024 * 1024) then 32
  else 16

theorem arena_chunks_monotone_and_bounded (v1 v2 : Nat) (hle : v1 ≤ v2) :
    graphArenaChunks v1 ≤ graphArenaChunks v2
    ∧ codeArenaChunks v1 ≤ codeArenaChunks v2
    ∧ 24 ≤ graphArenaChunks v1 ∧ graphArenaChunks v1 ≤ 64
    ∧ 16 ≤ codeArenaChunks v1 ∧ codeArenaChunks v1 ≤ 64 := by
  unfold graphArenaChunks codeArenaChunks
  dsimp only
  have hDiv : v1 / (1024 * 1024 * 1024) ≤ v2 / (1024 * 1024 * 1024) :=
    Nat.div_le_div_right hle
  refine ⟨?_, ?_, ?_, ?_, ?_, ?_⟩ <;> (repeat' split) <;> omega

def alignUp (x align : Nat) : Nat :=
  ((x + (align - 1)) / align) * align

def slmPoolLayout (warpsPerSm smPerTpc perThread minPerThread hwTpcs : Nat) : Nat × Nat :=
  let needTpcs := if hwTpcs != 0 then hwTpcs else 64
  let perWarp := alignUp (perThread * 32) 512
  let perTpc := alignUp (perWarp * warpsPerSm * smPerTpc) 32768
  let totalRaw := alignUp (perTpc * needTpcs) 2097152
  let minFloor := if perThread > minPerThread then 18874368 else 2097152
  (perTpc, if totalRaw < minFloor then minFloor else totalRaw)

/-- SLM pool `perTpc` is always 32 KiB-aligned, `total` is always 2 MiB-aligned and meets `minFloor`. -/
theorem slm_pool_layout_aligned (warps sm pt mpt tpcs : Nat) :
    let (perTpc, total) := slmPoolLayout warps sm pt mpt tpcs
    perTpc % 32768 = 0
    ∧ total % 2097152 = 0
    ∧ total ≥ (if pt > mpt then 18874368 else 2097152) := by
  unfold slmPoolLayout alignUp
  dsimp only
  let perTpc := (((pt * 32 + 511) / 512 * 512) * warps * sm + 32767) / 32768 * 32768
  let needTpcs := if tpcs != 0 then tpcs else 64
  let totalRaw := (perTpc * needTpcs + 2097151) / 2097152 * 2097152
  let minFloor := if pt > mpt then 18874368 else 2097152
  have hPerTpc : perTpc % 32768 = 0 := Nat.mul_mod_left _ 32768
  have hTotalRaw : totalRaw % 2097152 = 0 := Nat.mul_mod_left _ 2097152
  have hFloorMod : minFloor % 2097152 = 0 := by
    dsimp only [minFloor]; split <;> omega
  change perTpc % 32768 = 0
    ∧ (if totalRaw < minFloor then minFloor else totalRaw) % 2097152 = 0
    ∧ (if totalRaw < minFloor then minFloor else totalRaw) ≥ minFloor
  refine ⟨hPerTpc, ?_, ?_⟩
  · split
    · exact hFloorMod
    · exact hTotalRaw
  · split <;> omega

end GclVerify.MmuPte
