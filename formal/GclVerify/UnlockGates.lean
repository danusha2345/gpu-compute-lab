import Std.Tactic.BVDecide

/-!
  GclVerify.UnlockGates
  Formal verification of `kernel/gpu_unlock_gates.rs`, cross-module consistency
  with `kernel/unlock_policy.rs`, and WPR2 truncation analysis of `kernel/unlock_fsm.rs`.
-/

namespace GclVerify.UnlockGates

-- ============================================================================
-- Exact BitVec models of kernel/gpu_unlock_gates.rs
-- ============================================================================

def UGATE_OK : UInt32 := 0
def UGATE_SKIP_UNSUPPORTED : UInt32 := 2
def UGATE_ERR_INACCESSIBLE : UInt32 := 3
def UGATE_ERR_PLM_LOCKED : UInt32 := 4
def UGATE_ERR_MASTER_DIS : UInt32 := 5
def UGATE_ERR_LAYOUT_MISMATCH : UInt32 := 6
def UGATE_ERR_WINDOW_TOO_SMALL : UInt32 := 7
def UGATE_ERR_INVALID_SIZE : UInt32 := 8

def PCI_CMD_MASTER : BitVec 16 := 0x0004#16
def QUADRO_WRITE_VAL : BitVec 32 := 0x03900888#32
def QUADRO_READOUT_LOW_MASK : BitVec 32 := 0x0000003F#32
def QUADRO_READOUT_TFQ_BIT : BitVec 32 := 0x00000100#32

