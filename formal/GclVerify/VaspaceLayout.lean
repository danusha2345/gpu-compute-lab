import GclVerify.MmuPte

/-!
  GclVerify.VaspaceLayout
  Formal verification of `kernel/vaspace_layout.rs`
  (disjoint VRAM arenas, WPR2 guard margin, multi-GPU VA partition exact tiling,
   and 64→32 truncation boundary on `small_va_start_page`).
-/

namespace GclVerify.VaspaceLayout

open GclVerify.MmuPte (graphArenaChunks codeArenaChunks)

def PAGE_BYTES : Nat := 4096
def ALIGN_2M : Nat := 2 * 1024 * 1024
def VRAM_MIN_BASE : Nat := 256 * 1024 * 1024
def GR_GUARD : Nat := 64 * 1024 * 1024
def WPR_GUARD : Nat := 64 * 1024 * 1024
def MIN_HEADROOM : Nat := 16 * 1024 * 1024
def CB_CONST_BYTES : Nat := 2 * 1024 * 1024
def PAGES_PER_PT : Nat := 512
def PTS_PER_PDE1 : Nat := 256
def MAX_PARTITIONS : Nat := 16

def alignUp2M (x : Nat) : Nat := ((x + ALIGN_2M - 1) / ALIGN_2M) * ALIGN_2M
def alignDown2M (x : Nat) : Nat := (x / ALIGN_2M) * ALIGN_2M

def shrinkGraphChunks (base limit arenaBytes : Nat) : Nat → Nat
  | 0 => 0
  | g + 1 =>
    let cur := g + 1
    let gBytes := cur * ALIGN_2M
    if limit ≤ base + arenaBytes + CB_CONST_BYTES + gBytes + MIN_HEADROOM then
      if hGt : cur > 32 then
        shrinkGraphChunks base limit arenaBytes (cur - 32)
      else
        shrinkGraphChunks base limit arenaBytes 0
    else cur
termination_by g => g
decreasing_by
  · omega
  · omega

structure ArenaPlan where
  codePa : Nat
  codeBytes : Nat
  cbPa : Nat
  graphPa : Nat
  graphChunks : Nat
  graphBytes : Nat
  vramFreeBase : Nat
  vramFreeLimit : Nat
  arenasReady : Bool
  vramReady : Bool
  deriving Repr

def planArenas (vramBytes wpr2First grPa grBytes maxCodeChunks : Nat) (hasBacking : Bool) : ArenaPlan :=
  let rawCode := codeArenaChunks vramBytes
  let cChunks := if maxCodeChunks > 0 && rawCode > maxCodeChunks then maxCodeChunks else rawCode
  if wpr2First ≤ VRAM_MIN_BASE then
    { codePa := 0, codeBytes := 0, cbPa := 0, graphPa := 0, graphChunks := 0, graphBytes := 0,
      vramFreeBase := 0, vramFreeLimit := 0, arenasReady := false, vramReady := false }
  else
    let grEnd := alignUp2M (grPa + grBytes + GR_GUARD)
    let limit := (alignDown2M wpr2First) - WPR_GUARD
    let base0 := if grEnd > VRAM_MIN_BASE && grEnd < limit then grEnd else VRAM_MIN_BASE
    let arenaBytes := cChunks * ALIGN_2M
    let gChunks := shrinkGraphChunks base0 limit arenaBytes (graphArenaChunks vramBytes)
    let graphBytes := gChunks * ALIGN_2M
    let req := base0 + arenaBytes + CB_CONST_BYTES + graphBytes + MIN_HEADROOM
    let ready := gChunks > 0 && hasBacking && limit > req
    if ready then
      let base1 := base0 + arenaBytes + CB_CONST_BYTES + graphBytes
      { codePa := base0, codeBytes := arenaBytes,
        cbPa := base0 + arenaBytes,
        graphPa := base0 + arenaBytes + CB_CONST_BYTES,
        graphChunks := gChunks, graphBytes := graphBytes,
        vramFreeBase := base1, vramFreeLimit := limit,
        arenasReady := true, vramReady := true }
    else
      let vramReady := limit > base0 + MIN_HEADROOM
      { codePa := 0, codeBytes := 0, cbPa := 0, graphPa := 0, graphChunks := 0, graphBytes := 0,
        vramFreeBase := if vramReady then base0 else 0,
        vramFreeLimit := if vramReady then limit else 0,
        arenasReady := false, vramReady := vramReady }

