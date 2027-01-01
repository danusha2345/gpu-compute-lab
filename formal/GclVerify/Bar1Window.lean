/-!
  GclVerify.Bar1Window
  Formal verification of `kernel/bar1_window.rs`
  (PD0 slot layout injectivity, BAR1 window plan non-overlap & guard pages,
   sliding window coverage/alignment, and differential slide no-op soundness).
-/

namespace GclVerify.Bar1Window

def PAGE_BYTES : Nat := 4096
def HUGE_PAGE_BYTES : Nat := 2 * 1024 * 1024
def PD0_SPAN_BYTES : Nat := 512 * 1024 * 1024
def MIN_WINDOW_BYTES : Nat := 4 * 1024 * 1024
def MAX_WINDOW_BYTES : Nat := 32 * 1024 * 1024 * 1024
def MIN_VRAM_BYTES : Nat := 64 * 1024 * 1024
def GUARD_PAGES : Nat := 1024

def pd0SlotOffset (page2mIdx : Nat) : Nat :=
  let pd0Page := page2mIdx / 256
  let slot := page2mIdx % 256
  pd0Page * PAGE_BYTES + slot * 16

/-- Distinct 2 MiB indices map to non-overlapping 16-byte dual-format PD0 slots,
    and every index `i < nPd0 * 256` fits strictly inside `nPd0 * 4096` bytes. -/
theorem pd0_slot_offset_non_overlapping_and_bounded (i j nPd0 : Nat)
    (hi : i < nPd0 * 256) :
    pd0SlotOffset i + 16 ≤ nPd0 * PAGE_BYTES
    ∧ (i ≠ j → (pd0SlotOffset i + 16 ≤ pd0SlotOffset j ∨ pd0SlotOffset j + 16 ≤ pd0SlotOffset i)) := by
  unfold pd0SlotOffset PAGE_BYTES
  dsimp only
  constructor
  · have hq : i / 256 < nPd0 := by omega
    have hr : i % 256 < 256 := Nat.mod_lt i (by omega)
    omega
  · intro hne
    have hri : i % 256 < 256 := Nat.mod_lt i (by omega)
    have hrj : j % 256 < 256 := Nat.mod_lt j (by omega)
    by_cases hq : i / 256 = j / 256
    · have hrm : i % 256 ≠ j % 256 := by omega
      omega
    · omega

structure Bar1Plan where
  mapBase : Nat
  mapBytes : Nat
  nPd0 : Nat
  totalPages : Nat
  pd2Pa : Nat
  pd1Pa : Nat
  pd0Pa : Nat
  newFreeLimit : Nat
  newSpanPages : Nat
  deriving Repr, DecidableEq

def alignUp2M (x : Nat) : Nat := ((x + HUGE_PAGE_BYTES - 1) / HUGE_PAGE_BYTES) * HUGE_PAGE_BYTES
def alignDown2M (x : Nat) : Nat := (x / HUGE_PAGE_BYTES) * HUGE_PAGE_BYTES

def bar1Plan (bar1Len vramBytes vramFreeBase vramFreeLimit spanStartPage spanPages : Nat) :
    Option Bar1Plan :=
  if bar1Len < MIN_WINDOW_BYTES then none
  else if vramBytes < MIN_VRAM_BYTES then none
  else
    let mapBase := alignUp2M vramFreeBase
    let minEnd := mapBase + MIN_WINDOW_BYTES
    if vramFreeLimit ≤ minEnd then none
    else
      let avail := alignDown2M (vramFreeLimit - minEnd)
      let mb0 := alignDown2M bar1Len
      let mb1 := if mb0 > avail then avail else mb0
      let mapBytes := if mb1 > MAX_WINDOW_BYTES then MAX_WINDOW_BYTES else mb1
      if mapBytes < MIN_WINDOW_BYTES then none
      else
        let nPd0 := (mapBytes + PD0_SPAN_BYTES - 1) / PD0_SPAN_BYTES
        let totalPages := 2 + nPd0
        if spanPages ≤ totalPages + GUARD_PAGES then none
        else
          let newSpanPages := spanPages - totalPages
          let pd2Pa := (spanStartPage + newSpanPages) * PAGE_BYTES
          let tablesEnd := pd2Pa + totalPages * PAGE_BYTES
          if tablesEnd > vramBytes then none
          else if mapBase + mapBytes > pd2Pa then none
          else some {
            mapBase, mapBytes, nPd0, totalPages,
            pd2Pa, pd1Pa := pd2Pa + PAGE_BYTES, pd0Pa := pd2Pa + 2 * PAGE_BYTES,
            newFreeLimit := pd2Pa, newSpanPages
          }

