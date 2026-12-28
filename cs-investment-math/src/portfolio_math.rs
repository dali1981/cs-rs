//! Covariance shrinkage, downside tail correlation, and constrained portfolio allocators.

use crate::InvestmentMathError;

/// Output of Ledoit-Wolf constant-correlation shrinkage covariance estimation.
#[derive(Debug, Clone, PartialEq)]
pub struct ShrinkageCovResult {
    pub sample_covariance: Vec<Vec<f64>>,
    pub shrunk_covariance: Vec<Vec<f64>>,
    pub shrinkage_intensity: f64,
    pub correlation: Vec<Vec<f64>>,
}

fn validate_returns_matrix(
    returns_matrix: &[Vec<f64>],
) -> Result<(usize, usize), InvestmentMathError> {
    let t = returns_matrix.len();
    if t < 2 {
        return Err(InvestmentMathError::InvalidInput(format!(
            "returns_matrix requires >= 2 observations, got {t}"
        )));
    }
    let m = returns_matrix[0].len();
    if m == 0 {
        return Err(InvestmentMathError::InvalidInput(
            "returns_matrix must have >= 1 column".to_string(),
        ));
    }
    for (r_idx, row) in returns_matrix.iter().enumerate() {
        if row.len() != m {
            return Err(InvestmentMathError::DimensionMismatch(format!(
                "returns_matrix row {r_idx} has length {}, expected {m}",
                row.len()
            )));
        }
        if let Some((c_idx, val)) = row.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(InvestmentMathError::NonFinite(format!(
                "returns_matrix[{r_idx}][{c_idx}] is non-finite ({val})"
            )));
        }
    }
    Ok((t, m))
}

/// Check positive semi-definiteness via symmetric pivoted `L D L^T` Cholesky decomposition.
/// Allows rank-deficient PSD matrices (pivots `>= -1e-12 * max_diag`) while rejecting strictly negative eigenvalues.
fn validate_psd(cov: &[Vec<f64>]) -> Result<(), InvestmentMathError> {
    let m = cov.len();
    let max_diag = (0..m).map(|i| cov[i][i]).fold(0.0_f64, f64::max);
    let tol = 1e-12 * max_diag.max(1e-18);
    let mut a = cov.to_vec();
    let mut remaining: Vec<usize> = (0..m).collect();

    for step in 0..m {
        // Complete pivoting on the diagonal of the remaining Schur complement
        let (best_pos, &piv_idx) = remaining[step..]
            .iter()
            .enumerate()
            .max_by(|(_, &i), (_, &j)| a[i][i].total_cmp(&a[j][j]))
            .ok_or_else(|| {
                InvestmentMathError::NumericalFailure(
                    "empty Schur complement during PSD check".to_string(),
                )
            })?;
        let piv = a[piv_idx][piv_idx];
        if piv < -tol {
            return Err(InvestmentMathError::NotPositiveSemiDefinite(format!(
                "(negative pivot {piv:.3e})"
            )));
        }
        // Reject off-diagonal residual when the largest remaining diagonal is zero
        if piv <= tol {
            for &i in &remaining[step..] {
                for &j in &remaining[step..] {
                    if a[i][j].abs() > tol {
                        return Err(InvestmentMathError::NotPositiveSemiDefinite(format!(
                            "(residual {i},{j} = {:.3e})",
                            a[i][j]
                        )));
                    }
                }
            }
            return Ok(());
        }
        remaining.swap(step, step + best_pos);
        let k = remaining[step];
        let rest: Vec<usize> = remaining[(step + 1)..].to_vec();
        for &i in &rest {
            let lik = a[i][k] / piv;
            for &j in &rest {
                a[i][j] -= lik * a[j][k];
            }
        }
    }
    Ok(())
}

fn validate_cov_matrix(cov: &[Vec<f64>]) -> Result<usize, InvestmentMathError> {
    let m = cov.len();
    if m == 0 {
        return Err(InvestmentMathError::InvalidInput(
            "covariance matrix must be non-empty".to_string(),
        ));
    }
    for (i, row) in cov.iter().enumerate() {
        if row.len() != m {
            return Err(InvestmentMathError::DimensionMismatch(format!(
                "covariance row {i} has length {}, expected {m}",
                row.len()
            )));
        }
        for (j, &val) in row.iter().enumerate() {
            if !val.is_finite() {
                return Err(InvestmentMathError::NonFinite(format!(
                    "covariance[{i}][{j}] is non-finite ({val})"
                )));
            }
            if (val - cov[j][i]).abs() > 1e-9 * (1.0 + val.abs().max(cov[j][i].abs())) {
                return Err(InvestmentMathError::InvalidInput(format!(
                    "covariance matrix is asymmetric at ({i},{j}): {val} vs {}",
                    cov[j][i]
                )));
            }
        }
        if cov[i][i] < 0.0 {
            return Err(InvestmentMathError::InvalidInput(format!(
                "covariance diagonal [{i}][{i}] must be >= 0, got {}",
                cov[i][i]
            )));
        }
    }
    validate_psd(cov)?;
    Ok(m)
}

fn validate_max_weight(max_weight: Option<f64>) -> Result<f64, InvestmentMathError> {
    let w_max = max_weight.unwrap_or(1.0);
    if !w_max.is_finite() || !(0.0 < w_max && w_max <= 1.0) {
        return Err(InvestmentMathError::InvalidInput(format!(
            "max_weight must be finite in (0, 1], got {w_max}"
        )));
    }
    Ok(w_max)
}

fn column_means(returns_matrix: &[Vec<f64>], m: usize) -> Vec<f64> {
    let t = returns_matrix.len() as f64;
    let mut means = vec![0.0; m];
    for row in returns_matrix {
        for (j, &v) in row.iter().enumerate() {
            means[j] += v;
        }
    }
    for mu in &mut means {
        *mu /= t;
    }
    means
}