/-- Whenever `arenasReady = true`, all three VRAM arenas and the free VRAM pool are
    strictly contiguous, pairwise disjoint, 2 MiB-aligned, at or above 256 MiB,
    and preserve BOTH the 16 MiB minimum free headroom and the 64 MiB WPR2 guard. -/
theorem vaspace_arenas_disjoint_and_guarded (vram wpr2 grPa grBytes maxC : Nat) (bk : Bool)
    (hReady : (planArenas vram wpr2 grPa grBytes maxC bk).arenasReady = true) :
    let p := planArenas vram wpr2 grPa grBytes maxC bk
    VRAM_MIN_BASE ≤ p.codePa
    ∧ p.codePa % ALIGN_2M = 0
    ∧ p.codePa + p.codeBytes = p.cbPa
    ∧ p.cbPa + CB_CONST_BYTES = p.graphPa
    ∧ p.graphPa + p.graphBytes = p.vramFreeBase
    ∧ p.vramFreeBase + MIN_HEADROOM < p.vramFreeLimit
    ∧ p.vramFreeLimit + WPR_GUARD ≤ wpr2
    ∧ p.vramReady = true := by
  unfold planArenas at hReady ⊢
  dsimp only at hReady ⊢
  by_cases hWpr : wpr2 ≤ VRAM_MIN_BASE
  · rw [ite_eq_left hWpr] at hReady; cases hReady
  · rw [ite_eq_right hWpr] at hReady ⊢
    generalize hLimit : alignDown2M wpr2 - WPR_GUARD = limit at hReady ⊢
    generalize hBase : (if alignUp2M (grPa + grBytes + GR_GUARD) > VRAM_MIN_BASE &&
                           alignUp2M (grPa + grBytes + GR_GUARD) < limit
                        then alignUp2M (grPa + grBytes + GR_GUARD) else VRAM_MIN_BASE) = base0 at hReady ⊢
    generalize hArena : (if maxC > 0 && codeArenaChunks vram > maxC then maxC else codeArenaChunks vram) * ALIGN_2M = arenaBytes at hReady ⊢
    generalize hG : shrinkGraphChunks base0 limit arenaBytes (graphArenaChunks vram) = gChunks at hReady ⊢
    by_cases hOk : (decide (gChunks > 0) && bk && decide (limit > base0 + arenaBytes + CB_CONST_BYTES + gChunks * ALIGN_2M + MIN_HEADROOM)) = true
    · rw [ite_eq_left hOk]
      simp only [Bool.and_eq_true, decide_eq_true_eq] at hOk
      have hGt : limit > base0 + arenaBytes + CB_CONST_BYTES + gChunks * ALIGN_2M + MIN_HEADROOM := hOk.2
      have hBGe : VRAM_MIN_BASE ≤ base0 := by
        rw [← hBase]
        by_cases hC : (decide (alignUp2M (grPa + grBytes + GR_GUARD) > VRAM_MIN_BASE) &&
                       decide (alignUp2M (grPa + grBytes + GR_GUARD) < limit)) = true
        · rw [ite_eq_left hC]
          simp only [Bool.and_eq_true, decide_eq_true_eq] at hC
          exact Nat.le_of_lt hC.1
        · rw [ite_eq_right hC]
          exact Nat.le_refl _
      have hLim : limit + WPR_GUARD ≤ wpr2 := by
        rw [← hLimit]; unfold alignDown2M ALIGN_2M WPR_GUARD VRAM_MIN_BASE at *; omega
      have hBMod : base0 % ALIGN_2M = 0 := by
        rw [← hBase]; split
        · unfold alignUp2M; exact Nat.mul_mod_left _ _
        · unfold VRAM_MIN_BASE ALIGN_2M; omega
      dsimp only
      exact ⟨hBGe, hBMod, rfl, rfl, rfl, by omega, hLim, rfl⟩
    · rw [ite_eq_right hOk] at hReady; cases hReady

