import Mathlib

/-!
How far the price can be from the exact integral, for every input.

`termN`, `sumN` and `IsIntegral` are `term_at`, `sum_at` and `is_integral` of `curve.rs`,
where Verus proves that they are what the program computes. Here they are compared with
the real integral of `e^(2 t^3)`.
-/

open Real MeasureTheory intervalIntegral Finset

namespace Curve

def ONE : ℕ := 2 ^ 56

def cubeN (x : ℕ) : ℕ := x * x / ONE * x / ONE

def termN (x : ℕ) : ℕ → ℕ
  | 0 => ONE
  | k + 1 => termN x k * (2 * cubeN x) / ONE / (k + 1)

def sumN (x : ℕ) : ℕ → ℕ
  | 0 => x
  | k + 1 => sumN x k + termN x (k + 1) * x / ONE / (3 * (k + 1) + 1)

def IsIntegral (x s : ℕ) : Prop := ∃ k, termN x k = 0 ∧ s = sumN x k

/-- The integral itself. -/
noncomputable def G (y : ℝ) : ℝ := ∫ t in (0 : ℝ)..y, exp (2 * t ^ 3)

/-- The terms of its series. -/
noncomputable def T (y : ℝ) (k : ℕ) : ℝ := (2 * y ^ 3) ^ k / k.factorial

lemma one_pos : (0 : ℝ) < (ONE : ℝ) := by norm_num [ONE]

/-! ### The series is the integral -/

lemma series (y : ℝ) (hy : 0 ≤ y) :
    HasSum (fun k : ℕ => T y k * y / (3 * k + 1)) (G y) := by
  have h := intervalIntegral.hasSum_integral_of_dominated_convergence (μ := volume)
    (a := 0) (b := y) (F := fun (k : ℕ) (t : ℝ) => (2 * t ^ 3) ^ k / k.factorial)
    (f := fun t => exp (2 * t ^ 3)) (fun k _ => (2 * y ^ 3) ^ k / k.factorial)
    (fun k => by
      apply Continuous.aestronglyMeasurable
      fun_prop)
    (fun k => by
      refine Filter.Eventually.of_forall fun t ht => ?_
      rw [Set.uIoc_of_le hy] at ht
      have h0 : 0 ≤ 2 * t ^ 3 := by have := ht.1.le; positivity
      have h1 : 2 * t ^ 3 ≤ 2 * y ^ 3 := by
        have := pow_le_pow_left₀ ht.1.le ht.2 3
        linarith
      rw [Real.norm_of_nonneg (by positivity)]
      gcongr)
    (Filter.Eventually.of_forall fun t _ => Real.summable_pow_div_factorial _)
    (by simp)
    (Filter.Eventually.of_forall fun t _ => by
      have := NormedSpace.expSeries_div_hasSum_exp (𝔸 := ℝ) (2 * t ^ 3)
      rwa [← Real.exp_eq_exp_ℝ] at this)
  have e : (fun k : ℕ => ∫ t in (0 : ℝ)..y, (2 * t ^ 3) ^ k / (k.factorial : ℝ)) =
      fun k : ℕ => T y k * y / (3 * k + 1) := by
    funext k
    have : (fun t : ℝ => (2 * t ^ 3) ^ k / (k.factorial : ℝ)) =
        fun t => 2 ^ k / (k.factorial : ℝ) * t ^ (3 * k) := by
      funext t; rw [mul_pow, ← pow_mul]; ring
    rw [this, intervalIntegral.integral_const_mul, integral_pow]
    have : ((3 * k : ℕ) : ℝ) + 1 = 3 * k + 1 := by push_cast; ring
    rw [this, T, mul_pow, ← pow_mul, zero_pow (by omega)]
    field_simp
    ring
  rw [e] at h
  exact h

/-! ### Each term, rounded down twice, loses little -/

lemma floor2 (p d : ℕ) (hd : 0 < d) :
    (p : ℝ) / (ONE * d) - 1 < ((p / ONE / d : ℕ) : ℝ) ∧
      ((p / ONE / d : ℕ) : ℝ) ≤ (p : ℝ) / (ONE * d) := by
  rw [Nat.div_div_eq_div_mul]
  have h0 : 0 < ONE * d := Nat.mul_pos (by norm_num [ONE]) hd
  constructor
  · have := Nat.lt_floor_add_one ((p : ℝ) / ((ONE * d : ℕ) : ℝ))
    rw [Nat.floor_div_eq_div] at this
    push_cast at this ⊢
    linarith
  · have := @Nat.cast_div_le ℝ _ _ _ p (ONE * d)
    push_cast at this ⊢
    exact this