/// Ledoit-Wolf (2004) constant-correlation shrinkage covariance estimator.
///
/// `returns_matrix` is `T` observations × `M` assets. Rejects zero-variance columns explicitly.
pub fn ledoit_wolf_constant_corr(
    returns_matrix: &[Vec<f64>],
) -> Result<ShrinkageCovResult, InvestmentMathError> {
    let (t, m) = validate_returns_matrix(returns_matrix)?;
    let tf = t as f64;
    let means = column_means(returns_matrix, m);

    let mut y = vec![vec![0.0; m]; t];
    for (r_idx, row) in returns_matrix.iter().enumerate() {
        for j in 0..m {
            y[r_idx][j] = row[j] - means[j];
        }
    }

    let mut s_mle = vec![vec![0.0; m]; m];
    for row in &y {
        for i in 0..m {
            for j in i..m {
                s_mle[i][j] += row[i] * row[j];
            }
        }
    }
    let mut sample_cov = vec![vec![0.0; m]; m];
    for i in 0..m {
        for j in i..m {
            let val_mle = s_mle[i][j] / tf;
            let val_unbiased = s_mle[i][j] / (tf - 1.0);
            s_mle[i][j] = val_mle;
            s_mle[j][i] = val_mle;
            sample_cov[i][j] = val_unbiased;
            sample_cov[j][i] = val_unbiased;
        }
    }

    for (i, row) in s_mle.iter().enumerate() {
        if row[i] <= 1e-18 {
            return Err(InvestmentMathError::InvalidInput(format!(
                "asset {i} has zero variance ({})",
                row[i]
            )));
        }
    }

    let stds_mle: Vec<f64> = (0..m).map(|i| s_mle[i][i].sqrt()).collect();
    let mut correlation = vec![vec![0.0; m]; m];
    let mut corr_sum = 0.0;
    let mut pair_count = 0usize;
    for i in 0..m {
        correlation[i][i] = 1.0;
        for j in (i + 1)..m {
            let c = (s_mle[i][j] / (stds_mle[i] * stds_mle[j])).clamp(-1.0, 1.0);
            correlation[i][j] = c;
            correlation[j][i] = c;
            corr_sum += c;
            pair_count += 1;
        }
    }

    if m == 1 {
        return Ok(ShrinkageCovResult {
            shrunk_covariance: sample_cov.clone(),
            sample_covariance: sample_cov,
            shrinkage_intensity: 0.0,
            correlation,
        });
    }

    let r_bar = corr_sum / pair_count as f64;
    let mut target_f = vec![vec![0.0; m]; m];
    for i in 0..m {
        target_f[i][i] = s_mle[i][i];
        for j in (i + 1)..m {
            let f_ij = r_bar * stds_mle[i] * stds_mle[j];
            target_f[i][j] = f_ij;
            target_f[j][i] = f_ij;
        }
    }

    let mut pi_hat = 0.0;
    let mut pi_diag = vec![0.0; m];
    for i in 0..m {
        for j in 0..m {
            let mut sum_sq = 0.0;
            for row in &y {
                let d = row[i] * row[j] - s_mle[i][j];
                sum_sq += d * d;
            }
            let pi_ij = sum_sq / tf;
            pi_hat += pi_ij;
            if i == j {
                pi_diag[i] = pi_ij;
            }
        }
    }

    let mut rho_hat: f64 = pi_diag.iter().sum();
    for i in 0..m {
        for j in 0..m {
            if i == j {
                continue;
            }
            let mut t_ii = 0.0;
            let mut t_jj = 0.0;
            for row in &y {
                let d_ij = row[i] * row[j] - s_mle[i][j];
                t_ii += (row[i] * row[i] - s_mle[i][i]) * d_ij;
                t_jj += (row[j] * row[j] - s_mle[j][j]) * d_ij;
            }
            t_ii /= tf;
            t_jj /= tf;
            rho_hat += 0.5
                * r_bar
                * ((stds_mle[j] / stds_mle[i]) * t_ii + (stds_mle[i] / stds_mle[j]) * t_jj);
        }
    }

    let mut gamma_hat = 0.0;
    for i in 0..m {
        for j in 0..m {
            let diff = target_f[i][j] - s_mle[i][j];
            gamma_hat += diff * diff;
        }
    }

    let lambda = if gamma_hat <= 1e-24 || !gamma_hat.is_finite() {
        0.0
    } else {
        let kappa = (pi_hat - rho_hat) / gamma_hat;
        (kappa / tf).clamp(0.0, 1.0)
    };

    let scale = tf / (tf - 1.0);
    let mut shrunk_cov = vec![vec![0.0; m]; m];
    for i in 0..m {
        for j in i..m {
            let f_unbiased = target_f[i][j] * scale;
            let val = (1.0 - lambda) * sample_cov[i][j] + lambda * f_unbiased;
            shrunk_cov[i][j] = val;
            shrunk_cov[j][i] = val;
        }
    }

    Ok(ShrinkageCovResult {
        sample_covariance: sample_cov,
        shrunk_covariance: shrunk_cov,
        shrinkage_intensity: lambda,
        correlation,
    })
}

/// Pairwise correlation matrix conditioned on days when the equal-weight portfolio return `< 0`.
///
/// Returns `None` for entries when fewer than 2 downside days exist or either column has zero variance.
pub fn downside_correlation_matrix(
    returns_matrix: &[Vec<f64>],
) -> Result<Vec<Vec<Option<f64>>>, InvestmentMathError> {
    let (_, m) = validate_returns_matrix(returns_matrix)?;
    let downside_rows: Vec<&Vec<f64>> = returns_matrix
        .iter()
        .filter(|row| row.iter().sum::<f64>() / (m as f64) < 0.0)
        .collect();

    if downside_rows.len() < 2 {
        return Ok(vec![vec![None; m]; m]);
    }

    let n = downside_rows.len() as f64;
    let mut means = vec![0.0; m];
    for row in &downside_rows {
        for j in 0..m {
            means[j] += row[j];
        }
    }
    for mu in &mut means {
        *mu /= n;
    }

    let mut vars = vec![0.0; m];
    for row in &downside_rows {
        for j in 0..m {
            vars[j] += (row[j] - means[j]).powi(2);
        }
    }

    let mut result = vec![vec![None; m]; m];
    for i in 0..m {
        if vars[i] <= 1e-18 {
            continue;
        }
        result[i][i] = Some(1.0);
        for j in (i + 1)..m {
            if vars[j] <= 1e-18 {
                continue;
            }
            let cov: f64 = downside_rows
                .iter()
                .map(|row| (row[i] - means[i]) * (row[j] - means[j]))
                .sum();
            let corr = (cov / (vars[i].sqrt() * vars[j].sqrt())).clamp(-1.0, 1.0);
            result[i][j] = Some(corr);
            result[j][i] = Some(corr);
        }
    }
    Ok(result)
}

