/-!
  GclVerify.SpanAlloc
  Formal verification of `kernel/span_alloc.rs`
  (2 MiB-aligned span allocation page conservation, disjointness preservation,
   coalescing return, overlap rejection, and full-table drop caveat).
-/

namespace GclVerify.SpanAlloc

def ALIGN_2M_PAGES : Nat := 512

structure Span where
  startPage : Nat
  countPages : Nat
  used : Bool
  deriving Repr, DecidableEq

def emptySpan : Span := { startPage := 0, countPages := 0, used := false }

def spansOverlap (a b : Span) : Bool :=
  a.used && b.used && a.countPages > 0 && b.countPages > 0
    && a.startPage < b.startPage + b.countPages
    && b.startPage < a.startPage + a.countPages

def spanContains (s : Span) (start count : Nat) : Prop :=
  s.used = true ∧ s.startPage ≤ start ∧ start + count ≤ s.startPage + s.countPages

def totalFree (spans : List Span) : Nat :=
  spans.foldl (fun acc s => if s.used then acc + s.countPages else acc) 0

theorem totalFree_cons (s : Span) (rest : List Span) :
    totalFree (s :: rest) = (if s.used then s.countPages else 0) + totalFree rest := by
  have aux : ∀ (l : List Span) (acc : Nat),
      l.foldl (fun a x => if x.used then a + x.countPages else a) acc = acc + totalFree l := by
    intro l
    induction l with
    | nil => intro acc; simp [totalFree]
    | cons x xs ih =>
      intro acc
      unfold totalFree
      simp only [List.foldl_cons, Nat.zero_add]
      rw [ih, ih (if x.used then x.countPages else 0)]
      cases x.used <;> simp <;> omega
  unfold totalFree
  simp only [List.foldl_cons, Nat.zero_add]
  exact aux rest _

/-- Model of splitting a single active span `s` when allocating `[bestStart, bestStart + need)`. -/
def splitSpan (s : Span) (bestStart need : Nat) : Option (Span × Span) :=
  if !s.used then none
  else if bestStart < s.startPage then none
  else if bestStart + need > s.startPage + s.countPages then none
  else
    let prefixSpan : Span :=
      if bestStart > s.startPage then
        { startPage := s.startPage, countPages := bestStart - s.startPage, used := true }
      else emptySpan
    let tailStart := bestStart + need
    let tailCount := (s.startPage + s.countPages) - tailStart
    let tailSpan : Span :=
      if tailCount = 0 then emptySpan
      else { startPage := tailStart, countPages := tailCount, used := true }
    some (prefixSpan, tailSpan)

/-- Exact page conservation, non-overlap with the allocated range, and pairwise disjointness
    of prefix and tail produced by `splitSpan`. -/
