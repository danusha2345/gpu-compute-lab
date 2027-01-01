import Std.Tactic.BVDecide

/-!
  GclVerify.QuotasGpfifoPolicy
  Formal verification of:
  - `kernel/quotas.rs` (`gcl_quota_pick`)
  - `kernel/gpfifo.rs` (`encode`)
  - `kernel/policy.rs` (`gcl_profile`, `gcl_bar_bit`, `gcl_lab_offset`)
  - `kernel/wddm_policy.rs` (`make_luid`, `plan_segments`)
-/

namespace GclVerify.QuotasGpfifoPolicy

-- ============================================================================
-- 1. `kernel/gpfifo.rs` — 64-bit GPFIFO entry encoding (C46F / C56F)
-- ============================================================================

def VA_END : BitVec 64 := 1#64 <<< 40
def LENGTH_END : BitVec 32 := 1#32 <<< 21

def gpfifoEncode (address : BitVec 64) (bytes : BitVec 32) (wait : Bool) : Option (BitVec 64) :=
  if (address &&& 3#64) ≠ 0#64 then none
  else if (bytes &&& 3#32) ≠ 0#32 then none
  else
    let words := bytes >>> 2
    let endAddr := address + bytes.zeroExtend 64
    if words == 0#32 then none
    else if words >= LENGTH_END then none
    else if endAddr < address then none
    else if endAddr > VA_END then none
    else
      some (address ||| (words.zeroExtend 64 <<< 42) ||| (if wait then 1#64 <<< 63 else 0#64))

/-- Complete soundness + roundtrip for `gpfifo::encode`. -/
theorem gpfifo_encode_roundtrip_and_safety (address : BitVec 64) (bytes : BitVec 32) (wait : Bool)
    (w : BitVec 64) (h : gpfifoEncode address bytes wait = some w) :
    (address &&& 3#64) = 0#64
    ∧ (bytes &&& 3#32) = 0#32
    ∧ address + bytes.zeroExtend 64 ≤ VA_END
    ∧ address ≤ address + bytes.zeroExtend 64
    ∧ ((w >>> 40) &&& 3#64) = 0#64
    ∧ (w &&& 0xFFFFFFFFFF#64) = address
    ∧ ((w >>> 42) &&& 0x1FFFFF#64) = (bytes >>> 2).zeroExtend 64
    ∧ ((w >>> 63) == 1#64) = wait := by
  unfold gpfifoEncode at h
  dsimp only at h
  split at h; · cases h
  split at h; · cases h
  split at h; · cases h
  split at h; · cases h
  split at h; · cases h
  split at h; · cases h
  simp only [Option.some.injEq] at h
  subst h
  unfold VA_END LENGTH_END at *
  bv_decide

/-- `gpfifo::encode` is strictly injective across ALL `(address, bytes, wait)`. -/
theorem gpfifo_encode_injective (a1 a2 : BitVec 64) (b1 b2 : BitVec 32) (w1 w2 : Bool)
    (enc : BitVec 64)
    (h1 : gpfifoEncode a1 b1 w1 = some enc)
    (h2 : gpfifoEncode a2 b2 w2 = some enc) :
    a1 = a2 ∧ b1 = b2 ∧ w1 = w2 := by
  have r1 := gpfifo_encode_roundtrip_and_safety a1 b1 w1 enc h1
  have r2 := gpfifo_encode_roundtrip_and_safety a2 b2 w2 enc h2
  have ha : a1 = a2 := r1.2.2.2.2.2.1.symm.trans r2.2.2.2.2.2.1
  have hw : w1 = w2 := r1.2.2.2.2.2.2.2.symm.trans r2.2.2.2.2.2.2.2
  have hbShift : (b1 >>> 2).zeroExtend 64 = (b2 >>> 2).zeroExtend 64 :=
    r1.2.2.2.2.2.2.1.symm.trans r2.2.2.2.2.2.2.1
  have hbA1 := r1.2.1
  have hbA2 := r2.2.1
  have hb : b1 = b2 := by bv_decide
  exact ⟨ha, hb, hw⟩

-- ============================================================================
-- 2. `kernel/policy.rs` — PCI admission, BAR validation, QEMU lab offset
-- ============================================================================

def VGA : BitVec 32 := 0x0300#32
def COMPUTE_3D : BitVec 32 := 0x0302#32

def gclProfile (vendor device : BitVec 16) (cls : BitVec 32) (lab selected : Bool) : Nat :=
  let c := cls >>> 8
  if (c != VGA && c != COMPUTE_3D) || device == 0xFFFF#16 then 0
  else if vendor == 0x1234#16 && device == 0x1111#16 && lab && !selected then 1
  else if (vendor == 0x10DE#16 || vendor == 0x1002#16 || vendor == 0x8086#16) && !lab && selected then 2
  else 0

theorem gcl_profile_exclusive_and_sound (v d : BitVec 16) (cls : BitVec 32) (lab sel : Bool) :
    (lab = true ∧ sel = true → gclProfile v d cls lab sel = 0)
    ∧ (d = 0xFFFF#16 → gclProfile v d cls lab sel = 0)
    ∧ (gclProfile v d cls lab sel = 1 → v = 0x1234#16 ∧ d = 0x1111#16 ∧ lab = true ∧ sel = false)
    ∧ (gclProfile v d cls lab sel = 2 →
        (v = 0x10DE#16 ∨ v = 0x1002#16 ∨ v = 0x8086#16) ∧ lab = false ∧ sel = true)
    ∧ gclProfile v d cls lab sel ≤ 2 := by
  refine ⟨?_, ?_, ?_, ?_, ?_⟩
  · rintro ⟨rfl, rfl⟩; unfold gclProfile; simp
  · rintro rfl; unfold gclProfile; simp
  · intro h1; unfold gclProfile at h1; repeat' (split at h1) <;> simp_all
  · intro h2; unfold gclProfile at h2; repeat' (split at h2) <;> simp_all
    all_goals bv_decide
  · unfold gclProfile
    dsimp only
    split
    · omega
    · split
      · omega
      · split <;> omega

def gclBarBit (index : BitVec 32) (start bytes : BitVec 64) (memory : Bool) : BitVec 32 :=
  if index >= 6#32 || !memory || start == 0#64 || bytes == 0#64 then 0#32
  else if start + (bytes - 1#64) < start then 0#32
  else 1#32 <<< index

theorem gcl_bar_bit_sound (idx : BitVec 32) (start bytes : BitVec 64) (mem : Bool)
    (h : gclBarBit idx start bytes mem ≠ 0#32) :
    idx < 6#32 ∧ mem = true ∧ start ≠ 0#64 ∧ bytes ≠ 0#64
    ∧ start ≤ start + (bytes - 1#64)
    ∧ gclBarBit idx start bytes mem = (1#32 <<< idx) := by
  unfold gclBarBit at h ⊢
  bv_decide

def gclLabOffset (profile mask : BitVec 32) (bytes : BitVec 64) (id : BitVec 16) : BitVec 64 :=
  if profile != 1#32 || (mask &&& 5#32) != 5#32
     || id < 0xB0C0#16 || id > 0xB0C5#16
     || bytes < (1024#64 * 1024#64)
     || (bytes &&& (bytes - 1#64)) != 0#64 then 0#64
  else bytes - 4096#64

theorem gcl_lab_offset_sound (prof mask : BitVec 32) (bytes : BitVec 64) (id : BitVec 16)
    (h : gclLabOffset prof mask bytes id ≠ 0#64) :
    prof = 1#32
    ∧ (mask &&& 5#32) = 5#32
    ∧ 0xB0C0#16 ≤ id ∧ id ≤ 0xB0C5#16
    ∧ gclLabOffset prof mask bytes id + 4096#64 = bytes := by
  unfold gclLabOffset at h ⊢
  bv_decide

-- ============================================================================
-- 3. `kernel/quotas.rs` — V5 page lease admission (`gcl_quota_pick`, DEPTH=8)
-- ============================================================================

def DEPTH : Nat := 8
def EDQUOT : Int := -122
def EINVAL : Int := -22
def ENOSPC : Int := -28
def EIO : Int := -5

def popcount8 (m : BitVec 8) : Nat :=
  (if m.getLsbD 0 then 1 else 0) + (if m.getLsbD 1 then 1 else 0) +
  (if m.getLsbD 2 then 1 else 0) + (if m.getLsbD 3 then 1 else 0) +
  (if m.getLsbD 4 then 1 else 0) + (if m.getLsbD 5 then 1 else 0) +
  (if m.getLsbD 6 then 1 else 0) + (if m.getLsbD 7 then 1 else 0)

def firstFreeSlot8 (free : BitVec 8) : Nat :=
  if free.getLsbD 0 then 0
  else if free.getLsbD 1 then 1
  else if free.getLsbD 2 then 2
  else if free.getLsbD 3 then 3
  else if free.getLsbD 4 then 4
  else if free.getLsbD 5 then 5
  else if free.getLsbD 6 then 6
  else if free.getLsbD 7 then 7
  else 8

def quotaPick (occupied charged caller : BitVec 8) (limit capacity : Nat) : Int :=
  if limit > DEPTH then EINVAL
  else if capacity > DEPTH then EINVAL
  else
    let cap := if capacity = 0 then DEPTH else capacity
    let expected := if limit = 0 then 0#8 else occupied
    if charged != expected then EIO
    else if (caller &&& ~~~charged) != 0#8 then EIO
    else if limit ≠ 0 ∧ popcount8 caller ≥ limit then EDQUOT
    else if popcount8 occupied ≥ cap then ENOSPC
    else (firstFreeSlot8 (~~~occupied) : Int) + 1

/-- Exhaustive bit-exact first-fit lemma over all 256 possible 8-slot masks. -/
theorem firstFreeSlot8_sound (occ : BitVec 8) :
    popcount8 occ < 8 →
    firstFreeSlot8 (~~~occ) < 8
    ∧ occ.getLsbD (firstFreeSlot8 (~~~occ)) = false
    ∧ ∀ j, j < firstFreeSlot8 (~~~occ) → occ.getLsbD j = true := by
  have hAux : ∀ i, i < 8 → (~~~occ).getLsbD i = !occ.getLsbD i := by
    intro i hi; simp [hi]
  unfold popcount8 firstFreeSlot8
  rw [hAux 0 (by omega), hAux 1 (by omega), hAux 2 (by omega), hAux 3 (by omega),
      hAux 4 (by omega), hAux 5 (by omega), hAux 6 (by omega), hAux 7 (by omega)]
  cases h0 : occ.getLsbD 0
  · intro _; exact ⟨by simp, by simpa using h0, fun _ hj => by simp at hj⟩
  · cases h1 : occ.getLsbD 1
    · intro _; refine ⟨by simp, by simpa using h1, fun j hj => ?_⟩
      simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
      match j with | 0 => exact h0 | k + 1 => omega
    · cases h2 : occ.getLsbD 2
      · intro _; refine ⟨by simp, by simpa using h2, fun j hj => ?_⟩
        simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
        match j with | 0 => exact h0 | 1 => exact h1 | k + 2 => omega
      · cases h3 : occ.getLsbD 3
        · intro _; refine ⟨by simp, by simpa using h3, fun j hj => ?_⟩
          simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
          match j with | 0 => exact h0 | 1 => exact h1 | 2 => exact h2 | k + 3 => omega
        · cases h4 : occ.getLsbD 4
          · intro _; refine ⟨by simp, by simpa using h4, fun j hj => ?_⟩
            simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
            match j with | 0 => exact h0 | 1 => exact h1 | 2 => exact h2 | 3 => exact h3 | k + 4 => omega
          · cases h5 : occ.getLsbD 5
            · intro _; refine ⟨by simp, by simpa using h5, fun j hj => ?_⟩
              simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
              match j with | 0 => exact h0 | 1 => exact h1 | 2 => exact h2 | 3 => exact h3 | 4 => exact h4 | k + 5 => omega
            · cases h6 : occ.getLsbD 6
              · intro _; refine ⟨by simp, by simpa using h6, fun j hj => ?_⟩
                simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
                match j with | 0 => exact h0 | 1 => exact h1 | 2 => exact h2 | 3 => exact h3 | 4 => exact h4 | 5 => exact h5 | k + 6 => omega
              · cases h7 : occ.getLsbD 7
                · intro _; refine ⟨by simp, by simpa using h7, fun j hj => ?_⟩
                  simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hj
                  match j with | 0 => exact h0 | 1 => exact h1 | 2 => exact h2 | 3 => exact h3 | 4 => exact h4 | 5 => exact h5 | 6 => exact h6 | k + 7 => omega
                · intro hLt; simp at hLt

/-- Exact soundness of `gcl_quota_pick` for EVERY possible slot mask `(occupied, charged, caller)`. -/
theorem quota_pick_sound (occ chg cal : BitVec 8) (limit capacity slot : Nat)
    (h : quotaPick occ chg cal limit capacity = (slot : Int) + 1) :
    slot < DEPTH
    ∧ occ.getLsbD slot = false
    ∧ (∀ j, j < slot → occ.getLsbD j = true)
    ∧ (limit ≠ 0 → popcount8 cal < limit ∧ chg = occ)
    ∧ popcount8 occ < (if capacity = 0 then DEPTH else capacity) := by
  unfold quotaPick at h
  unfold DEPTH at h ⊢
  unfold EINVAL EIO EDQUOT ENOSPC at h
  dsimp only at h
  by_cases hL : limit > 8
  · rw [ite_eq_left hL] at h; omega
  rw [ite_eq_right hL] at h
  by_cases hC : capacity > 8
  · rw [ite_eq_left hC] at h; omega
  rw [ite_eq_right hC] at h
  generalize hCapDef : (if capacity = 0 then 8 else capacity) = cap at h ⊢
  generalize hExpDef : (if limit = 0 then 0#8 else occ) = expected at h
  by_cases hChg : (chg != expected) = true
  · rw [ite_eq_left hChg] at h; omega
  rw [ite_eq_right hChg] at h
  by_cases hCal : ((cal &&& ~~~chg) != 0#8) = true
  · rw [ite_eq_left hCal] at h; omega
  rw [ite_eq_right hCal] at h
  by_cases hLimEx : limit ≠ 0 ∧ popcount8 cal ≥ limit
  · rw [ite_eq_left hLimEx] at h; omega
  rw [ite_eq_right hLimEx] at h
  by_cases hFull : popcount8 occ ≥ cap
  · rw [ite_eq_left hFull] at h; omega
  rw [ite_eq_right hFull] at h
  have hFree : firstFreeSlot8 (~~~occ) = slot := by omega
  have hPop8 : popcount8 occ < 8 := by
    rw [← hCapDef] at hFull
    by_cases hz : capacity = 0
    · simp [hz] at hFull; omega
    · simp [hz] at hFull; omega
  have hSpec := firstFreeSlot8_sound occ hPop8
  rw [hFree] at hSpec
  refine ⟨hSpec.1, hSpec.2.1, hSpec.2.2, ?_, Nat.lt_of_not_le hFull⟩
  intro hNz
  have hLt : popcount8 cal < limit :=
    Nat.lt_of_not_le (fun hGe => hLimEx ⟨hNz, hGe⟩)
  have hEq : chg = occ := by
    have hCE : chg = expected := by
      have hNE : ¬ (chg ≠ expected) := by
        intro hne; exact hChg (by simp [bne_iff_ne, hne])
      exact Classical.not_not.mp hNE
    rw [← hExpDef, ite_eq_right hNz] at hCE
    exact hCE
  exact ⟨hLt, hEq⟩

-- ============================================================================
-- 4. `kernel/wddm_policy.rs` — LUID synthesis & segment partitioning
-- ============================================================================

def wddmMakeLuid (domain bus dev fnNum : BitVec 32) : BitVec 64 :=
  let low : BitVec 32 :=
    0x47430000#32 ||| ((bus &&& 0xFF#32) <<< 8) ||| ((dev &&& 0x1F#32) <<< 3) ||| (fnNum &&& 0x07#32)
  let high : BitVec 32 := ((domain &&& 0xFFFF#32) <<< 16) ||| 0x4C36#32
  (high.zeroExtend 64 <<< 32) ||| low.zeroExtend 64

theorem wddm_luid_injective_and_nonzero
    (d1 b1 v1 f1 d2 b2 v2 f2 : BitVec 32) :
    let l1 := wddmMakeLuid d1 b1 v1 f1
    let l2 := wddmMakeLuid d2 b2 v2 f2
    l1 ≠ 0#64
    ∧ l1.truncate 32 ≠ 0#32
    ∧ (l1 >>> 32).truncate 32 ≠ 0#32
    ∧ (l1 = l2 →
        (d1 &&& 0xFFFF#32) = (d2 &&& 0xFFFF#32)
        ∧ (b1 &&& 0xFF#32) = (b2 &&& 0xFF#32)
        ∧ (v1 &&& 0x1F#32) = (v2 &&& 0x1F#32)
        ∧ (f1 &&& 0x07#32) = (f2 &&& 0x07#32)) := by
  unfold wddmMakeLuid
  bv_decide

def WDDM_PAGE_64K : Nat := 65536
def WDDM_PAGE_4K : Nat := 4096
def WDDM_MIN_VRAM : Nat := 4 * 1024 * 1024 * 1024
def WDDM_MAX_VRAM : Nat := 480 * 1024 * 1024 * 1024
def WDDM_DEFAULT_BAR1 : Nat := 256 * 1024 * 1024
def WDDM_MIN_APERTURE : Nat := 1 * 1024 * 1024 * 1024
def WDDM_MAX_APERTURE : Nat := 64 * 1024 * 1024 * 1024

structure WddmSegSummary where
  segCount : Nat
  pagingSegId : Nat
  totalVram : Nat
  cpuVis : Nat
  nonVis : Nat
  aperture : Nat
  deriving Repr

def wddmPlanSegments (vramBytes bar1Bytes : Nat) : Option WddmSegSummary :=
  if vramBytes < WDDM_MIN_VRAM then none
  else if vramBytes > WDDM_MAX_VRAM then none
  else
    let totalVram := (vramBytes / WDDM_PAGE_64K) * WDDM_PAGE_64K
    let rawBar1 := if bar1Bytes = 0 then WDDM_DEFAULT_BAR1 else bar1Bytes
    let clamped := if rawBar1 > totalVram then totalVram else rawBar1
    let cpuVis := (clamped / WDDM_PAGE_64K) * WDDM_PAGE_64K
    if cpuVis = 0 then none
    else
      let nonVis := totalVram - cpuVis
      let half := totalVram / 2
      let apRaw := if half < WDDM_MIN_APERTURE then WDDM_MIN_APERTURE
                   else if half > WDDM_MAX_APERTURE then WDDM_MAX_APERTURE
                   else half
      let aperture := (apRaw / WDDM_PAGE_4K) * WDDM_PAGE_4K
      let segCount := if nonVis > 0 then 3 else 2
      some { segCount, pagingSegId := segCount, totalVram, cpuVis, nonVis, aperture }

theorem wddm_plan_segments_sound (vram bar1 : Nat) (s : WddmSegSummary)
    (h : wddmPlanSegments vram bar1 = some s) :
    s.cpuVis + s.nonVis = s.totalVram
    ∧ s.cpuVis > 0
    ∧ s.cpuVis % WDDM_PAGE_64K = 0
    ∧ s.nonVis % WDDM_PAGE_64K = 0
    ∧ WDDM_MIN_APERTURE ≤ s.aperture
    ∧ s.aperture ≤ WDDM_MAX_APERTURE
    ∧ (s.segCount = 2 ∨ s.segCount = 3)
    ∧ s.pagingSegId = s.segCount := by
  unfold wddmPlanSegments at h
  dsimp only at h
  by_cases hMin : vram < WDDM_MIN_VRAM
  · rw [ite_eq_left hMin] at h; cases h
  rw [ite_eq_right hMin] at h
  by_cases hMax : vram > WDDM_MAX_VRAM
  · rw [ite_eq_left hMax] at h; cases h
  rw [ite_eq_right hMax] at h
  generalize hTot : (vram / WDDM_PAGE_64K) * WDDM_PAGE_64K = totalVram at h ⊢
  generalize hRaw : (if bar1 = 0 then WDDM_DEFAULT_BAR1 else bar1) = rawBar1 at h
  generalize hClamped : (if rawBar1 > totalVram then totalVram else rawBar1) = clamped at h
  generalize hCpu : (clamped / WDDM_PAGE_64K) * WDDM_PAGE_64K = cpuVis at h ⊢
  by_cases hZero : cpuVis = 0
  · rw [ite_eq_left hZero] at h; cases h
  rw [ite_eq_right hZero] at h
  simp only [Option.some.injEq] at h
  cases h
  have hClampedLe : clamped ≤ totalVram := by
    rw [← hClamped]; split <;> omega
  have hCpuLe : cpuVis ≤ totalVram := by
    rw [← hCpu]; unfold WDDM_PAGE_64K at *; omega
  have hCpuMod : cpuVis % WDDM_PAGE_64K = 0 := by rw [← hCpu]; exact Nat.mul_mod_left _ _
  have hTotMod : totalVram % WDDM_PAGE_64K = 0 := by rw [← hTot]; exact Nat.mul_mod_left _ _
  dsimp only
  have hSeg : (if totalVram - cpuVis > 0 then 3 else 2) = 2 ∨ (if totalVram - cpuVis > 0 then 3 else 2) = 3 := by
    split <;> omega
  have hApLo : WDDM_MIN_APERTURE ≤
      (if totalVram / 2 < WDDM_MIN_APERTURE then WDDM_MIN_APERTURE
       else if totalVram / 2 > WDDM_MAX_APERTURE then WDDM_MAX_APERTURE else totalVram / 2) / WDDM_PAGE_4K * WDDM_PAGE_4K := by
    unfold WDDM_MIN_APERTURE WDDM_MAX_APERTURE WDDM_PAGE_4K
    split
    · omega
    · split <;> omega
  have hApHi :
      (if totalVram / 2 < WDDM_MIN_APERTURE then WDDM_MIN_APERTURE
       else if totalVram / 2 > WDDM_MAX_APERTURE then WDDM_MAX_APERTURE else totalVram / 2) / WDDM_PAGE_4K * WDDM_PAGE_4K ≤ WDDM_MAX_APERTURE := by
    unfold WDDM_MIN_APERTURE WDDM_MAX_APERTURE WDDM_PAGE_4K
    split
    · omega
    · split <;> omega
  exact ⟨by omega, by omega, hCpuMod, by unfold WDDM_PAGE_64K at *; omega, hApLo, hApHi, hSeg, rfl⟩

end GclVerify.QuotasGpfifoPolicy