/-- `x` as a number from 0 to 1.5. -/
noncomputable def real (x : ℕ) : ℝ := (x : ℝ) / ONE

/-- What the terms are at most, on a curve up to `Y`. -/
def M (Y : ℚ) : ℕ → ℚ
  | 0 => 1
  | k + 1 => M Y k * (2 * Y ^ 3) / (k + 1)

/-- How far they are too low, in steps of 2^-56. -/
def e (Y : ℚ) : ℕ → ℚ
  | 0 => 0
  | k + 1 => (2 * Y ^ 3 * e Y k + (2 * Y + 2) * M Y k) / (k + 1) + 1

/-- The same for the sum. -/
def E (Y : ℚ) : ℕ → ℚ
  | 0 => 0
  | k + 1 => E Y k + e Y (k + 1) * Y / (3 * (k + 1) + 1) + 1

lemma M_nonneg {Y : ℚ} (hY : 0 ≤ Y) (k : ℕ) : 0 ≤ M Y k := by
  induction k with
  | zero => norm_num [M]
  | succ k ih => unfold M; positivity

lemma e_nonneg {Y : ℚ} (hY : 0 ≤ Y) (k : ℕ) : 0 ≤ e Y k := by
  induction k with
  | zero => norm_num [e]
  | succ k ih => have := M_nonneg hY k; unfold e; positivity

lemma T_nonneg {y : ℝ} (hy : 0 ≤ y) (k : ℕ) : 0 ≤ T y k := by unfold T; positivity

lemma T_succ (y : ℝ) (k : ℕ) : T y (k + 1) = T y k * (2 * y ^ 3) / (k + 1) := by
  unfold T
  rw [Nat.factorial_succ, pow_succ]
  push_cast
  field_simp

lemma T_le_M {Y : ℚ} {y : ℝ} (hy : 0 ≤ y) (h : y ≤ Y) (k : ℕ) : T y k ≤ M Y k := by
  induction k with
  | zero => simp [T, M]
  | succ k ih =>
    rw [T_succ]; unfold M; push_cast
    have := T_nonneg hy k
    have : y ^ 3 ≤ (Y : ℝ) ^ 3 := pow_le_pow_left₀ hy h 3
    have : (0 : ℝ) ≤ M Y k := (T_nonneg hy k).trans ih
    gcongr

lemma cube_bounds (x : ℕ) :
    (ONE : ℝ) * real x ^ 3 - real x - 1 ≤ cubeN x ∧ (cubeN x : ℝ) ≤ ONE * real x ^ 3 := by
  have h0 := one_pos
  have hx : (0 : ℝ) ≤ real x := by unfold real; positivity
  have xe : (x : ℝ) = ONE * real x := by unfold real; field_simp
  have f := fun p => floor2 p 1 one_pos'
  have a := f (x * x)
  have b := f (x * x / ONE * x)
  simp only [Nat.div_one, Nat.cast_one, mul_one] at a b
  push_cast at a b
  have a1 : (x : ℝ) * x / ONE = ONE * real x ^ 2 := by rw [xe]; field_simp
  rw [a1] at a
  have key : ∀ q : ℝ, q * x / ONE = q * real x := by intro q; unfold real; ring
  rw [key] at b
  unfold cubeN
  constructor
  · nlinarith [mul_le_mul_of_nonneg_right a.1.le hx, b.1]
  · nlinarith [mul_le_mul_of_nonneg_right a.2 hx, b.2]
where one_pos' : 0 < 1 := by norm_num