def isBadf (v : BitVec 32) : Bool := (v &&& 0xFFFF0000#32) == 0xBADF0000#32
def isInaccessible (v : BitVec 32) : Bool := v == 0xFFFFFFFF#32 || isBadf v
def boot0Valid (boot0 : BitVec 32) : Bool := boot0 != 0#32 && !isInaccessible boot0

def archFromBoot0 (boot0 : BitVec 32) : BitVec 32 :=
  let hi8 := (boot0 >>> 24) &&& 0xFF#32
  if hi8 == 0x21#32 then 0x21#32 else hi8 &&& 0x1F#32

def chipFromBoot0 (boot0 : BitVec 32) : BitVec 32 :=
  let hi8 := (boot0 >>> 24) &&& 0xFF#32
  if hi8 == 0x21#32 then (boot0 >>> 20) &&& 0xFFF#32 else (boot0 >>> 20) &&& 0x1FF#32

def isBlackwellArch (arch : BitVec 32) : Bool := arch == 0x1B#32 || arch == 0x21#32
def isTuringTu10x (chip : BitVec 32) : Bool :=
  chip == 0x162#32 || chip == 0x164#32 || chip == 0x166#32

def plmAllowsPl0Write (plm : BitVec 32) : Bool :=
  !isBadf plm && (plm == 0xFFFFFFFF#32 || (plm &&& 0x000000F0#32) == 0x000000F0#32)

-- ----------------------------------------------------------------------------
-- 1. Quadro Hardware Graphics Unlock
-- ----------------------------------------------------------------------------

structure QuadroPlan where
  supported : Bool
  canWrite : Bool
  reason : UInt32
  arch : BitVec 32
  quadroReg : BitVec 32
  deriving Repr, DecidableEq

def quadroRegsForBoot0 (boot0 : BitVec 32) : QuadroPlan :=
  if !boot0Valid boot0 then
    { supported := false, canWrite := false, reason := UGATE_ERR_INACCESSIBLE, arch := 0#32, quadroReg := 0#32 }
  else
    let arch := archFromBoot0 boot0
    let chip := chipFromBoot0 boot0
    if isBlackwellArch arch then
      { supported := false, canWrite := false, reason := UGATE_SKIP_UNSUPPORTED, arch, quadroReg := 0#32 }
    else if arch == 0x17#32 || arch == 0x19#32 then
      { supported := true, canWrite := false, reason := UGATE_OK, arch, quadroReg := 0x00823808#32 }
    else if arch == 0x16#32 && isTuringTu10x chip then
      { supported := true, canWrite := false, reason := UGATE_OK, arch, quadroReg := 0x00409654#32 }
    else
      { supported := false, canWrite := false, reason := UGATE_SKIP_UNSUPPORTED, arch, quadroReg := 0#32 }

def quadroPlan (boot0 featPlm masterDis : BitVec 32) : QuadroPlan :=
  let plan := quadroRegsForBoot0 boot0
  if !plan.supported then plan
  else if isBadf featPlm || isInaccessible masterDis then
    { plan with canWrite := false, reason := UGATE_ERR_INACCESSIBLE }
  else if !plmAllowsPl0Write featPlm then
    { plan with canWrite := false, reason := UGATE_ERR_PLM_LOCKED }
  else if masterDis != 0#32 then
    { plan with canWrite := false, reason := UGATE_ERR_MASTER_DIS }
  else
    { plan with canWrite := true, reason := UGATE_OK }

def quadroVerify (quadroAfter readoutAfter : BitVec 32) : Bool :=
  if isInaccessible quadroAfter || isInaccessible readoutAfter then false
  else
    quadroAfter == QUADRO_WRITE_VAL
      && (readoutAfter &&& QUADRO_READOUT_LOW_MASK) == 0#32
      && (readoutAfter &&& QUADRO_READOUT_TFQ_BIT) != 0#32

/-- GA102 with foundry high bits (`0xb72000a1`) resolves cleanly to arch 0x17, chip 0x172,
    and selects Quadro register `0x00823808`. -/
theorem quadro_ga102_foundry_bits :
    archFromBoot0 0xB72000A1#32 = 0x17#32
    ∧ chipFromBoot0 0xB72000A1#32 = 0x172#32
    ∧ (quadroRegsForBoot0 0xB72000A1#32).supported = true
    ∧ (quadroRegsForBoot0 0xB72000A1#32).quadroReg = 0x00823808#32 := by
  decide

/-- Blackwell (0x1B / 0x21) and Turing TU11x (0x167/0x168/0x169) are ALWAYS rejected for Quadro writes. -/
theorem quadro_skips_blackwell_and_tu11x (boot0 featPlm masterDis : BitVec 32)
    (h : isBlackwellArch (archFromBoot0 boot0) = true
       ∨ (archFromBoot0 boot0 = 0x16#32
          ∧ (chipFromBoot0 boot0 = 0x167#32
             ∨ chipFromBoot0 boot0 = 0x168#32
             ∨ chipFromBoot0 boot0 = 0x169#32))) :
    (quadroPlan boot0 featPlm masterDis).canWrite = false
    ∧ (quadroPlan boot0 featPlm masterDis).supported = false := by
  unfold quadroPlan quadroRegsForBoot0 boot0Valid isInaccessible isBadf isBlackwellArch isTuringTu10x archFromBoot0 chipFromBoot0 at *
  bv_decide

/-- Safety: `quadroPlan` sets `canWrite = true` only when `masterDis == 0`, `boot0` is valid,
    `featPlm` is not `0xBADFxxxx`, and `plmAllowsPl0Write featPlm = true`. -/
theorem quadro_plan_write_safety (boot0 featPlm masterDis : BitVec 32)
    (hW : (quadroPlan boot0 featPlm masterDis).canWrite = true) :
    boot0Valid boot0 = true
    ∧ masterDis = 0#32
    ∧ isBadf featPlm = false
    ∧ plmAllowsPl0Write featPlm = true
    ∧ isBlackwellArch (archFromBoot0 boot0) = false := by
  unfold quadroPlan quadroRegsForBoot0 boot0Valid isInaccessible isBadf isBlackwellArch isTuringTu10x plmAllowsPl0Write archFromBoot0 chipFromBoot0 at *
  bv_decide

/-- REAL FINDING #1: `quadroPlan` accepts `featPlm = 0xFFFF_FFFF` (bus error / inaccessible BAR0!)
    and returns `canWrite = true` when `masterDis = 0`.
    Note: `gcl_rs_ugate_quadro_plan` only checks `is_badf(feat_plm_val)`, not `is_inaccessible(feat_plm_val)`. -/
theorem finding_quadro_plan_accepts_plm_all_ones :
    isInaccessible 0xFFFFFFFF#32 = true
    ∧ (quadroPlan 0x172000A1#32 0xFFFFFFFF#32 0#32).canWrite = true
    ∧ (quadroPlan 0x172000A1#32 0xFFFFFFFF#32 0#32).reason = UGATE_OK := by
  decide

/-- `quadroVerify` rejects all PRI faults and requires exact write value + TFQ bit + clear low 6 bits. -/
theorem quadro_verify_sound (q r : BitVec 32) (hOk : quadroVerify q r = true) :
    isInaccessible q = false
    ∧ isInaccessible r = false
    ∧ q = 0x03900888#32
    ∧ (r &&& 0x3F#32) = 0#32
    ∧ (r &&& 0x100#32) ≠ 0#32 := by
  unfold quadroVerify isInaccessible isBadf QUADRO_WRITE_VAL QUADRO_READOUT_LOW_MASK QUADRO_READOUT_TFQ_BIT at *
  bv_decide

-- ----------------------------------------------------------------------------
-- 2. Upstream PCI Bridge Bus-Master Enable (`BridgeMaster`)
-- ----------------------------------------------------------------------------

def bmePlanNewCmd (cmd : BitVec 16) : Option (BitVec 16 × Bool) :=
  if cmd == 0xFFFF#16 then none
  else
    let need := (cmd &&& PCI_CMD_MASTER) == 0#16
    some (if need then cmd ||| PCI_CMD_MASTER else cmd, need)

def bmeRestorePlan (origCmd curCmd : BitVec 16) : Option (BitVec 16 × Bool) :=
  if origCmd == 0xFFFF#16 || curCmd == 0xFFFF#16 then none
  else
    let desired := (curCmd &&& ~~~PCI_CMD_MASTER) ||| (origCmd &&& PCI_CMD_MASTER)
    some (desired, desired != curCmd)

def bmeVerifyRestored (origCmd afterCmd : BitVec 16) : Bool :=
  if origCmd == 0xFFFF#16 || afterCmd == 0xFFFF#16 then false
  else (origCmd &&& PCI_CMD_MASTER) == (afterCmd &&& PCI_CMD_MASTER)

/-- Total correctness of `BridgeMaster` (when PCI_COMMAND is not all-1s `0xFFFB` with BME toggling to `0xFFFF`):
    1) enabling BME sets bit 2 and preserves all other 15 bits;
    2) restoring BME from ANY intermediate `curCmd` (`curCmd ≠ 0xFFFF`, and not `0xFFFB` when `origCmd` had BME=1)
       restores bit 2 to `origCmd`, preserves all other 15 bits of `curCmd`, and passes `bmeVerifyRestored`;
    3) chaining `bmePlan` → `bmeRestorePlan` is the EXACT 16-bit identity! -/
theorem bme_plan_and_restore_exact (origCmd curCmd : BitVec 16)
    (hO : origCmd ≠ 0xFFFF#16) (hNotFffb : origCmd ≠ 0xFFFB#16)
    (hC : curCmd ≠ 0xFFFF#16)
    (hCurNotFffb : curCmd ≠ 0xFFFB#16 ∨ (origCmd &&& PCI_CMD_MASTER) = 0#16) :
    let enabled := origCmd ||| PCI_CMD_MASTER
    let restored := (curCmd &&& ~~~PCI_CMD_MASTER) ||| (origCmd &&& PCI_CMD_MASTER)
    bmePlanNewCmd origCmd = some (enabled, (origCmd &&& PCI_CMD_MASTER) == 0#16)
    ∧ (enabled &&& PCI_CMD_MASTER) = PCI_CMD_MASTER
    ∧ (enabled &&& ~~~PCI_CMD_MASTER) = (origCmd &&& ~~~PCI_CMD_MASTER)
    ∧ bmeRestorePlan origCmd curCmd = some (restored, restored != curCmd)
    ∧ (restored &&& ~~~PCI_CMD_MASTER) = (curCmd &&& ~~~PCI_CMD_MASTER)
    ∧ bmeVerifyRestored origCmd restored = true
    ∧ bmeRestorePlan origCmd enabled = some (origCmd, enabled != origCmd) := by
  have hEnNe : (origCmd ||| PCI_CMD_MASTER) ≠ 0xFFFF#16 := by unfold PCI_CMD_MASTER; bv_decide
  have hRNe : ((curCmd &&& ~~~PCI_CMD_MASTER) ||| (origCmd &&& PCI_CMD_MASTER)) ≠ 0xFFFF#16 := by
    unfold PCI_CMD_MASTER at hCurNotFffb ⊢; bv_decide
  refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
  · unfold bmePlanNewCmd; simp [hO]; unfold PCI_CMD_MASTER; bv_decide
  · unfold PCI_CMD_MASTER; bv_decide
  · unfold PCI_CMD_MASTER; bv_decide
  · unfold bmeRestorePlan; simp [hO, hC]
  · unfold PCI_CMD_MASTER; bv_decide
  · unfold bmeVerifyRestored
    rw [ite_eq_right (by simp [hO, hRNe])]
    unfold PCI_CMD_MASTER; bv_decide
  · unfold bmeRestorePlan
    rw [ite_eq_right (by simp [hO, hEnNe])]
    have hEq : ((origCmd ||| PCI_CMD_MASTER) &&& ~~~PCI_CMD_MASTER) ||| (origCmd &&& PCI_CMD_MASTER) = origCmd := by
      unfold PCI_CMD_MASTER; bv_decide
    dsimp only
    rw [hEq]
    congr 2
    exact bne_comm.symm

/-- Edge case: `origCmd = 0xFFFB` (all reserved bits 1, BME 0) enables to `0xFFFF`,
    and `curCmd = 0xFFFB` with `origCmd = 0x0004` restores to `0xFFFF`,
    which `bmeRestorePlan` / `bmeVerifyRestored` reject as inaccessible.
    (Safe on real PCI_COMMAND registers where reserved bits [15:11] are 0.) -/
theorem finding_bme_0xfffb_enables_to_0xffff :
    bmePlanNewCmd 0xFFFB#16 = some (0xFFFF#16, true)
    ∧ bmeRestorePlan 0xFFFB#16 0xFFFF#16 = none
    ∧ bmeVerifyRestored 0x0004#16 0xFFFF#16 = false := by
  decide

-- ----------------------------------------------------------------------------
-- 3. Deterministic Safe TPC / SM Floorsweep Mask
-- ----------------------------------------------------------------------------

def tpcSafeMask (reconf defective disableCp statusDis : BitVec 32) : BitVec 32 :=
  if isInaccessible reconf || isInaccessible defective
     || isInaccessible disableCp || isInaccessible statusDis then
    0#32
  else
    reconf &&& ~~~(defective ||| disableCp) &&& statusDis

/-- Absolute silicon safety theorem for `gcl_rs_ugate_tpc_safe_mask`:
    across ALL 2^128 register combinations, the output mask NEVER sets any bit in
    `defective`, `disableCp`, `~reconf`, or `~statusDis`, and is 0 on any PRI fault. -/
theorem tpc_safe_mask_invariants (reconf def_ cp status : BitVec 32) :
    let m := tpcSafeMask reconf def_ cp status
    (m &&& def_) = 0#32
    ∧ (m &&& cp) = 0#32
    ∧ (m &&& ~~~reconf) = 0#32
    ∧ (m &&& ~~~status) = 0#32
    ∧ ((isInaccessible reconf || isInaccessible def_ || isInaccessible cp || isInaccessible status) = true → m = 0#32) := by
  unfold tpcSafeMask isInaccessible isBadf
  bv_decide

-- ----------------------------------------------------------------------------
-- 4. BAR1 Expansion Preflight (AD102 64G & Turing XVE ReBAR)
-- ----------------------------------------------------------------------------

def ad102PreflightCanExpand (boot0 : BitVec 32) (devId : BitVec 16)
    (cya cfg : BitVec 32) (targetGib : BitVec 32) (parentWin : BitVec 64) : Bool :=
  if !boot0Valid boot0 then false
  else if archFromBoot0 boot0 == 0x19#32 && chipFromBoot0 boot0 == 0x192#32 && devId == 0x2684#16 then
    let tg := if targetGib == 0#32 then 64#32 else targetGib
    tg == 64#32
      && !isInaccessible cya && !isInaccessible cfg
      && cya == 0x28#32 && cfg == 0x80000009#32
      && parentWin >= (64#64 <<< 30)
  else false

theorem ad102_bar1_preflight_sound (boot0 : BitVec 32) (devId : BitVec 16)
    (cya cfg tg : BitVec 32) (win : BitVec 64)
    (h : ad102PreflightCanExpand boot0 devId cya cfg tg win = true) :
    archFromBoot0 boot0 = 0x19#32
    ∧ chipFromBoot0 boot0 = 0x192#32
    ∧ devId = 0x2684#16
    ∧ cya = 0x28#32
    ∧ cfg = 0x80000009#32
    ∧ (tg = 0#32 ∨ tg = 64#32)
    ∧ win ≥ (64#64 <<< 30) := by
  unfold ad102PreflightCanExpand boot0Valid isInaccessible isBadf archFromBoot0 chipFromBoot0 at *
  bv_decide

/-- Turing XVE ReBAR advertise mask fits inside PCIe ReBAR Cap bits [23:4] with target bit set
    for every valid power-of-two size in {1, 2, 4, 8, 16, 32, 64} GiB. -/
theorem turing_rebar_mask_fits_cap23_4 (gib : BitVec 32)
    (h : gib = 1#32 ∨ gib = 2#32 ∨ gib = 4#32 ∨ gib = 8#32 ∨ gib = 16#32 ∨ gib = 32#32 ∨ gib = 64#32) :
    let idx := if gib = 1#32 then 10#32 else if gib = 2#32 then 11#32 else if gib = 4#32 then 12#32
               else if gib = 8#32 then 13#32 else if gib = 16#32 then 14#32 else if gib = 32#32 then 15#32 else 16#32
    let mask := ((1#32 <<< (idx + 1#32)) - 1#32) <<< 4
    (mask &&& 0xFF00000F#32) = 0#32
    ∧ (mask &&& (1#32 <<< (idx + 4#32))) ≠ 0#32 := by
  rcases h with rfl | rfl | rfl | rfl | rfl | rfl | rfl <;> decide

-- ----------------------------------------------------------------------------
-- 5. Blackwell GB20x Read-Only Telemetry Decoder
-- ----------------------------------------------------------------------------

def blackwellCanUnlockFromHost (_boot0 _plm _r1 _fmla _dis : BitVec 32) : Bool := false

theorem blackwell_never_unlocks_from_host (b p r f d : BitVec 32) :
    blackwellCanUnlockFromHost b p r f d = false := rfl

-- ----------------------------------------------------------------------------
-- 6. Cross-Module Consistency: `unlock_policy.rs` vs `gpu_unlock_gates.rs`
-- ----------------------------------------------------------------------------

def policyChipFromBoot0 (boot0 : BitVec 32) : BitVec 32 :=
  let hi8 := (boot0 >>> 24) &&& 0xFF#32
  if hi8 == 0x21#32 then (boot0 >>> 20) &&& 0xFFF#32 else (boot0 >>> 20) &&& 0x1FF#32

def policyArchFromChip (chip : BitVec 32) : UInt32 :=
  if 0x160#32 <= chip && chip <= 0x16F#32 then 1 -- TURING
  else if 0x170#32 <= chip && chip <= 0x17F#32 then 2 -- AMPERE
  else if 0x180#32 <= chip && chip <= 0x18F#32 then 3 -- HOPPER
  else if 0x190#32 <= chip && chip <= 0x19F#32 then 4 -- ADA
  else if (0x1B0#32 <= chip && chip <= 0x1BF#32) || (0x210#32 <= chip && chip <= 0x21F#32) then 5 -- BLACKWELL
  else 0 -- UNKNOWN

def policyArchFromPci (dev : BitVec 16) : UInt32 :=
  if (0x1E00#16 <= dev && dev <= 0x1FFF#16) || (0x2180#16 <= dev && dev <= 0x21FF#16) then 1
  else if (0x2080#16 <= dev && dev <= 0x20FF#16) || (0x2200#16 <= dev && dev <= 0x22FF#16) || (0x2400#16 <= dev && dev <= 0x25FF#16) then 2
  else if 0x2300#16 <= dev && dev <= 0x23FF#16 then 3
  else if 0x2600#16 <= dev && dev <= 0x28FF#16 then 4
  else if 0x2900#16 <= dev && dev <= 0x2DFF#16 then 5
  else 0

def policyClassifyArch (boot0 : BitVec 32) (dev : BitVec 16) : UInt32 :=
  if boot0 != 0#32 && boot0 != 0xFFFFFFFF#32 then
    let a := policyArchFromChip (policyChipFromBoot0 boot0)
    if a != 0 then a else policyArchFromPci dev
  else policyArchFromPci dev

/-- FIXED (cross-module consistency):
    `unlock_policy::chip_from_boot0` now matches `gpu_unlock_gates::chip_from_boot0` for ALL `boot0`,
    and ANY Blackwell `boot0` (`0x1B*` or `0x21*`) classifies as `BLACKWELL (5)` regardless of PCI device ID! -/
theorem unlock_policy_matches_gates_and_blackwell_gb21x (boot0 : BitVec 32) (dev : BitVec 16)
    (hValid : boot0 ≠ 0#32 ∧ boot0 ≠ 0xFFFFFFFF#32) :
    policyChipFromBoot0 boot0 = chipFromBoot0 boot0
    ∧ (isBlackwellArch (archFromBoot0 boot0) = true → policyClassifyArch boot0 dev = 5) := by
  refine ⟨by unfold policyChipFromBoot0 chipFromBoot0; rfl, ?_⟩
  intro hBw
  have hRange : (0x1B0#32 ≤ policyChipFromBoot0 boot0 ∧ policyChipFromBoot0 boot0 ≤ 0x1BF#32)
      ∨ (0x210#32 ≤ policyChipFromBoot0 boot0 ∧ policyChipFromBoot0 boot0 ≤ 0x21F#32) := by
    unfold isBlackwellArch archFromBoot0 at hBw
    unfold policyChipFromBoot0
    bv_decide
  have hNotOther : ¬ (0x160#32 ≤ policyChipFromBoot0 boot0 ∧ policyChipFromBoot0 boot0 ≤ 0x16F#32)
      ∧ ¬ (0x170#32 ≤ policyChipFromBoot0 boot0 ∧ policyChipFromBoot0 boot0 ≤ 0x17F#32)
      ∧ ¬ (0x180#32 ≤ policyChipFromBoot0 boot0 ∧ policyChipFromBoot0 boot0 ≤ 0x18F#32)
      ∧ ¬ (0x190#32 ≤ policyChipFromBoot0 boot0 ∧ policyChipFromBoot0 boot0 ≤ 0x19F#32) := by
    bv_decide
  have hArch5 : policyArchFromChip (policyChipFromBoot0 boot0) = 5 := by
    unfold policyArchFromChip
    simp [hRange, hNotOther]
  unfold policyClassifyArch
  simp [hValid.1, hValid.2, hArch5]

-- ----------------------------------------------------------------------------
-- 7. `unlock_fsm.rs::gcl_rs_ufsm_eval_fwsec_result` guarded 64→32 conversion
-- ----------------------------------------------------------------------------

def ufsmBooterHiChecked (frtsEnd : BitVec 64) : Option (BitVec 32) :=
  if frtsEnd < 0x20000#64 || (frtsEnd &&& 0x1FFFF#64) ≠ 0#64 then none
  else
    let hiPages := (frtsEnd - 0x20000#64) >>> 12
    if hiPages > 0x0FFFFFFF#64 then none
    else some ((hiPages <<< 4).truncate 32)

/-- FIXED: `ufsmBooterHiChecked` rejects `≥ 1 TiB + 128 KiB` and NEVER wraps silently. -/
theorem ufsm_booter_hi_checked_exact (frtsEnd : BitVec 64) (hi : BitVec 32)
    (h : ufsmBooterHiChecked frtsEnd = some hi) :
    ((hi.zeroExtend 64) >>> 4) = ((frtsEnd - 0x20000#64) >>> 12) := by
  unfold ufsmBooterHiChecked at h
  dsimp only at h
  split at h; · cases h
  split at h; · cases h
  simp only [Option.some.injEq] at h
  subst h
  bv_decide

end GclVerify.UnlockGates