-- ============================================================================
-- Multi-GPU VA Partition Exact Tiling
-- ============================================================================

def vaSlice (firstUnit totalUnits slot parts : Nat) : Nat × Nat :=
  let lo := firstUnit + (totalUnits * slot) / parts
  let hi := firstUnit + (totalUnits * (slot + 1)) / parts
  (lo, hi - lo)

/-- For ANY `parts ≥ 1`, ANY `slot < parts`:
    1) slices are monotonic & non-overlapping (adjacent slices touch with ZERO gaps);
    2) slice 0 starts at `firstUnit` and the final slice ends at `firstUnit + totalUnits`;
    3) scaled by `unitPages` (512 for small PT, 131072 for big PDE1), every boundary is aligned. -/
theorem va_partitions_tile_exact (firstUnit totalUnits slot parts unitPages : Nat)
    (hParts : parts ≥ 1) (_hSlot : slot < parts) :
    let (lo, cnt) := vaSlice firstUnit totalUnits slot parts
    let (loNext, _) := vaSlice firstUnit totalUnits (slot + 1) parts
    let (lo0, _) := vaSlice firstUnit totalUnits 0 parts
    let (loLast, cntLast) := vaSlice firstUnit totalUnits (parts - 1) parts
    (lo + cnt = loNext)
    ∧ (lo0 = firstUnit)
    ∧ (loLast + cntLast = firstUnit + totalUnits)
    ∧ ((lo * unitPages) % unitPages = 0)
    ∧ ((cnt * unitPages) % unitPages = 0) := by
  unfold vaSlice
  dsimp only
  have hMono : (totalUnits * slot) / parts ≤ (totalUnits * (slot + 1)) / parts :=
    Nat.div_le_div_right (Nat.mul_le_mul_left totalUnits (Nat.le_succ slot))
  have hLastMono : (totalUnits * (parts - 1)) / parts ≤ (totalUnits * parts) / parts :=
    Nat.div_le_div_right (Nat.mul_le_mul_left totalUnits (Nat.sub_le parts 1))
  have hDivFull : (totalUnits * parts) / parts = totalUnits :=
    Nat.mul_div_cancel totalUnits (by omega)
  have hEnd : parts - 1 + 1 = parts := by omega
  refine ⟨by omega, by simp, ?_, ?_, ?_⟩
  · rw [hEnd, hDivFull]; omega
  · cases unitPages with
    | zero => simp
    | succ k => exact Nat.mul_mod_left _ (k + 1)
  · cases unitPages with
    | zero => simp
    | succ k => exact Nat.mul_mod_left _ (k + 1)

/-- FIXED: `plan_vaspace_layout` now uses checked `u32::try_from(lo_pt * 512)`,
    rejecting `lo_pt ≥ 2^23` instead of silently truncating to `u32`. -/
def smallVaStartChecked (loPt : Nat) : Option Nat :=
  let pages := loPt * PAGES_PER_PT
  if pages ≤ 0xFFFFFFFF then some pages else none

theorem small_va_start_checked_no_truncation (loPt p : Nat)
    (h : smallVaStartChecked loPt = some p) :
    p = loPt * 512 ∧ p ≤ 0xFFFFFFFF := by
  unfold smallVaStartChecked PAGES_PER_PT at h
  dsimp only at h
  by_cases hLe : loPt * 512 ≤ 0xFFFFFFFF
  · rw [ite_eq_left hLe] at h; cases h; exact ⟨rfl, hLe⟩
  · rw [ite_eq_right hLe] at h; cases h

end GclVerify.VaspaceLayout