/// Equal-weight allocation capped at `max_weight` per sleeve (remainder held in cash).
pub fn equal_weight(n: usize, max_weight: Option<f64>) -> Result<Vec<f64>, InvestmentMathError> {
    if n == 0 {
        return Err(InvestmentMathError::InvalidInput(
            "number of assets must be >= 1".to_string(),
        ));
    }
    let w_max = validate_max_weight(max_weight)?;
    let w = (1.0 / n as f64).min(w_max);
    Ok(vec![w; n])
}

/// Exact water-filling redistribution of positive base scores onto `{0 <= w_i <= w_max, sum(w) = min(1, n*w_max)}`.
fn cap_proportional(scores: &[f64], w_max: f64) -> Vec<f64> {
    let n = scores.len();
    let target_sum = (n as f64 * w_max).min(1.0);
    let mut weights = vec![0.0; n];
    let mut active: Vec<usize> = (0..n).collect();
    let mut remaining = target_sum;

    while !active.is_empty() && remaining > 0.0 {
        let score_sum: f64 = active.iter().map(|&i| scores[i]).sum();
        if score_sum <= 0.0 {
            break;
        }
        let mut newly_capped = Vec::new();
        for &i in &active {
            let trial = remaining * (scores[i] / score_sum);
            if trial >= w_max - 1e-15 {
                newly_capped.push(i);
            }
        }
        if newly_capped.is_empty() {
            for &i in &active {
                weights[i] = remaining * (scores[i] / score_sum);
            }
            break;
        }
        for &i in &newly_capped {
            weights[i] = w_max;
            remaining -= w_max;
        }
        active.retain(|i| !newly_capped.contains(i));
    }
    weights
}

/// Inverse-volatility allocation capped at `max_weight` per sleeve.
pub fn inverse_volatility(
    cov: &[Vec<f64>],
    max_weight: Option<f64>,
) -> Result<Vec<f64>, InvestmentMathError> {
    let m = validate_cov_matrix(cov)?;
    let w_max = validate_max_weight(max_weight)?;
    let mut inv_vol = Vec::with_capacity(m);
    for (i, row) in cov.iter().enumerate() {
        if row[i] <= 1e-18 {
            return Err(InvestmentMathError::InvalidInput(format!(
                "covariance diagonal [{i}][{i}] must be > 0 for IVP"
            )));
        }
        inv_vol.push(1.0 / row[i].sqrt());
    }
    Ok(cap_proportional(&inv_vol, w_max))
}

fn mat_vec(a: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    a.iter()
        .map(|row| row.iter().zip(x.iter()).map(|(aij, xj)| aij * xj).sum())
        .collect()
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(ai, bi)| ai * bi).sum()
}

/// Solve linear system `A x = b` via Gaussian elimination with partial pivoting and scale-relative tolerance.
fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, InvestmentMathError> {
    let n = b.len();
    let max_abs = a
        .iter()
        .flat_map(|row| row.iter())
        .map(|v| v.abs())
        .fold(0.0_f64, f64::max);
    let pivot_tol = 1e-12 * max_abs.max(1e-18);

    let mut aug = vec![vec![0.0; n + 1]; n];
    for i in 0..n {
        aug[i][..n].copy_from_slice(&a[i]);
        aug[i][n] = b[i];
    }

    for col in 0..n {
        let mut pivot_row = col;
        let mut pivot_abs = aug[col][col].abs();
        for (r, row) in aug.iter().enumerate().skip(col + 1) {
            if row[col].abs() > pivot_abs {
                pivot_abs = row[col].abs();
                pivot_row = r;
            }
        }
        if pivot_abs <= pivot_tol || !pivot_abs.is_finite() {
            return Err(InvestmentMathError::SingularMatrix(
                "matrix is singular or numerically ill-conditioned".to_string(),
            ));
        }
        if pivot_row != col {
            aug.swap(col, pivot_row);
        }
        let diag = aug[col][col];
        for r in (col + 1)..n {
            let factor = aug[r][col] / diag;
            let pivot_copy = aug[col][col..=n].to_vec();
            for (c, &p_val) in pivot_copy.iter().enumerate() {
                aug[r][col + c] -= factor * p_val;
            }
        }
    }

    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut sum = aug[i][n];
        for j in (i + 1)..n {
            sum -= aug[i][j] * x[j];
        }
        x[i] = sum / aug[i][i];
        if !x[i].is_finite() {
            return Err(InvestmentMathError::NonFinite(
                "linear solver produced non-finite value".to_string(),
            ));
        }
    }
    Ok(x)
}

/// Risk contribution share `w_i * (Sigma w)_i / (w^T Sigma w)` for each asset.
pub fn risk_contributions(
    cov: &[Vec<f64>],
    weights: &[f64],
) -> Result<Vec<f64>, InvestmentMathError> {
    let m = validate_cov_matrix(cov)?;
    if weights.len() != m {
        return Err(InvestmentMathError::DimensionMismatch(format!(
            "weights length {} does not match covariance size {m}",
            weights.len()
        )));
    }
    let sigma_w = mat_vec(cov, weights);
    let total_var = dot(weights, &sigma_w);
    if !total_var.is_finite() || total_var <= 1e-24 {
        return Err(InvestmentMathError::NumericalFailure(
            "portfolio variance is zero or non-finite".to_string(),
        ));
    }
    Ok(weights
        .iter()
        .zip(sigma_w.iter())
        .map(|(w, sw)| (w * sw) / total_var)
        .collect())
}