/-- Complete safety invariant for every successful `bar1Plan`. -/
theorem bar1_plan_sound (bar1Len vram freeBase freeLimit spanStart spanPages : Nat) (p : Bar1Plan)
    (h : bar1Plan bar1Len vram freeBase freeLimit spanStart spanPages = some p) :
    p.mapBase % HUGE_PAGE_BYTES = 0
    ∧ p.mapBytes % HUGE_PAGE_BYTES = 0
    ∧ MIN_WINDOW_BYTES ≤ p.mapBytes
    ∧ p.mapBytes ≤ MAX_WINDOW_BYTES
    ∧ p.mapBase + p.mapBytes ≤ p.pd2Pa
    ∧ p.pd2Pa + p.totalPages * PAGE_BYTES ≤ vram
    ∧ p.pd1Pa = p.pd2Pa + PAGE_BYTES
    ∧ p.pd0Pa = p.pd2Pa + 2 * PAGE_BYTES
    ∧ p.newFreeLimit = p.pd2Pa
    ∧ p.totalPages = 2 + p.nPd0
    ∧ p.newSpanPages > GUARD_PAGES
    ∧ p.mapBytes / HUGE_PAGE_BYTES ≤ p.nPd0 * 256 := by
  unfold bar1Plan at h
  dsimp only at h
  by_cases h1 : bar1Len < MIN_WINDOW_BYTES
  · rw [ite_eq_left h1] at h; cases h
  rw [ite_eq_right h1] at h
  by_cases h2 : vram < MIN_VRAM_BYTES
  · rw [ite_eq_left h2] at h; cases h
  rw [ite_eq_right h2] at h
  generalize hMapBase : alignUp2M freeBase = mapBase at h ⊢
  by_cases h3 : freeLimit ≤ mapBase + MIN_WINDOW_BYTES
  · rw [ite_eq_left h3] at h; cases h
  rw [ite_eq_right h3] at h
  generalize hMapBytes :
    (let avail := alignDown2M (freeLimit - (mapBase + MIN_WINDOW_BYTES))
     let mb0 := alignDown2M bar1Len
     let mb1 := if mb0 > avail then avail else mb0
     if mb1 > MAX_WINDOW_BYTES then MAX_WINDOW_BYTES else mb1) = mapBytes at h ⊢
  by_cases h4 : mapBytes < MIN_WINDOW_BYTES
  · rw [ite_eq_left h4] at h; cases h
  rw [ite_eq_right h4] at h
  generalize hNPd0 : (mapBytes + PD0_SPAN_BYTES - 1) / PD0_SPAN_BYTES = nPd0 at h ⊢
  by_cases h5 : spanPages ≤ 2 + nPd0 + GUARD_PAGES
  · rw [ite_eq_left h5] at h; cases h
  rw [ite_eq_right h5] at h
  generalize hPd2 : (spanStart + (spanPages - (2 + nPd0))) * PAGE_BYTES = pd2Pa at h ⊢
  by_cases h6 : pd2Pa + (2 + nPd0) * PAGE_BYTES > vram
  · rw [ite_eq_left h6] at h; cases h
  rw [ite_eq_right h6] at h
  by_cases h7 : mapBase + mapBytes > pd2Pa
  · rw [ite_eq_left h7] at h; cases h
  rw [ite_eq_right h7] at h
  simp only [Option.some.injEq] at h
  cases h
  have hBaseMod : mapBase % HUGE_PAGE_BYTES = 0 := by
    rw [← hMapBase]; unfold alignUp2M; exact Nat.mul_mod_left _ _
  have hBytesMod : mapBytes % HUGE_PAGE_BYTES = 0 := by
    rw [← hMapBytes]; dsimp only
    by_cases ha : (if alignDown2M bar1Len > alignDown2M (freeLimit - (mapBase + MIN_WINDOW_BYTES))
                   then alignDown2M (freeLimit - (mapBase + MIN_WINDOW_BYTES)) else alignDown2M bar1Len) > MAX_WINDOW_BYTES
    · rw [ite_eq_left ha]; unfold MAX_WINDOW_BYTES HUGE_PAGE_BYTES; omega
    · rw [ite_eq_right ha]
      split <;> (unfold alignDown2M; exact Nat.mul_mod_left _ _)
  have hBytesLe : mapBytes ≤ MAX_WINDOW_BYTES := by
    rw [← hMapBytes]; dsimp only
    by_cases ha : (if alignDown2M bar1Len > alignDown2M (freeLimit - (mapBase + MIN_WINDOW_BYTES))
                   then alignDown2M (freeLimit - (mapBase + MIN_WINDOW_BYTES)) else alignDown2M bar1Len) > MAX_WINDOW_BYTES
    · rw [ite_eq_left ha]; exact Nat.le_refl _
    · rw [ite_eq_right ha]; omega
  have hPd0Cov : mapBytes / HUGE_PAGE_BYTES ≤ nPd0 * 256 := by
    rw [← hNPd0]; unfold PD0_SPAN_BYTES HUGE_PAGE_BYTES; omega
  dsimp only
  exact ⟨hBaseMod, hBytesMod, by omega, hBytesLe, by omega, by omega, rfl, rfl, rfl, rfl, by omega, hPd0Cov⟩