lemma term_bounds {Y : ℚ} (x : ℕ) (h : real x ≤ Y) (k : ℕ) :
    (ONE : ℝ) * T (real x) k - e Y k ≤ termN x k ∧ (termN x k : ℝ) ≤ ONE * T (real x) k := by
  have h0 := one_pos
  have hx : (0 : ℝ) ≤ real x := by unfold real; positivity
  have hYr : (0 : ℝ) ≤ Y := hx.trans h
  have hY : 0 ≤ Y := by exact_mod_cast hYr
  induction k with
  | zero => simp [T, e, termN]
  | succ k ih =>
    set y := real x
    have c := cube_bounds x
    have ek : (0 : ℝ) ≤ e Y k := by exact_mod_cast e_nonneg hY k
    have tn : (0 : ℝ) ≤ termN x k := by positivity
    have t0 := T_nonneg hx k
    have tM := T_le_M hx h k
    have hk : (0 : ℝ) < (k : ℝ) + 1 := by positivity
    have f := floor2 (termN x k * (2 * cubeN x)) (k + 1) (by omega)
    have st : termN x (k + 1) = termN x k * (2 * cubeN x) / ONE / (k + 1) := rfl
    rw [st, T_succ]
    push_cast at f ⊢
    have y3 : y ^ 3 ≤ (Y : ℝ) ^ 3 := pow_le_pow_left₀ hx h 3
    constructor
    · -- what is lost before the last rounding
      have lose : (ONE : ℝ) * (T y k * (2 * y ^ 3)) - termN x k * (2 * cubeN x) / ONE ≤
          2 * Y ^ 3 * e Y k + (2 * Y + 2) * M Y k := by
        have s1 : (termN x k : ℝ) * (2 * y ^ 3) - termN x k / ONE * (2 * y + 2) ≤
            termN x k * (2 * cubeN x) / ONE := by
          rw [le_div_iff₀ h0]
          have : (termN x k : ℝ) / ONE * ONE = termN x k := by field_simp
          have := mul_le_mul_of_nonneg_left c.1 tn
          have q : ((termN x k : ℝ) * (2 * y ^ 3) - termN x k / ONE * (2 * y + 2)) * ONE =
              2 * (termN x k * (ONE * y ^ 3 - y - 1)) := by field_simp; ring
          rw [q]; linarith
        have s2 : (termN x k : ℝ) / ONE * (2 * y + 2) ≤ M Y k * (2 * Y + 2) := by
          have : (termN x k : ℝ) / ONE ≤ M Y k := by
            rw [div_le_iff₀ h0]; nlinarith [ih.2]
          have : (0 : ℝ) ≤ termN x k / ONE := by positivity
          have : (0 : ℝ) ≤ M Y k := t0.trans tM
          gcongr
        have s3 : (ONE * T y k - termN x k) * (2 * y ^ 3) ≤ e Y k * (2 * Y ^ 3) := by
          have a : (ONE : ℝ) * T y k - termN x k ≤ e Y k := by linarith [ih.1]
          have b : (0 : ℝ) ≤ ONE * T y k - termN x k := by linarith [ih.2]
          have : (0 : ℝ) ≤ 2 * y ^ 3 := by positivity
          gcongr
        nlinarith [s1, s2, s3]
      have : e Y (k + 1) = (2 * Y ^ 3 * e Y k + (2 * Y + 2) * M Y k) / (k + 1) + 1 := rfl
      rw [this]; push_cast
      have g := div_le_div_of_nonneg_right lose hk.le
      have p : (termN x k : ℝ) * (2 * cubeN x) / (ONE * (k + 1)) =
          termN x k * (2 * cubeN x) / ONE / (k + 1) := by field_simp
      rw [p] at f
      have q : ((ONE : ℝ) * (T y k * (2 * y ^ 3)) - termN x k * (2 * cubeN x) / ONE) / (k + 1) =
          ONE * (T y k * (2 * y ^ 3) / (k + 1)) - termN x k * (2 * cubeN x) / ONE / (k + 1) := by
        ring
      rw [q] at g
      linarith [f.1]
    · refine f.2.trans ?_
      rw [div_le_iff₀ (by positivity)]
      have : (ONE : ℝ) * (T y k * (2 * y ^ 3) / (k + 1)) * (ONE * (k + 1)) =
          (ONE * T y k) * (2 * (ONE * y ^ 3)) := by field_simp
      rw [this]
      have := c.2
      have : (0 : ℝ) ≤ cubeN x := by positivity
      have := ih.2
      gcongr

/-! ### The sum -/

noncomputable def S (y : ℝ) (k : ℕ) : ℝ := ∑ i ∈ range (k + 1), T y i * y / (3 * i + 1)