/// Solve unconstrained Spinu (2013) ERC over `free` indices given fixed capped weights `w_fixed`.
///
/// Minimizes `0.5 * w_F^T Sigma_{FF} w_F + w_F^T (Sigma_{FC} w_C) - lambda * sum_{i in F} ln(w_i)`
/// subject to `sum_{i in F} w_i = target_sum` via damped KKT Newton on `(w_F, lambda)`.
fn solve_erc_subproblem(
    cov: &[Vec<f64>],
    free: &[usize],
    w_fixed: &[f64],
    target_sum: f64,
) -> Result<Vec<f64>, InvestmentMathError> {
    let k = free.len();
    if k == 0 {
        return Ok(Vec::new());
    }
    if k == 1 {
        return Ok(vec![target_sum]);
    }

    // Initialize w_F proportional to inverse vol summing to target_sum
    let mut w_f: Vec<f64> = free.iter().map(|&i| 1.0 / cov[i][i].sqrt()).collect();
    let w_sum: f64 = w_f.iter().sum();
    for wi in &mut w_f {
        *wi *= target_sum / w_sum;
    }

    // Precompute cross term h_i = sum_{j not in free} Sigma_{ij} w_fixed[j]
    let m = cov.len();
    let mut is_free = vec![false; m];
    for &i in free {
        is_free[i] = true;
    }
    let h: Vec<f64> = free
        .iter()
        .map(|&i| {
            (0..m)
                .filter(|&j| !is_free[j])
                .map(|j| cov[i][j] * w_fixed[j])
                .sum()
        })
        .collect();

    // Initialize lambda from average marginal risk contribution * w_i
    let init_sigma_w = |wf: &[f64]| -> Vec<f64> {
        (0..k)
            .map(|a| {
                let i = free[a];
                let ff: f64 = (0..k).map(|b| cov[i][free[b]] * wf[b]).sum();
                ff + h[a]
            })
            .collect()
    };
    let sw0 = init_sigma_w(&w_f);
    let mut lam = (0..k).map(|a| w_f[a] * sw0[a]).sum::<f64>() / k as f64;
    if lam <= 1e-18 || !lam.is_finite() {
        lam = 1e-6;
    }

    // Solve KKT system:
    //   r_a = (Sigma_FF w_F + h)_a - lam / w_F[a] = 0   (a = 0..k)
    //   r_k = sum(w_F) - target_sum = 0
    for _iter in 0..200 {
        let sw = init_sigma_w(&w_f);
        let mut rhs = vec![0.0; k + 1];
        let mut max_res = 0.0_f64;
        for a in 0..k {
            let res = sw[a] - lam / w_f[a];
            rhs[a] = -res;
            max_res = max_res.max(res.abs());
        }
        let sum_res = w_f.iter().sum::<f64>() - target_sum;
        rhs[k] = -sum_res;
        max_res = max_res.max(sum_res.abs());

        let scale = sw.iter().map(|v| v.abs()).fold(0.0_f64, f64::max).max(1.0);
        if max_res <= 1e-12 * scale {
            return Ok(w_f);
        }

        let mut jac = vec![vec![0.0; k + 1]; k + 1];
        for a in 0..k {
            let ia = free[a];
            for b in 0..k {
                jac[a][b] = cov[ia][free[b]];
            }
            jac[a][a] += lam / (w_f[a] * w_f[a]);
            jac[a][k] = -1.0 / w_f[a];
            jac[k][a] = 1.0;
        }

        let delta = solve_linear(&jac, &rhs)?;
        let res_norm_sq: f64 = rhs.iter().map(|v| v * v).sum();

        let mut alpha = 1.0_f64;
        for a in 0..k {
            if delta[a] < 0.0 {
                alpha = alpha.min(0.9 * (-w_f[a] / delta[a]));
            }
        }
        if delta[k] < 0.0 {
            alpha = alpha.min(0.9 * (-lam / delta[k]));
        }

        let mut accepted = false;
        while alpha > 1e-14 {
            let wf_try: Vec<f64> = (0..k).map(|a| w_f[a] + alpha * delta[a]).collect();
            let lam_try = lam + alpha * delta[k];
            if wf_try.iter().all(|&wi| wi > 0.0 && wi.is_finite())
                && lam_try > 0.0
                && lam_try.is_finite()
            {
                let sw_try = init_sigma_w(&wf_try);
                let mut r_sq = (wf_try.iter().sum::<f64>() - target_sum).powi(2);
                for a in 0..k {
                    r_sq += (sw_try[a] - lam_try / wf_try[a]).powi(2);
                }
                if r_sq < (1.0 - 1e-4 * alpha) * res_norm_sq || r_sq < 1e-26 {
                    w_f = wf_try;
                    lam = lam_try;
                    accepted = true;
                    break;
                }
            }
            alpha *= 0.5;
        }
        if !accepted {
            break;
        }
    }

    Err(InvestmentMathError::NumericalFailure(
        "constrained ERC Newton solver failed to converge".to_string(),
    ))
}