inductive SlideRes where
  | invalid
  | hit (base : Nat)
  | needed (newBase : Nat)
  deriving Repr, DecidableEq

def bar1SlideBase (curBase mapBytes vramFreeLimit targetPa length : Nat) : SlideRes :=
  if mapBytes < MIN_WINDOW_BYTES then .invalid
  else if mapBytes % HUGE_PAGE_BYTES ≠ 0 then .invalid
  else if length = 0 then .invalid
  else if length > mapBytes then .invalid
  else if targetPa ≥ curBase ∧ curBase + mapBytes ≤ vramFreeLimit ∧ (targetPa - curBase) + length ≤ mapBytes then .hit curBase
  else if vramFreeLimit < mapBytes then .invalid
  else
    let nb0 := alignDown2M targetPa
    let newBase := if nb0 + mapBytes > vramFreeLimit then alignDown2M (vramFreeLimit - mapBytes) else nb0
    if targetPa < newBase then .invalid
    else if (targetPa - newBase) + length > mapBytes then .invalid
    else .needed newBase

/-- Whenever `bar1SlideBase` returns `needed newBase`, the new window is 2 MiB-aligned,
    strictly covers `[targetPa, targetPa + length)`, and fits inside `[0, vramFreeLimit]`. -/
theorem bar1_slide_needed_sound (cur mapBytes limit target len nb : Nat)
    (h : bar1SlideBase cur mapBytes limit target len = .needed nb) :
    nb % HUGE_PAGE_BYTES = 0
    ∧ nb ≤ target
    ∧ target + len ≤ nb + mapBytes
    ∧ nb + mapBytes ≤ limit := by
  unfold bar1SlideBase at h
  dsimp only at h
  by_cases h1 : mapBytes < MIN_WINDOW_BYTES
  · rw [ite_eq_left h1] at h; cases h
  rw [ite_eq_right h1] at h
  by_cases h2 : mapBytes % HUGE_PAGE_BYTES ≠ 0
  · rw [ite_eq_left h2] at h; cases h
  rw [ite_eq_right h2] at h
  by_cases h3 : len = 0
  · rw [ite_eq_left h3] at h; cases h
  rw [ite_eq_right h3] at h
  by_cases h4 : len > mapBytes
  · rw [ite_eq_left h4] at h; cases h
  rw [ite_eq_right h4] at h
  by_cases h5 : target ≥ cur ∧ cur + mapBytes ≤ limit ∧ target - cur + len ≤ mapBytes
  · rw [ite_eq_left h5] at h; cases h
  rw [ite_eq_right h5] at h
  by_cases h6 : limit < mapBytes
  · rw [ite_eq_left h6] at h; cases h
  rw [ite_eq_right h6] at h
  generalize hNb : (if alignDown2M target + mapBytes > limit then alignDown2M (limit - mapBytes) else alignDown2M target) = newBase at h ⊢
  by_cases h7 : target < newBase
  · rw [ite_eq_left h7] at h; cases h
  rw [ite_eq_right h7] at h
  by_cases h8 : target - newBase + len > mapBytes
  · rw [ite_eq_left h8] at h; cases h
  rw [ite_eq_right h8] at h
  simp only [SlideRes.needed.injEq] at h
  subst h
  have hMod : (if alignDown2M target + mapBytes > limit then alignDown2M (limit - mapBytes) else alignDown2M target) % HUGE_PAGE_BYTES = 0 := by
    split <;> (unfold alignDown2M; exact Nat.mul_mod_left _ _)
  have hBound : (if alignDown2M target + mapBytes > limit then alignDown2M (limit - mapBytes) else alignDown2M target) + mapBytes ≤ limit := by
    unfold alignDown2M HUGE_PAGE_BYTES at *; split <;> omega
  exact ⟨by rw [← hNb]; exact hMod, by omega, by omega, by rw [← hNb]; exact hBound⟩

