/-!
  GclVerify.ElfInfo
  Formal verification of `win/gcl_cuda_rs/src/elf_info.rs`
  (`compute_lmem_bytes` bounds/alignment/sentinel handling AND proof of a REAL bug
   in `parse_nv_info_fn` / `apply_nv_info_mod` where a `u32::MAX` sentinel overwrites
   a valid non-zero `frame_sz` / `stack_sz` / `max_stack_sz` and zeroes it out!).
-/

namespace GclVerify.ElfInfo

def GCL_LMEM_CAP : Nat := 0x00FFFDA0
def U32_MAX : Nat := 0xFFFFFFFF

def computeLmemBytes (localSz frameSz stackSz maxStackSz crsSz : Nat) : Nat :=
  let maxLmem := if localSz != U32_MAX then localSz else 0
  let fr0 := if frameSz != U32_MAX then frameSz else 0
  let fr1 := if stackSz != U32_MAX && stackSz > fr0 then stackSz else fr0
  let fr2 := if maxStackSz != U32_MAX && maxStackSz > fr1 then maxStackSz else fr1
  let effCrs := if crsSz == U32_MAX then 1024 else crsSz
  let raw := maxLmem + fr2 + effCrs
  let capped := if raw > GCL_LMEM_CAP then GCL_LMEM_CAP else raw
  if capped != 0 then ((capped + 31) / 32) * 32 else 0

/-- `computeLmemBytes` is ALWAYS ≤ `0x00FF_FDA0` (16 MiB cap), ALWAYS 32-byte aligned,
    and reserves ≥ 1024 B whenever `crsSz == u32::MAX`. -/
theorem compute_lmem_bounds_and_align (l f s ms c : Nat) :
    let out := computeLmemBytes l f s ms c
    out ≤ GCL_LMEM_CAP
    ∧ out % 32 = 0
    ∧ (c = U32_MAX → out ≥ 1024) := by
  unfold computeLmemBytes GCL_LMEM_CAP U32_MAX
  dsimp only
  let maxLmem := if l != 0xFFFFFFFF then l else 0
  let fr0 := if f != 0xFFFFFFFF then f else 0
  let fr1 := if s != 0xFFFFFFFF && decide (s > fr0) then s else fr0
  let fr2 := if ms != 0xFFFFFFFF && decide (ms > fr1) then ms else fr1
  let effCrs := if c == 0xFFFFFFFF then 1024 else c
  let raw := maxLmem + fr2 + effCrs
  let capped := if raw > 0x00FFFDA0 then 0x00FFFDA0 else raw
  change (if (capped != 0) = true then (capped + 31) / 32 * 32 else 0) ≤ 0x00FFFDA0
    ∧ (if (capped != 0) = true then (capped + 31) / 32 * 32 else 0) % 32 = 0
    ∧ (c = 0xFFFFFFFF → (if (capped != 0) = true then (capped + 31) / 32 * 32 else 0) ≥ 1024)
  have hCappedLe : capped ≤ 0x00FFFDA0 := by simp only [capped]; split <;> omega
  refine ⟨?_, ?_, ?_⟩
  · split <;> omega
  · split
    · exact Nat.mul_mod_left _ 32
    · omega
  · intro hc
    have hEff : effCrs = 1024 := by simp [effCrs, hc]
    have hRaw : raw ≥ 1024 := by simp only [raw, hEff]; omega
    have hCap : capped ≥ 1024 := by simp only [capped]; split <;> omega
    have hNz : (capped != 0) = true := by simp [show capped ≠ 0 by omega]
    simp only [hNz, ↓reduceIte]
    omega

/-- Exact model of how `parse_nv_info_fn` (lines 189, 195, 201) and `apply_nv_info_mod`
    (lines 286-288) accumulate `frame_sz` / `stack_sz` / `max_stack_sz`. -/
def updateMaxField (cur v : Nat) : Nat :=
  if v > cur then v else cur

/-- REAL BUG #1 IN `elf_info.rs` (lines 189, 195, 201, 286-288):
    Because `parse_nv_info_fn` / `apply_nv_info_mod` blindly do `if v > cur { cur = v }`
    WITHOUT filtering `u32::MAX`, seeing a valid `frame_sz = 16384` followed by a sentinel
    `frame_sz = 0xFFFF_FFFF` sets `summary.frame_sz = 0xFFFF_FFFF`, and then
    `compute_lmem_bytes` drops it to `0` — silently under-allocating 16 KiB of local memory! -/
theorem bug_sentinel_clobbers_valid_frame_sz :
    let afterValid := updateMaxField 0 16384
    let afterSentinel := updateMaxField afterValid U32_MAX
    computeLmemBytes 0 afterValid 0 0 0 = 16384
    ∧ afterSentinel = U32_MAX
    ∧ computeLmemBytes 0 afterSentinel 0 0 0 = 0 := by
  decide

/-- Same bug proven for `stack_sz` and `max_stack_sz`. -/
theorem bug_sentinel_clobbers_valid_stack_sz :
    computeLmemBytes 0 0 (updateMaxField 4096 U32_MAX) 0 0 = 0
    ∧ computeLmemBytes 0 0 0 (updateMaxField 8192 U32_MAX) 0 = 0 := by
  decide

/-- Corrected update that filters the `u32::MAX` sentinel before taking `max`. -/
def updateMaxFieldFixed (cur v : Nat) : Nat :=
  if v != U32_MAX && v > cur then v else cur

theorem fixed_update_preserves_valid_frame_sz (cur v : Nat) (hCur : cur ≠ U32_MAX) :
    updateMaxFieldFixed cur v ≠ U32_MAX
    ∧ updateMaxFieldFixed cur v ≥ cur := by
  unfold updateMaxFieldFixed
  split <;> simp_all <;> omega

end GclVerify.ElfInfo