/// Exact Equal Risk Contribution (Risk Parity) via active-set Spinu (2013) damped Newton solver.
///
/// Guarantees:
/// - Unconstrained: `max_i |RC_i - 1/M| < 1e-8` (or explicit `Err`).
/// - Box-constrained (`max_weight` binding): capped assets sit at `max_weight` and free coordinates
///   equalize risk contributions strictly within `< 1e-8` (or explicit `Err`).
pub fn equal_risk_contribution(
    cov: &[Vec<f64>],
    max_weight: Option<f64>,
) -> Result<Vec<f64>, InvestmentMathError> {
    let m = validate_cov_matrix(cov)?;
    let w_max = validate_max_weight(max_weight)?;
    for (i, row) in cov.iter().enumerate() {
        if row[i] <= 1e-18 {
            return Err(InvestmentMathError::InvalidInput(format!(
                "covariance diagonal [{i}][{i}] must be > 0 for ERC"
            )));
        }
    }
    if m == 1 || (m as f64) * w_max <= 1.0 + 1e-12 {
        return Ok(vec![w_max; m]);
    }

    let mut w = vec![0.0; m];
    let mut capped = vec![false; m];

    for _active_iter in 0..m {
        let free: Vec<usize> = (0..m).filter(|&i| !capped[i]).collect();
        let capped_count = m - free.len();
        let target_sum = 1.0 - (capped_count as f64) * w_max;
        if target_sum <= 1e-15 {
            break;
        }

        let w_f = solve_erc_subproblem(cov, &free, &w, target_sum)?;

        // Check for active-set upper-bound violations among free coordinates
        let mut worst_violation: Option<(usize, f64)> = None;
        for (&i, &wi) in free.iter().zip(w_f.iter()) {
            if wi > w_max + 1e-12 {
                match worst_violation {
                    None => worst_violation = Some((i, wi)),
                    Some((_, best_w)) if wi > best_w => worst_violation = Some((i, wi)),
                    _ => {}
                }
            }
        }

        if let Some((cap_idx, _)) = worst_violation {
            capped[cap_idx] = true;
            w[cap_idx] = w_max;
            continue;
        }

        for (&i, &wi) in free.iter().zip(w_f.iter()) {
            w[i] = wi.min(w_max);
        }

        let rcs = risk_contributions(cov, &w)?;
        let free_rcs: Vec<f64> = free.iter().map(|&i| rcs[i]).collect();
        let mean_free_rc = free_rcs.iter().sum::<f64>() / free_rcs.len() as f64;
        let max_err = free_rcs
            .iter()
            .map(|rc| (rc - mean_free_rc).abs())
            .fold(0.0_f64, f64::max);
        if max_err >= 1e-8 {
            return Err(InvestmentMathError::NumericalFailure(format!(
                "ERC solver failed to meet 1e-8 risk-parity tolerance on free assets (max_err={max_err:.3e})"
            )));
        }
        return Ok(w);
    }

    Err(InvestmentMathError::NumericalFailure(
        "ERC active-set loop exhausted without convergence".to_string(),
    ))
}

/// Exact Euclidean projection of `v` onto `{0 <= w_i <= w_max, sum(w) <= 1.0}`.
fn project_capped_simplex(v: &[f64], w_max: f64) -> Vec<f64> {
    let clamped: Vec<f64> = v.iter().map(|&vi| vi.clamp(0.0, w_max)).collect();
    if clamped.iter().sum::<f64>() <= 1.0 {
        return clamped;
    }
    let mut lo = v.iter().copied().fold(f64::INFINITY, f64::min) - w_max;
    let mut hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        let s: f64 = v.iter().map(|&vi| (vi - mid).clamp(0.0, w_max)).sum();
        if s > 1.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    v.iter().map(|&vi| (vi - hi).clamp(0.0, w_max)).collect()
}

/// Jorion (1986) Bayes-Stein shrunk expected return vector.
///
/// Propagates singular/ill-conditioned covariance errors explicitly instead of silently falling back.
fn bayes_stein_mean(
    returns_matrix: &[Vec<f64>],
    cov: &[Vec<f64>],
) -> Result<Vec<f64>, InvestmentMathError> {
    let t = returns_matrix.len() as f64;
    let m = cov.len();
    let mu_bar = column_means(returns_matrix, m);
    if m == 1 {
        return Ok(mu_bar);
    }
    let ones = vec![1.0; m];
    let inv_cov_1 = solve_linear(cov, &ones).map_err(|e| {
        InvestmentMathError::SingularMatrix(format!(
            "Bayes-Stein shrinkage failed inverting covariance: {e}"
        ))
    })?;
    let denom = dot(&ones, &inv_cov_1);
    if denom <= 1e-18 || !denom.is_finite() {
        return Err(InvestmentMathError::NumericalFailure(
            "Bayes-Stein GMV denominator is zero or non-finite".to_string(),
        ));
    }
    let gmv_mean = dot(&mu_bar, &inv_cov_1) / denom;
    let diff: Vec<f64> = mu_bar.iter().map(|&x| x - gmv_mean).collect();
    let inv_cov_diff = solve_linear(cov, &diff).map_err(|e| {
        InvestmentMathError::SingularMatrix(format!(
            "Bayes-Stein shrinkage failed solving quadratic form: {e}"
        ))
    })?;
    let quad = dot(&diff, &inv_cov_diff).max(0.0);
    let num = (m + 2) as f64;
    let phi = (num / (num + t * quad)).clamp(0.0, 1.0);
    Ok(mu_bar
        .iter()
        .map(|&mu_i| (1.0 - phi) * mu_i + phi * gmv_mean)
        .collect())
}