lemma sum_bounds {Y : ℚ} (x : ℕ) (h : real x ≤ Y) (k : ℕ) :
    (ONE : ℝ) * S (real x) k - E Y k ≤ sumN x k ∧ (sumN x k : ℝ) ≤ ONE * S (real x) k := by
  have h0 := one_pos
  have hx : (0 : ℝ) ≤ real x := by unfold real; positivity
  have hY : 0 ≤ Y := by exact_mod_cast hx.trans h
  have xe : (x : ℝ) = ONE * real x := by unfold real; field_simp
  induction k with
  | zero => simp [S, E, sumN, T, xe]
  | succ k ih =>
    have t := term_bounds x h (k + 1)
    have f := floor2 (termN x (k + 1) * x) (3 * (k + 1) + 1) (by omega)
    have st : sumN x (k + 1) =
        sumN x k + termN x (k + 1) * x / ONE / (3 * (k + 1) + 1) := rfl
    have sS : S (real x) (k + 1) =
        S (real x) k + T (real x) (k + 1) * real x / (3 * ((k : ℝ) + 1) + 1) := by
      unfold S; rw [sum_range_succ _ (k + 1)]; push_cast; rfl
    have hE : E Y (k + 1) = E Y k + e Y (k + 1) * Y / (3 * (k + 1) + 1) + 1 := rfl
    have hd : (0 : ℝ) < 3 * ((k : ℝ) + 1) + 1 := by positivity
    have p : ((termN x (k + 1) * x : ℕ) : ℝ) / (ONE * ((3 * (k + 1) + 1 : ℕ) : ℝ)) =
        termN x (k + 1) * real x / (3 * ((k : ℝ) + 1) + 1) := by
      unfold real; push_cast; field_simp
    rw [p] at f
    have ee : (0 : ℝ) ≤ e Y (k + 1) := by exact_mod_cast e_nonneg hY (k + 1)
    rw [st, sS, hE]
    push_cast at f ⊢
    have up : (termN x (k + 1) : ℝ) * real x / (3 * ((k : ℝ) + 1) + 1) ≤
        ONE * (T (real x) (k + 1) * real x / (3 * ((k : ℝ) + 1) + 1)) := by
      have := mul_le_mul_of_nonneg_right t.2 hx
      rw [← mul_div_assoc, ← mul_assoc]
      gcongr
    have low : (ONE : ℝ) * (T (real x) (k + 1) * real x / (3 * ((k : ℝ) + 1) + 1)) -
        e Y (k + 1) * Y / (3 * ((k : ℝ) + 1) + 1) ≤
        termN x (k + 1) * real x / (3 * ((k : ℝ) + 1) + 1) := by
      have a := mul_le_mul_of_nonneg_right t.1 hx
      have b : (e Y (k + 1) : ℝ) * real x ≤ e Y (k + 1) * Y := by gcongr
      rw [← mul_div_assoc, ← mul_assoc, ← sub_div]
      apply div_le_div_of_nonneg_right _ hd.le
      nlinarith
    constructor
    · linarith [ih.1, f.1]
    · linarith [ih.2, f.2]

/-- A round that adds nothing is followed only by such rounds. -/
lemma stays_done (x k j : ℕ) (hk : termN x k = 0) (h : k ≤ j) :
    termN x j = 0 ∧ sumN x j = sumN x k := by
  induction j, h using Nat.le_induction with
  | base => exact ⟨hk, rfl⟩
  | succ j _ ih =>
    have : termN x (j + 1) = 0 := by simp [termN, ih.1]
    exact ⟨this, by simp [sumN, this, ih.2]⟩