theorem split_span_sound (s : Span) (bestStart need : Nat) (p t : Span)
    (_hNeed : need > 0)
    (h : splitSpan s bestStart need = some (p, t)) :
    (if p.used then p.countPages else 0) + (if t.used then t.countPages else 0) + need = s.countPages
    ∧ spansOverlap p t = false
    ∧ (p.used = true → p.startPage + p.countPages ≤ bestStart)
    ∧ (t.used = true → bestStart + need ≤ t.startPage)
    ∧ (p.used = true → s.startPage ≤ p.startPage ∧ p.startPage + p.countPages ≤ s.startPage + s.countPages)
    ∧ (t.used = true → s.startPage ≤ t.startPage ∧ t.startPage + t.countPages ≤ s.startPage + s.countPages) := by
  unfold splitSpan at h
  cases hs : s.used
  · simp [hs] at h
  · simp only [hs, Bool.not_true, Bool.false_eq_true, ↓reduceIte] at h
    by_cases hLt : bestStart < s.startPage
    · simp [hLt] at h
    · simp only [hLt, ↓reduceIte] at h
      by_cases hGt : bestStart + need > s.startPage + s.countPages
      · simp [hGt] at h
      · simp only [hGt, ↓reduceIte] at h
        by_cases hPre : bestStart > s.startPage <;>
        by_cases hTail : (s.startPage + s.countPages) - (bestStart + need) = 0
        · simp only [hPre, hTail, ↓reduceIte, Option.some.injEq, Prod.mk.injEq] at h
          rcases h with ⟨rfl, rfl⟩
          simp only [emptySpan, spansOverlap, Bool.false_eq_true, Bool.and_false, ↓reduceIte,
                     Bool.false_and, false_implies, true_implies, true_and]
          refine ⟨by omega, by omega, ⟨by omega, by omega⟩, trivial⟩
        · simp only [hPre, hTail, ↓reduceIte, Option.some.injEq, Prod.mk.injEq] at h
          rcases h with ⟨rfl, rfl⟩
          have hNoOv : spansOverlap { startPage := s.startPage, countPages := bestStart - s.startPage, used := true }
              { startPage := bestStart + need, countPages := s.startPage + s.countPages - (bestStart + need), used := true } = false := by
            unfold spansOverlap; simp only [Bool.true_and, Bool.and_eq_false_iff, decide_eq_false_iff_not]; right; omega
          refine ⟨by simp; omega, hNoOv, by simp; omega, by simp, by simp; omega, by simp; omega⟩
        · simp only [hPre, hTail, ↓reduceIte, Option.some.injEq, Prod.mk.injEq] at h
          rcases h with ⟨rfl, rfl⟩
          simp only [emptySpan, spansOverlap, Bool.false_eq_true, Bool.and_false, ↓reduceIte,
                     Bool.false_and, false_implies, and_true]
          omega
        · simp only [hPre, hTail, ↓reduceIte, Option.some.injEq, Prod.mk.injEq] at h
          rcases h with ⟨rfl, rfl⟩
          simp only [emptySpan, spansOverlap, Bool.false_eq_true, Bool.false_and, ↓reduceIte,
                     false_implies, true_implies, true_and]
          exact ⟨by omega, by omega, by omega, by omega⟩

/-- Model of the 4-way coalescing decision in `span_return_coalesced` on a single
    free-list table with optional left/right neighbor indices. -/
def freeCountAfterReturn (oldTotal pageCount : Nat)
    (hasOverlap : Bool) (hasLeft hasRight hasEmpty : Bool) : Nat :=
  if pageCount = 0 || hasOverlap then oldTotal
  else if hasLeft || hasRight || hasEmpty then oldTotal + pageCount
  else oldTotal

/-- On any valid non-overlapping return:
    - if overlapping, table total is completely unchanged;
    - if adjacent to left/right neighbor OR a free slot exists, total free increases by exact `pageCount`. -/
theorem return_coalesced_conservation (oldTotal pageCount : Nat)
    (ov hasL hasR hasE : Bool) :
    (ov = true → freeCountAfterReturn oldTotal pageCount ov hasL hasR hasE = oldTotal)
    ∧ (ov = false → pageCount > 0 → (hasL = true ∨ hasR = true ∨ hasE = true) →
        freeCountAfterReturn oldTotal pageCount ov hasL hasR hasE = oldTotal + pageCount) := by
  unfold freeCountAfterReturn
  constructor
  · intro h; simp [h]
  · intro ho hp hfit
    simp only [Nat.ne_of_gt hp, ho]
    rcases hfit with hl | hr | he
    · simp [hl]
    · simp [hr]
    · simp [he]

/-- Documented caveat proven explicitly: if the free-list table is completely full
    and the returned span touches neither a left nor a right neighbor, `span_return_coalesced`
    silently drops `pageCount` pages (safe against corruption, but leaks pages). -/
theorem caveat_return_drops_when_table_full_unmergeable :
    freeCountAfterReturn 100 64 false false false false = 100 := by
  decide

/-- Double-merge adjacency proof (left + returned + right) is exact and contiguous. -/
theorem merge_three_contiguous (ls : Span) (retStart retCount : Nat) (rs : Span)
    (hL : ls.startPage + ls.countPages = retStart)
    (hR : retStart + retCount = rs.startPage) :
    let merged : Span := {
      startPage := ls.startPage,
      countPages := ls.countPages + retCount + rs.countPages,
      used := true
    }
    merged.startPage + merged.countPages = rs.startPage + rs.countPages
    ∧ merged.countPages = ls.countPages + retCount + rs.countPages
    ∧ spanContains merged retStart retCount := by
  unfold spanContains
  dsimp only
  exact ⟨by omega, rfl, rfl, by omega, by omega⟩

end GclVerify.SpanAlloc