/// Shrinkage mean-variance allocator maximizing `mu_bs^T w - 0.5 * risk_aversion * w^T cov w`
/// subject to `0 <= w_i <= max_weight` and `sum(w) <= 1.0` (cash reserve allowed).
///
/// Uses FISTA (Nesterov accelerated projected gradient) with adaptive gradient restart and strict
/// KKT stationarity verification.
pub fn shrinkage_mean_variance(
    returns_matrix: &[Vec<f64>],
    cov: &[Vec<f64>],
    risk_aversion: f64,
    max_weight: Option<f64>,
) -> Result<Vec<f64>, InvestmentMathError> {
    let (_, m) = validate_returns_matrix(returns_matrix)?;
    let cm = validate_cov_matrix(cov)?;
    if m != cm {
        return Err(InvestmentMathError::DimensionMismatch(format!(
            "returns columns ({m}) do not match covariance dimension ({cm})"
        )));
    }
    if !risk_aversion.is_finite() || risk_aversion <= 0.0 {
        return Err(InvestmentMathError::InvalidInput(format!(
            "risk_aversion must be finite and > 0, got {risk_aversion}"
        )));
    }
    let w_max = validate_max_weight(max_weight)?;
    let mu_bs = bayes_stein_mean(returns_matrix, cov)?;
    if mu_bs.iter().all(|&x| x <= 0.0) {
        return Ok(vec![0.0; m]);
    }

    // Upper bound on Lipschitz constant via Gershgorin circle theorem
    let max_eig_bound = cov
        .iter()
        .map(|row| row.iter().map(|v| v.abs()).sum::<f64>())
        .fold(0.0_f64, f64::max)
        .max(1e-12);
    let step = 1.0 / (risk_aversion * max_eig_bound);
    let mu_scale = mu_bs
        .iter()
        .map(|v| v.abs())
        .fold(0.0_f64, f64::max)
        .max(1e-12);
    let tol = 1e-10 * (1.0 + mu_scale);

    let mut w = equal_weight(m, Some(w_max))?;
    let mut y = w.clone();
    let mut t_fista = 1.0_f64;

    for _ in 0..20_000 {
        let sy = mat_vec(cov, &y);
        let grad_y: Vec<f64> = (0..m).map(|i| mu_bs[i] - risk_aversion * sy[i]).collect();
        let trial: Vec<f64> = (0..m).map(|i| y[i] + step * grad_y[i]).collect();
        let w_next = project_capped_simplex(&trial, w_max);

        // KKT projected-gradient residual at w_next (scale-independent unit step)
        let sw_next = mat_vec(cov, &w_next);
        let grad_w: Vec<f64> = (0..m)
            .map(|i| mu_bs[i] - risk_aversion * sw_next[i])
            .collect();
        let unit_trial: Vec<f64> = (0..m).map(|i| w_next[i] + grad_w[i]).collect();
        let unit_proj = project_capped_simplex(&unit_trial, w_max);
        let kkt_res = unit_proj
            .iter()
            .zip(w_next.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);

        let step_diff: Vec<f64> = (0..m).map(|i| w_next[i] - w[i]).collect();
        let max_move = step_diff.iter().map(|d| d.abs()).fold(0.0_f64, f64::max);

        if kkt_res <= tol || (max_move <= 1e-13 && kkt_res <= 1e-8 * (1.0 + mu_scale)) {
            return Ok(w_next);
        }

        // O'Donoghue & Candes adaptive restart when momentum opposes gradient
        let momentum_vec: Vec<f64> = (0..m).map(|i| w_next[i] - y[i]).collect();
        if dot(&momentum_vec, &step_diff) < 0.0 {
            t_fista = 1.0;
            y = w_next.clone();
        } else {
            let t_next = 0.5 * (1.0 + (1.0 + 4.0 * t_fista * t_fista).sqrt());
            let beta = (t_fista - 1.0) / t_next;
            y = (0..m)
                .map(|i| w_next[i] + beta * (w_next[i] - w[i]))
                .collect();
            t_fista = t_next;
        }
        w = w_next;
    }

    Err(InvestmentMathError::NumericalFailure(
        "FISTA shrinkage mean-variance solver failed to converge within max_iter".to_string(),
    ))
}

/// Compute exact empirical CVaR_alpha of portfolio weights `w` on `returns_matrix`.
pub fn portfolio_empirical_cvar(
    returns_matrix: &[Vec<f64>],
    weights: &[f64],
    alpha: f64,
) -> Option<f64> {
    let port_rets: Vec<f64> = returns_matrix.iter().map(|row| dot(row, weights)).collect();
    super::return_distribution::empirical_cvar(&port_rets, alpha)
}