/-- What the series still has after round 48. -/
lemma tail {Y : ℚ} {y : ℝ} (hy : 0 ≤ y) (h : y ≤ Y) (h2 : 2 * Y ^ 3 ≤ 27 / 4) (h1 : Y ≤ 3 / 2) :
    G y ≤ S y 48 + 2 * M Y 48 := by
  have hY : 0 ≤ Y := by exact_mod_cast hy.trans h
  have hs := series y hy
  have sp := (hasSum_nat_add_iff' 49).mpr hs
  have half : ∀ j, M Y (j + 49) ≤ M Y 48 * (1 / 2) ^ (j + 1) := by
    intro j
    induction j with
    | zero =>
      have := M_nonneg hY 48
      show M Y 48 * (2 * Y ^ 3) / ((48 : ℕ) + 1) ≤ _
      rw [div_le_iff₀ (by positivity)]; push_cast; nlinarith
    | succ j ih =>
      have m0 := M_nonneg hY (j + 49)
      show M Y (j + 49) * (2 * Y ^ 3) / ((j + 49 : ℕ) + 1) ≤ _
      have : M Y (j + 49) * (2 * Y ^ 3) / ((j + 49 : ℕ) + 1) ≤ M Y (j + 49) * (1 / 2) := by
        rw [div_le_iff₀ (by positivity)]; push_cast
        have : (0 : ℚ) ≤ j := by positivity
        nlinarith [mul_nonneg m0 this]
      calc _ ≤ _ := this
        _ ≤ M Y 48 * (1 / 2) ^ (j + 1) * (1 / 2) := by gcongr
        _ = _ := by ring
  have g : HasSum (fun j : ℕ => (M Y 48 : ℝ) * (1 / 2) ^ j) (M Y 48 * 2) := by
    have := (hasSum_geometric_of_lt_one (r := (1 / 2 : ℝ)) (by norm_num) (by norm_num)).mul_left
      (M Y 48 : ℝ)
    norm_num at this ⊢
    exact this
  have le := hasSum_le (fun j => ?_) sp g
  · unfold S; linarith
  · have t := T_le_M hy h (j + 49)
    have t0 := T_nonneg hy (j + 49)
    have m : (M Y (j + 49) : ℝ) ≤ M Y 48 * (1 / 2) ^ (j + 1) := by
      have := (Rat.cast_le (K := ℝ)).mpr (half j)
      push_cast at this
      exact this
    have hYr : (Y : ℝ) ≤ 3 / 2 := by
      have := (Rat.cast_le (K := ℝ)).mpr h1
      push_cast at this
      exact this
    have : T y (j + 49) * y / (3 * ((j + 49 : ℕ) : ℝ) + 1) ≤ T y (j + 49) := by
      rw [div_le_iff₀ (by positivity)]; push_cast
      have : (0 : ℝ) ≤ j := by positivity
      nlinarith [mul_nonneg t0 this]
    calc _ ≤ _ := this
      _ ≤ (M Y 48 : ℝ) * (1 / 2) ^ (j + 1) := t.trans m
      _ ≤ _ := by
        have : (0 : ℝ) ≤ M Y 48 := by exact_mod_cast M_nonneg hY 48
        rw [pow_succ]; nlinarith [mul_nonneg this (pow_nonneg (by norm_num : (0:ℝ) ≤ 1/2) j)]

/-- **The program's `integral` is never above the real one, and at most `B` steps of
2^-56 below it.** -/
theorem integral_error {Y B : ℚ} (h2 : 2 * Y ^ 3 ≤ 27 / 4) (h1 : Y ≤ 3 / 2)
    (hM : 2 ^ 57 * M Y 48 < 1) (hB : E Y 48 + 2 ^ 57 * M Y 48 ≤ B)
    (x s : ℕ) (hs : IsIntegral x s) (h : real x ≤ Y) :
    (ONE : ℝ) * G (real x) - B ≤ s ∧ (s : ℝ) ≤ ONE * G (real x) := by
  have h0 := one_pos
  have hx : (0 : ℝ) ≤ real x := by unfold real; positivity
  have hO : (ONE : ℝ) = 2 ^ 56 := by norm_num [ONE]
  have done : termN x 48 = 0 := by
    have a := (term_bounds x h 48).2
    have b := T_le_M hx h 48
    have c : (2 : ℝ) ^ 57 * M Y 48 < 1 := by exact_mod_cast hM
    have : (termN x 48 : ℝ) < 1 := by
      have := T_nonneg hx 48
      rw [hO] at a; nlinarith
    have : termN x 48 < 1 := by exact_mod_cast this
    omega
  obtain ⟨k, hk, rfl⟩ := hs
  have same : sumN x k = sumN x 48 := by
    rcases le_total k 48 with l | l
    · exact (stays_done x k 48 hk l).2.symm
    · exact (stays_done x 48 k done l).2
  rw [same]
  have sb := sum_bounds x h 48
  constructor
  · have t := tail hx h h2 h1
    have hB' : (E Y 48 : ℝ) + 2 ^ 57 * M Y 48 ≤ B := by exact_mod_cast hB
    have t := mul_le_mul_of_nonneg_left t h0.le
    have low := sb.1
    clear sb same done
    generalize (E Y 48 : ℝ) = p at *
    generalize (M Y 48 : ℝ) = q at *
    generalize S (real x) 48 = u at *
    generalize (sumN x 48 : ℝ) = v at *
    have : (ONE : ℝ) * (u + 2 * q) = ONE * u + 2 ^ 57 * q := by rw [hO]; ring
    linarith
  · refine sb.2.trans (mul_le_mul_of_nonneg_left ?_ h0.le)
    exact sum_le_hasSum _ (fun i _ => by have := T_nonneg hx i; positivity) (series _ hx)

/-! ### The price -/

lemma exp_intervalIntegrable (a b : ℝ) :
    IntervalIntegrable (fun t => exp (2 * t ^ 3)) volume a b := by
  apply Continuous.intervalIntegrable; fun_prop

/-- The integral grows by at most `R` for each step, up to `Y`. -/
lemma G_step {Y R u v : ℝ} (hR : exp (2 * Y ^ 3) ≤ R) (hu : 0 ≤ u) (huv : u ≤ v) (hv : v ≤ Y) :
    0 ≤ G v - G u ∧ G v - G u ≤ R * (v - u) := by
  have e : G v - G u = ∫ t in u..v, exp (2 * t ^ 3) := by
    unfold G
    rw [intervalIntegral.integral_interval_sub_left] <;> exact exp_intervalIntegrable _ _
  rw [e]
  refine ⟨intervalIntegral.integral_nonneg huv fun t _ => (exp_pos _).le, ?_⟩
  have := intervalIntegral.integral_mono_on huv (exp_intervalIntegrable u v)
    (intervalIntegrable_const (c := R)) (fun t ht => ?_)
  · simpa [mul_comm] using this
  · refine le_trans (exp_le_exp.mpr ?_) hR
    have := pow_le_pow_left₀ (hu.trans ht.1) (ht.2.trans hv) 3
    linarith

/-- TINY for the RAM from `S` to `S + r`, exactly. -/
noncomputable def exact (S r T : ℕ) : ℝ :=
  1000000 * ∫ s in (S : ℝ)..(S + r), exp (2 * (s / T) ^ 3)

/-- **The price of a mint against the exact integral.** `a` and `b` are what the program's
`integral` gives for its two ends, and the price is `ceil(10^6 T (b - a) / 2^56)`. -/
theorem cost_error {Y B R : ℚ} (h2 : 2 * Y ^ 3 ≤ 27 / 4) (h1 : Y ≤ 3 / 2)
    (hM : 2 ^ 57 * M Y 48 < 1) (hB : E Y 48 + 2 ^ 57 * M Y 48 ≤ B)
    (hR : exp (2 * (Y : ℝ) ^ 3) ≤ R)
    (S r T a b tiny : ℕ) (hT : 0 < T)
    (ha : IsIntegral (S * ONE / T) a) (hb : IsIntegral (((S + r) * ONE + T - 1) / T) b)
    (hY : real (((S + r) * ONE + T - 1) / T) ≤ Y) (hab : a ≤ b)
    (ht : tiny = (1000000 * T * (b - a) + ONE - 1) / ONE) :
    exact S r T - 1000000 * T / 2 ^ 56 * B ≤ tiny ∧
      (tiny : ℝ) ≤ exact S r T + 1 + 1000000 * T / 2 ^ 56 * (B + 2 * R) := by
  have h0 := one_pos
  have hO : (ONE : ℝ) = 2 ^ 56 := by norm_num [ONE]
  have oneN : 0 < ONE := by norm_num [ONE]
  have hTr : (0 : ℝ) < T := by exact_mod_cast hT
  set lo := S * ONE / T with hlo
  set hi := ((S + r) * ONE + T - 1) / T with hhi
  -- the ends, against the real ones
  have lo1 : real lo ≤ S / T := by
    unfold real; rw [div_le_div_iff₀ h0 hTr]
    exact_mod_cast Nat.div_mul_le_self (S * ONE) T
  have lo2 : (S : ℝ) / T - 1 / ONE ≤ real lo := by
    have : S * ONE < (lo + 1) * T := by
      have := Nat.lt_div_mul_add (a := S * ONE) hT
      rw [hlo, add_mul, one_mul]; exact this
    have t : (S : ℝ) * ONE < (lo + 1) * T := by exact_mod_cast this
    unfold real; rw [sub_le_iff_le_add, ← add_div, div_le_div_iff₀ hTr h0]; linarith
  have hi1 : ((S : ℝ) + r) / T ≤ real hi := by
    have : (S + r) * ONE ≤ hi * T := by
      have := Nat.lt_div_mul_add (a := (S + r) * ONE + T - 1) hT
      rw [hhi]; omega
    unfold real; rw [div_le_div_iff₀ hTr h0]; exact_mod_cast this
  have hi2 : real hi ≤ ((S : ℝ) + r) / T + 1 / ONE := by
    have : hi * T ≤ (S + r) * ONE + T := by
      have := Nat.div_mul_le_self ((S + r) * ONE + T - 1) T
      rw [hhi]; omega
    have t : (hi : ℝ) * T ≤ (S + r) * ONE + T := by exact_mod_cast this
    unfold real
    rw [div_add_div _ _ hTr.ne' h0.ne', div_le_div_iff₀ h0 (by positivity)]
    nlinarith
  have l0 : (0 : ℝ) ≤ real lo := by unfold real; positivity
  have mid : (S : ℝ) / T ≤ (S + r) / T := by
    have : (0 : ℝ) ≤ r := by positivity
    gcongr; linarith
  have s0 : (0 : ℝ) ≤ S / T := by positivity
  have ea := integral_error h2 h1 hM hB lo a ha ((lo1.trans mid).trans (hi1.trans hY))
  have eb := integral_error h2 h1 hM hB hi b hb hY
  have g1 := G_step hR l0 lo1 ((mid.trans hi1).trans hY)
  have g2 := G_step hR (s0.trans mid) hi1 hY
  have R0 : (0 : ℝ) ≤ R := (exp_pos _).le.trans hR
  have ex : exact S r T = 1000000 * T * (G ((S + r) / T) - G (S / T)) := by
    unfold exact G
    rw [intervalIntegral.integral_comp_div (fun t => exp (2 * t ^ 3)) hTr.ne',
      intervalIntegral.integral_interval_sub_left (exp_intervalIntegrable _ _)
        (exp_intervalIntegrable _ _), smul_eq_mul]
    ring
  -- the difference of the two sums, in units of 2^-56
  have low : (ONE : ℝ) * (G ((S + r) / T) - G (S / T)) - B ≤ b - a := by
    nlinarith [ea.2, eb.1, mul_nonneg h0.le g1.1, mul_nonneg h0.le g2.1]
  have high : (b : ℝ) - a ≤ ONE * (G ((S + r) / T) - G (S / T)) + (B + 2 * R) := by
    have p1 : (ONE : ℝ) * (G (S / T) - G (real lo)) ≤ R := by
      have : G (S / T) - G (real lo) ≤ R * (1 / ONE) :=
        g1.2.trans (mul_le_mul_of_nonneg_left (by linarith) R0)
      calc _ ≤ (ONE : ℝ) * (R * (1 / ONE)) := mul_le_mul_of_nonneg_left this h0.le
        _ = _ := by field_simp
    have p2 : (ONE : ℝ) * (G (real hi) - G ((S + r) / T)) ≤ R := by
      have : G (real hi) - G ((S + r) / T) ≤ R * (1 / ONE) :=
        g2.2.trans (mul_le_mul_of_nonneg_left (by linarith) R0)
      calc _ ≤ (ONE : ℝ) * (R * (1 / ONE)) := mul_le_mul_of_nonneg_left this h0.le
        _ = _ := by field_simp
    nlinarith [ea.1, eb.2]
  -- the price rounds up once
  have k0 : (0 : ℝ) < 1000000 * T := by positivity
  have c1 : (1000000 * T : ℝ) * (b - a) / ONE ≤ tiny := by
    have : 1000000 * T * (b - a) ≤ tiny * ONE := by
      have := Nat.lt_div_mul_add (a := 1000000 * T * (b - a) + ONE - 1) oneN
      rw [ht]; omega
    rw [div_le_iff₀ h0]
    have := (Nat.cast_le (α := ℝ)).mpr this
    push_cast [Nat.cast_sub hab] at this
    linarith
  have c2 : (tiny : ℝ) ≤ (1000000 * T : ℝ) * (b - a) / ONE + 1 := by
    have : tiny * ONE ≤ 1000000 * T * (b - a) + ONE := by
      have := Nat.div_mul_le_self (1000000 * T * (b - a) + ONE - 1) ONE
      rw [ht]; omega
    have := (Nat.cast_le (α := ℝ)).mpr this
    push_cast [Nat.cast_sub hab] at this
    rw [div_add_one h0.ne', le_div_iff₀ h0]
    linarith
  rw [ex, ← hO]
  constructor
  · refine le_trans ?_ c1
    have := mul_le_mul_of_nonneg_left low k0.le
    rw [le_div_iff₀ h0]
    have q : (1000000 * T * (G ((S + r) / T) - G (S / T)) - 1000000 * T / ONE * B) * ONE =
        1000000 * T * (ONE * (G ((S + r) / T) - G (S / T)) - B) := by field_simp
    rw [q]; exact this
  · refine c2.trans ?_
    have := mul_le_mul_of_nonneg_left high k0.le
    have q : (1000000 * T * (G ((S + r) / T) - G (S / T)) + 1 +
        1000000 * T / ONE * (B + 2 * R) : ℝ) =
        1000000 * T * (ONE * (G ((S + r) / T) - G (S / T)) + (B + 2 * R)) / ONE + 1 := by
      field_simp; ring
    rw [q]; gcongr

/-! ### In numbers -/

lemma exp_2 : exp (2 * ((1 : ℚ) : ℝ) ^ 3) ≤ ((739 / 100 : ℚ) : ℝ) := by
  have : (2 * ((1 : ℚ) : ℝ) ^ 3) = 1 + 1 := by norm_num
  rw [this, exp_add]
  have := exp_one_lt_d9
  have := exp_pos 1
  push_cast; nlinarith

lemma exp_675 : exp (2 * ((3 / 2 : ℚ) : ℝ) ^ 3) ≤ ((855 : ℚ) : ℝ) := by
  have e : (2 * ((3 / 2 : ℚ) : ℝ) ^ 3) = 27 / 4 := by norm_num
  rw [e]
  have p : exp (27 / 4) ^ 4 = exp 1 ^ 27 := by rw [← exp_natCast_mul, ← exp_natCast_mul]; norm_num
  have q : exp 1 ^ 27 ≤ (855 : ℝ) ^ 4 :=
    (pow_le_pow_left₀ (exp_pos 1).le exp_one_lt_d9.le 27).trans (by norm_num)
  have := pow_le_pow_iff_left₀ (exp_pos (27 / 4 : ℝ)).le (by norm_num : (0 : ℝ) ≤ 855)
    (by norm_num : (4 : ℕ) ≠ 0)
  push_cast
  exact this.mp (p ▸ q)

/-- Up to 150% of the target: at most 365 steps too low, and 2075 and a unit too high. A
step is `10^6 T / 2^56` TINY base units. -/
theorem up_to_the_end (S r T a b tiny : ℕ) (hT : 0 < T) (end_ : 2 * (S + r) ≤ 3 * T)
    (ha : IsIntegral (S * ONE / T) a) (hb : IsIntegral (((S + r) * ONE + T - 1) / T) b)
    (hab : a ≤ b) (ht : tiny = (1000000 * T * (b - a) + ONE - 1) / ONE) :
    exact S r T - 1000000 * T / 2 ^ 56 * 365 ≤ tiny ∧
      (tiny : ℝ) ≤ exact S r T + 1 + 1000000 * T / 2 ^ 56 * 2075 := by
  have := cost_error (Y := 3 / 2) (B := 365) (R := 855) (by norm_num) (by norm_num)
    (by decide +kernel) (by decide +kernel) exp_675 S r T a b tiny hT ha hb ?_ hab ht
  · norm_num at this ⊢; exact this
  · have : ((S + r) * ONE + T - 1) / T ≤ 3 * 2 ^ 55 := by
      rw [← Nat.lt_succ_iff, Nat.div_lt_iff_lt_mul hT]
      have : ONE = 2 ^ 56 := rfl
      rw [this]; omega
    unfold real; rw [div_le_iff₀ one_pos]
    have := (Nat.cast_le (α := ℝ)).mpr this
    norm_num [ONE] at this ⊢; linarith

/-- Up to the target: at most 54 steps too low, and 69 and a unit too high. -/
theorem up_to_the_target (S r T a b tiny : ℕ) (hT : 0 < T) (end_ : S + r ≤ T)
    (ha : IsIntegral (S * ONE / T) a) (hb : IsIntegral (((S + r) * ONE + T - 1) / T) b)
    (hab : a ≤ b) (ht : tiny = (1000000 * T * (b - a) + ONE - 1) / ONE) :
    exact S r T - 1000000 * T / 2 ^ 56 * 54 ≤ tiny ∧
      (tiny : ℝ) ≤ exact S r T + 1 + 1000000 * T / 2 ^ 56 * 69 := by
  have := cost_error (Y := 1) (B := 54) (R := 739 / 100) (by norm_num) (by norm_num)
    (by decide +kernel) (by decide +kernel) exp_2 S r T a b tiny hT ha hb ?_ hab ht
  · refine ⟨by simpa using this.1, this.2.trans ?_⟩
    have : (0 : ℝ) ≤ 1000000 * T / 2 ^ 56 := by positivity
    push_cast; nlinarith
  · have : ((S + r) * ONE + T - 1) / T ≤ ONE := by
      rw [← Nat.lt_succ_iff, Nat.div_lt_iff_lt_mul hT]
      have : ONE = 2 ^ 56 := rfl
      rw [this]; omega
    unfold real; rw [div_le_iff₀ one_pos]
    have := (Nat.cast_le (α := ℝ)).mpr this
    simpa using this

#print axioms up_to_the_end
#print axioms up_to_the_target

end Curve