/-- FIXED: `SLIDE_HIT` now strictly guarantees `curBase + mapBytes ≤ vramFreeLimit` as well
    as full range coverage `[targetPa, targetPa + length) ⊆ [curBase, curBase + mapBytes)`. -/
theorem bar1_slide_hit_sound (cur mapBytes limit target len b : Nat)
    (h : bar1SlideBase cur mapBytes limit target len = .hit b) :
    b = cur ∧ cur ≤ target ∧ target + len ≤ cur + mapBytes ∧ cur + mapBytes ≤ limit := by
  unfold bar1SlideBase at h
  dsimp only at h
  by_cases h1 : mapBytes < MIN_WINDOW_BYTES
  · rw [ite_eq_left h1] at h; cases h
  rw [ite_eq_right h1] at h
  by_cases h2 : mapBytes % HUGE_PAGE_BYTES ≠ 0
  · rw [ite_eq_left h2] at h; cases h
  rw [ite_eq_right h2] at h
  by_cases h3 : len = 0
  · rw [ite_eq_left h3] at h; cases h
  rw [ite_eq_right h3] at h
  by_cases h4 : len > mapBytes
  · rw [ite_eq_left h4] at h; cases h
  rw [ite_eq_right h4] at h
  by_cases h5 : target ≥ cur ∧ cur + mapBytes ≤ limit ∧ target - cur + len ≤ mapBytes
  · rw [ite_eq_left h5] at h
    simp only [SlideRes.hit.injEq] at h
    exact ⟨h.symm, by omega, by omega, by omega⟩
  · rw [ite_eq_right h5] at h
    by_cases h6 : limit < mapBytes
    · rw [ite_eq_left h6] at h; cases h
    rw [ite_eq_right h6] at h
    by_cases h7 : target < (if alignDown2M target + mapBytes > limit then alignDown2M (limit - mapBytes) else alignDown2M target)
    · rw [ite_eq_left h7] at h; cases h
    rw [ite_eq_right h7] at h
    by_cases h8 : target - (if alignDown2M target + mapBytes > limit then alignDown2M (limit - mapBytes) else alignDown2M target) + len > mapBytes
    · rw [ite_eq_left h8] at h; cases h
    rw [ite_eq_right h8] at h; cases h

def diffSlideRange (oldBase newBase : Nat) (slotCount : Nat) (forceAll : Bool) : Bool × Nat :=
  if slotCount = 0 then (false, 0)
  else if !forceAll && alignDown2M oldBase = alignDown2M newBase then (false, 0)
  else (true, slotCount)

theorem diff_slide_noop_iff (oldB newB slots : Nat) (force : Bool) :
    (diffSlideRange oldB newB slots force).1 = false
    ↔ slots = 0 ∨ (force = false ∧ alignDown2M oldB = alignDown2M newB) := by
  unfold diffSlideRange
  by_cases hs : slots = 0
  · simp [hs]
  · by_cases hf : force = false
    · by_cases he : alignDown2M oldB = alignDown2M newB
      · simp [hs, hf, he]
      · simp [hs, hf, he]
    · simp [hs, hf]

end GclVerify.Bar1Window