/// CVaR-constrained allocation maximizing Bayes-Stein shrunk mean return subject to
/// `empirical_cvar(w, alpha) <= max_cvar`, `0 <= w_i <= max_weight`, and `sum(w) <= 1.0`.
///
/// Uses a consistent `bayes_stein_mean` objective, evaluates equal-weight, all single-asset
/// corners, and pairwise combinations, then refines via scale-invariant normalized Rockafellar-
/// Uryasev subgradient ascent and exact homogeneity scaling into cash if strictly required.
pub fn cvar_constrained_allocation(
    returns_matrix: &[Vec<f64>],
    cov: &[Vec<f64>],
    alpha: f64,
    max_cvar: f64,
    max_weight: Option<f64>,
) -> Result<Vec<f64>, InvestmentMathError> {
    let (t, m) = validate_returns_matrix(returns_matrix)?;
    let cm = validate_cov_matrix(cov)?;
    if m != cm {
        return Err(InvestmentMathError::DimensionMismatch(format!(
            "returns columns ({m}) do not match covariance dimension ({cm})"
        )));
    }
    if !alpha.is_finite() || !(0.5..1.0).contains(&alpha) {
        return Err(InvestmentMathError::InvalidInput(format!(
            "alpha must be finite in [0.5, 1), got {alpha}"
        )));
    }
    if !max_cvar.is_finite() || max_cvar <= 0.0 {
        return Err(InvestmentMathError::InvalidInput(format!(
            "max_cvar must be finite and > 0, got {max_cvar}"
        )));
    }
    let w_max = validate_max_weight(max_weight)?;

    let mu = bayes_stein_mean(returns_matrix, cov)?;
    if mu.iter().all(|&x| x <= 0.0) {
        return Ok(vec![0.0; m]);
    }

    let mut best_w = vec![0.0; m];
    let mut best_obj = 0.0;

    let evaluate_candidate = |cand: &[f64]| -> Option<(f64, Vec<f64>)> {
        let emp_cvar = portfolio_empirical_cvar(returns_matrix, cand, alpha)?;
        let scaled = if emp_cvar > max_cvar && emp_cvar > 1e-18 {
            let s = max_cvar / emp_cvar;
            cand.iter().map(|wi| wi * s).collect::<Vec<f64>>()
        } else {
            cand.to_vec()
        };
        let obj = dot(&mu, &scaled);
        obj.is_finite().then_some((obj, scaled))
    };

    let update_best = |cand: &[f64], best_obj: &mut f64, best_w: &mut Vec<f64>| {
        if let Some((obj, scaled)) = evaluate_candidate(cand) {
            if obj > *best_obj {
                *best_obj = obj;
                *best_w = scaled;
            }
        }
    };

    // Seed 1: proportional to positive Bayes-Stein means
    let pos_scores: Vec<f64> = mu.iter().map(|&x| x.max(0.0)).collect();
    let prop_init = cap_proportional(&pos_scores, w_max);
    update_best(&prop_init, &mut best_obj, &mut best_w);

    // Seed 2: equal weight
    let ew = equal_weight(m, Some(w_max))?;
    update_best(&ew, &mut best_obj, &mut best_w);

    // Seed 3: every feasible single-asset corner
    for j in 0..m {
        let mut corner = vec![0.0; m];
        corner[j] = w_max;
        update_best(&corner, &mut best_obj, &mut best_w);
    }

    // Seed 4: pairwise mixes (for small-to-moderate sleeve counts)
    if m <= 12 {
        for i in 0..m {
            for j in (i + 1)..m {
                for frac in [0.1_f64, 0.25, 0.5, 0.75, 0.9] {
                    let mut pair = vec![0.0; m];
                    pair[i] = (frac).min(w_max);
                    pair[j] = (1.0 - frac).min(w_max);
                    let sum: f64 = pair.iter().sum();
                    if sum > 1.0 {
                        for p in &mut pair {
                            *p /= sum;
                        }
                    }
                    update_best(&pair, &mut best_obj, &mut best_w);
                }
            }
        }
    }

    // Normalized subgradient refinement on Rockafellar-Uryasev formulation
    let tail_scale = 1.0 / ((1.0 - alpha) * t as f64);
    let mu_norm = mu.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
    let mut w = best_w.clone();

    for k in 0..600 {
        let mut losses: Vec<f64> = returns_matrix.iter().map(|row| -dot(row, &w)).collect();
        losses.sort_by(f64::total_cmp);
        let q_idx = ((alpha * t as f64).floor() as usize).min(t - 1);
        let var_level = losses[q_idx];

        let mut grad_cvar = vec![0.0; m];
        let mut ru_cvar = var_level;
        for row in returns_matrix {
            let loss = -dot(row, &w);
            if loss >= var_level {
                ru_cvar += tail_scale * (loss - var_level);
                for j in 0..m {
                    grad_cvar[j] += tail_scale * (-row[j]);
                }
            }
        }

        let dir: Vec<f64> = if ru_cvar > max_cvar {
            let gn = grad_cvar
                .iter()
                .map(|x| x * x)
                .sum::<f64>()
                .sqrt()
                .max(1e-12);
            (0..m)
                .map(|j| 0.25 * mu[j] / mu_norm - grad_cvar[j] / gn)
                .collect()
        } else {
            (0..m).map(|j| mu[j] / mu_norm).collect()
        };
        let d_norm = dir.iter().map(|x| x * x).sum::<f64>().sqrt();
        if d_norm <= 1e-15 {
            break;
        }
        let step = 0.25 * w_max / (1.0 + k as f64).sqrt();
        let trial: Vec<f64> = (0..m).map(|j| w[j] + step * dir[j] / d_norm).collect();
        w = project_capped_simplex(&trial, w_max);
        update_best(&w, &mut best_obj, &mut best_w);
    }

    // Final hard feasibility check using exact empirical CVaR
    if let Some(final_cvar) = portfolio_empirical_cvar(returns_matrix, &best_w, alpha) {
        if final_cvar > max_cvar && final_cvar > 1e-18 {
            let s = (max_cvar / final_cvar).min(1.0);
            for wi in &mut best_w {
                *wi *= s;
            }
        }
    }
    Ok(best_w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    fn sample_matrix() -> Vec<Vec<f64>> {
        vec![
            vec![0.010, 0.005, 0.002],
            vec![0.025, 0.015, 0.004],
            vec![-0.040, -0.025, 0.001],
            vec![0.018, 0.010, 0.003],
            vec![-0.030, -0.020, -0.002],
            vec![0.022, 0.012, 0.005],
            vec![0.015, 0.008, 0.002],
            vec![-0.055, -0.035, -0.005],
            vec![0.020, 0.011, 0.004],
            vec![0.012, 0.006, 0.001],
            vec![-0.015, -0.010, 0.003],
            vec![0.028, 0.016, 0.004],
        ]
    }

    #[test]
    fn ledoit_wolf_psd_check_and_edge_cases() {
        let m = sample_matrix();
        let res = ledoit_wolf_constant_corr(&m).unwrap();
        assert!((0.0..=1.0).contains(&res.shrinkage_intensity));
        assert!(validate_psd(&res.shrunk_covariance).is_ok());
        for i in 0..3 {
            assert_relative_eq!(res.correlation[i][i], 1.0, epsilon = 1e-12);
            for j in 0..3 {
                assert_relative_eq!(
                    res.shrunk_covariance[i][j],
                    res.shrunk_covariance[j][i],
                    epsilon = 1e-12
                );
            }
        }
        assert!(res.correlation[0][1] > 0.9);

        // M=1, T=2 edge case
        let single_col = vec![vec![0.01], vec![-0.02]];
        let lw1 = ledoit_wolf_constant_corr(&single_col).unwrap();
        assert_relative_eq!(lw1.shrinkage_intensity, 0.0, epsilon = 1e-12);
        assert_relative_eq!(lw1.correlation[0][0], 1.0, epsilon = 1e-12);

        // Non-PSD matrix rejected explicitly
        let non_psd = vec![vec![1.0, 1.5], vec![1.5, 1.0]];
        assert!(inverse_volatility(&non_psd, None).is_err());
        assert!(equal_risk_contribution(&non_psd, None).is_err());

        // Rank-deficient PSD matrix (correlation 1.0) is accepted by PSD check
        let rank1 = vec![vec![1.0, 1.0], vec![1.0, 1.0]];
        assert!(validate_psd(&rank1).is_ok());

        // Zero-variance column and T<2 rejected explicitly
        let flat = vec![vec![0.01, 0.0], vec![-0.01, 0.0], vec![0.02, 0.0]];
        assert!(ledoit_wolf_constant_corr(&flat).is_err());
        assert!(ledoit_wolf_constant_corr(&[vec![0.01, 0.02]]).is_err());
    }

    #[test]
    fn downside_correlation_edge_cases() {
        let m = sample_matrix();
        let down = downside_correlation_matrix(&m).unwrap();
        assert!(down[0][1].unwrap() > 0.9);

        // Fewer than 2 downside rows -> all None
        let all_up = vec![vec![0.01, 0.02], vec![0.03, 0.01], vec![-0.01, -0.02]];
        let down_few = downside_correlation_matrix(&all_up).unwrap();
        assert!(down_few.iter().flat_map(|r| r.iter()).all(|v| v.is_none()));
    }

    #[test]
    fn equal_weight_ivp_and_erc_unconstrained_and_box_constrained() {
        let ew = equal_weight(4, Some(0.20)).unwrap();
        assert!(ew.iter().all(|&w| (w - 0.20).abs() < 1e-12));

        let cov = vec![
            vec![0.04, 0.018, 0.002],
            vec![0.018, 0.0225, 0.001],
            vec![0.002, 0.001, 0.0025],
        ];
        let ivp = inverse_volatility(&cov, None).unwrap();
        assert_relative_eq!(ivp.iter().sum::<f64>(), 1.0, epsilon = 1e-12);
        assert!(ivp[2] > ivp[1] && ivp[1] > ivp[0]);

        let erc = equal_risk_contribution(&cov, None).unwrap();
        assert_relative_eq!(erc.iter().sum::<f64>(), 1.0, epsilon = 1e-12);
        let rcs = risk_contributions(&cov, &erc).unwrap();
        for rc in rcs {
            assert_relative_eq!(rc, 1.0 / 3.0, epsilon = 1e-8);
        }

        // Binding max_weight: asset 2 caps at 0.50; free assets (0, 1) must equalize RC within < 1e-8
        let erc_cap = equal_risk_contribution(&cov, Some(0.50)).unwrap();
        assert_relative_eq!(erc_cap.iter().sum::<f64>(), 1.0, epsilon = 1e-12);
        assert!(erc_cap.iter().all(|&wi| wi <= 0.50 + 1e-12));
        assert_relative_eq!(erc_cap[2], 0.50, epsilon = 1e-12);
        let rcs_cap = risk_contributions(&cov, &erc_cap).unwrap();
        assert_relative_eq!(rcs_cap[0], rcs_cap[1], epsilon = 1e-8);

        // Identical-asset covariance yields equal weights under ERC
        let ident = vec![vec![0.04, 0.02], vec![0.02, 0.04]];
        let erc_id = equal_risk_contribution(&ident, None).unwrap();
        assert_relative_eq!(erc_id[0], 0.5, epsilon = 1e-8);
        assert_relative_eq!(erc_id[1], 0.5, epsilon = 1e-8);
    }

    #[test]
    fn shrinkage_mv_ill_conditioned_kkt_and_singular_rejection() {
        // Ill-conditioned diagonal covariance: diag([0.04, 1e-5]) (condition number = 4000)
        let cov = vec![vec![0.04, 0.0], vec![0.0, 1e-5]];
        let mat = vec![
            vec![0.02, 0.005],
            vec![0.04, 0.004],
            vec![-0.01, 0.006],
            vec![0.03, 0.005],
        ];
        let gamma = 5.0;
        let w = shrinkage_mean_variance(&mat, &cov, gamma, Some(0.8)).unwrap();
        assert!(w.iter().all(|&wi| (0.0..=0.8 + 1e-12).contains(&wi)));
        assert!(w.iter().sum::<f64>() <= 1.0 + 1e-9);

        // Verify KKT stationarity for the returned solution
        let mu = bayes_stein_mean(&mat, &cov).unwrap();
        let sw = mat_vec(&cov, &w);
        let grad: Vec<f64> = (0..2).map(|i| mu[i] - gamma * sw[i]).collect();
        let proj = project_capped_simplex(&[w[0] + grad[0], w[1] + grad[1]], 0.8);
        assert_relative_eq!(proj[0], w[0], epsilon = 1e-8);
        assert_relative_eq!(proj[1], w[1], epsilon = 1e-8);

        // Singular covariance fails loudly in Bayes-Stein shrinkage (no silent fallback)
        let sing = vec![vec![1.0, 1.0], vec![1.0, 1.0]];
        assert!(shrinkage_mean_variance(&mat, &sing, 5.0, None).is_err());
    }

    #[test]
    fn cvar_constrained_two_asset_corner_and_cash_reserve() {
        let mat = sample_matrix();
        let lw = ledoit_wolf_constant_corr(&mat).unwrap();
        let w_loose =
            cvar_constrained_allocation(&mat, &lw.shrunk_covariance, 0.90, 0.05, Some(1.0))
                .unwrap();
        let w_tight =
            cvar_constrained_allocation(&mat, &lw.shrunk_covariance, 0.90, 0.001, Some(1.0))
                .unwrap();
        let cvar_loose = portfolio_empirical_cvar(&mat, &w_loose, 0.90).unwrap();
        let cvar_tight = portfolio_empirical_cvar(&mat, &w_tight, 0.90).unwrap();
        assert!(cvar_loose <= 0.05 + 1e-9);
        assert!(cvar_tight <= 0.001 + 1e-9);
        // Tightening below every sleeve's standalone CVaR_90 forces a positive cash reserve
        assert!(w_tight.iter().sum::<f64>() < w_loose.iter().sum::<f64>());

        // Two-asset corner test: asset 0 has slightly higher mean (0.0010) but severe left tail (-0.10),
        // asset 1 has mean 0.0009 and tail -0.005 <= max_cvar (0.01). Zero-mean orthogonal perturbations
        // on non-tail rows keep the covariance strictly SPD while preserving exact means and tail.
        let mut corner_mat: Vec<Vec<f64>> = (0..9)
            .map(|i| {
                let d0 = if i == 8 {
                    0.0
                } else if i % 2 == 0 {
                    0.0005
                } else {
                    -0.0005
                };
                let d1 = if i < 4 {
                    0.0004
                } else if i < 8 {
                    -0.0004
                } else {
                    0.0
                };
                vec![0.012222222 + d0, 0.001555556 + d1]
            })
            .collect();
        corner_mat.push(vec![-0.10, -0.005]);
        let lw_c = ledoit_wolf_constant_corr(&corner_mat).unwrap();
        let w_c = cvar_constrained_allocation(
            &corner_mat,
            &lw_c.shrunk_covariance,
            0.90,
            0.01,
            Some(1.0),
        )
        .unwrap();
        let cvar_c = portfolio_empirical_cvar(&corner_mat, &w_c, 0.90).unwrap();
        assert!(cvar_c <= 0.01 + 1e-12);
        assert!(w_c[1] > 0.95, "expected corner near [0, 1], got {w_c:?}");
        assert!(w_c[0] < 0.05, "expected corner near [0, 1], got {w_c:?}");
    }
}
