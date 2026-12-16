//! Native `stats` stdlib module.
//!
//! Import with:
//! ```vnt
//! import stats from "stats"
//! print(stats.mean([1, 2, 3, 4]))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use crate::stdlib_random::Rng;
use std::collections::{HashMap, HashSet};

pub const STATS_MODULE_KEY: &str = "vanta:stdlib:stats";

pub const STATS_FUNCTIONS: &[&str] = &[
    // Descriptive
    "count",
    "sum",
    "mean",
    "average",
    "median",
    "mode",
    "modes",
    "min",
    "max",
    "range",
    "var",
    "variance",
    "pvar",
    "pvariance",
    "stdev",
    "std",
    "pstdev",
    "pstd",
    "quantile",
    "percentile",
    "quantiles",
    "iqr",
    "mad",
    "skew",
    "skewness",
    "kurtosis",
    "kurt",
    "gmean",
    "geometric_mean",
    "hmean",
    "harmonic_mean",
    "describe",
    // Bivariate
    "cov",
    "covariance",
    "pcov",
    "corr",
    "pearson",
    "spearman",
    "linreg",
    "linear_regression",
    // Transforms
    "zscore",
    "normalize",
    "rank",
    "percentile_rank",
    // Distributions — normal
    "normal_pdf",
    "normal_cdf",
    "normal_ppf",
    "normal_sample",
    // uniform
    "uniform_pdf",
    "uniform_cdf",
    "uniform_ppf",
    "uniform_sample",
    // exponential
    "expon_pdf",
    "expon_cdf",
    "expon_ppf",
    "expon_sample",
    // poisson
    "poisson_pmf",
    "poisson_cdf",
    "poisson_sample",
    // binomial
    "binom_pmf",
    "binom_cdf",
    "binom_sample",
    // student-t
    "t_pdf",
    "t_cdf",
    "t_ppf",
    "t_sample",
    // chi-square
    "chi2_pdf",
    "chi2_cdf",
    "chi2_ppf",
    "chi2_sample",
    // Hypothesis tests
    "ztest",
    "ttest",
    "ttest_ind",
    "ttest_rel",
    "chisquare",
    "anova",
];

pub fn stats_export_set() -> HashSet<String> {
    STATS_FUNCTIONS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_stats_function(name: &str) -> bool {
    STATS_FUNCTIONS.contains(&name)
}

pub fn call_stats(rng: &mut Rng, name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "count" => stats_count(values),
        "sum" => stats_sum(values),
        "mean" | "average" => stats_mean(values),
        "median" => stats_median(values),
        "mode" => stats_mode(values),
        "modes" => stats_modes(values),
        "min" => stats_min_max(values, true),
        "max" => stats_min_max(values, false),
        "range" => stats_range(values),
        "var" | "variance" => stats_var(values, 1.0),
        "pvar" | "pvariance" => stats_var(values, 0.0),
        "stdev" | "std" => stats_stdev(values, 1.0),
        "pstdev" | "pstd" => stats_stdev(values, 0.0),
        "quantile" => stats_quantile(values),
        "percentile" => stats_percentile(values),
        "quantiles" => stats_quantiles(values),
        "iqr" => stats_iqr(values),
        "mad" => stats_mad(values),
        "skew" | "skewness" => stats_skew(values),
        "kurtosis" | "kurt" => stats_kurtosis(values),
        "gmean" | "geometric_mean" => stats_gmean(values),
        "hmean" | "harmonic_mean" => stats_hmean(values),
        "describe" => stats_describe(values),
        "cov" | "covariance" => stats_cov(values, 1.0),
        "pcov" => stats_cov(values, 0.0),
        "corr" | "pearson" => stats_pearson(values),
        "spearman" => stats_spearman(values),
        "linreg" | "linear_regression" => stats_linreg(values),
        "zscore" => stats_zscore(values),
        "normalize" => stats_normalize(values),
        "rank" => stats_rank(values),
        "percentile_rank" => stats_percentile_rank(values),
        "normal_pdf" => dist_normal_pdf(values),
        "normal_cdf" => dist_normal_cdf(values),
        "normal_ppf" => dist_normal_ppf(values),
        "normal_sample" => dist_normal_sample(rng, values),
        "uniform_pdf" => dist_uniform_pdf(values),
        "uniform_cdf" => dist_uniform_cdf(values),
        "uniform_ppf" => dist_uniform_ppf(values),
        "uniform_sample" => dist_uniform_sample(rng, values),
        "expon_pdf" => dist_expon_pdf(values),
        "expon_cdf" => dist_expon_cdf(values),
        "expon_ppf" => dist_expon_ppf(values),
        "expon_sample" => dist_expon_sample(rng, values),
        "poisson_pmf" => dist_poisson_pmf(values),
        "poisson_cdf" => dist_poisson_cdf(values),
        "poisson_sample" => dist_poisson_sample(rng, values),
        "binom_pmf" => dist_binom_pmf(values),
        "binom_cdf" => dist_binom_cdf(values),
        "binom_sample" => dist_binom_sample(rng, values),
        "t_pdf" => dist_t_pdf(values),
        "t_cdf" => dist_t_cdf(values),
        "t_ppf" => dist_t_ppf(values),
        "t_sample" => dist_t_sample(rng, values),
        "chi2_pdf" => dist_chi2_pdf(values),
        "chi2_cdf" => dist_chi2_cdf(values),
        "chi2_ppf" => dist_chi2_ppf(values),
        "chi2_sample" => dist_chi2_sample(rng, values),
        "ztest" => test_ztest(values),
        "ttest" => test_ttest(values),
        "ttest_ind" => test_ttest_ind(values),
        "ttest_rel" => test_ttest_rel(values),
        "chisquare" => test_chisquare(values),
        "anova" => test_anova(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `stats`"),
            1,
            1,
        )),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn expect_arity(name: &str, values: &[Value], min: usize, max: usize) -> Result<()> {
    if values.len() < min || values.len() > max {
        if min == max {
            return Err(VantaError::new(
                format!("`{name}` expected {min} argument(s), got {}", values.len()),
                1,
                1,
            ));
        }
        return Err(VantaError::new(
            format!(
                "`{name}` expected {min} to {max} argument(s), got {}",
                values.len()
            ),
            1,
            1,
        ));
    }
    Ok(())
}

fn as_f64(name: &str, value: &Value) -> Result<f64> {
    match value {
        Value::Number(n) => Ok(*n as f64),
        Value::Float(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected `int` or `float`, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn as_int(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Float(n) => {
            if !n.is_finite() || n.fract() != 0.0 {
                return Err(VantaError::new(
                    format!("`{name}` expected an integer value, got float"),
                    1,
                    1,
                ));
            }
            Ok(*n as i64)
        }
        other => Err(VantaError::new(
            format!("`{name}` expected `int`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn as_numeric_array(name: &str, value: &Value) -> Result<Vec<f64>> {
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                return Err(VantaError::new(
                    format!("`{name}` expected a non-empty array"),
                    1,
                    1,
                ));
            }
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                match item {
                    Value::Number(n) => out.push(*n as f64),
                    Value::Float(n) => {
                        if !n.is_finite() {
                            return Err(VantaError::new(
                                format!("`{name}` array[{i}] is not a finite number"),
                                1,
                                1,
                            ));
                        }
                        out.push(*n);
                    }
                    other => {
                        return Err(VantaError::new(
                            format!(
                                "`{name}` array[{i}] expected `int` or `float`, got `{}`",
                                other.type_name()
                            ),
                            1,
                            1,
                        ));
                    }
                }
            }
            Ok(out)
        }
        other => Err(VantaError::new(
            format!("`{name}` expected `array`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn object_fields(pairs: &[(&str, Value)]) -> Value {
    let mut fields = HashMap::new();
    for (k, v) in pairs {
        fields.insert((*k).to_string(), v.clone());
    }
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn mean_slice(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}

fn variance_slice(xs: &[f64], ddof: f64) -> Result<f64> {
    let n = xs.len() as f64;
    if n <= ddof {
        return Err(VantaError::new(
            format!("need more than {ddof} observations for variance"),
            1,
            1,
        ));
    }
    let m = mean_slice(xs);
    let ss: f64 = xs.iter().map(|x| {
        let d = x - m;
        d * d
    }).sum();
    Ok(ss / (n - ddof))
}

fn sorted_copy(xs: &[f64]) -> Vec<f64> {
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// Linear interpolation quantile for sorted data, `q` in [0, 1].
fn quantile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.len() == 1 {
        return sorted[0];
    }
    let n = sorted.len() as f64;
    let pos = q * (n - 1.0);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        let w = pos - lo as f64;
        sorted[lo] * (1.0 - w) + sorted[hi] * w
    }
}

fn median_of(xs: &[f64]) -> f64 {
    let s = sorted_copy(xs);
    quantile_sorted(&s, 0.5)
}

fn cov_slices(xs: &[f64], ys: &[f64], ddof: f64) -> Result<f64> {
    if xs.len() != ys.len() {
        return Err(VantaError::new(
            "arrays must have the same length".to_string(),
            1,
            1,
        ));
    }
    let n = xs.len() as f64;
    if n <= ddof {
        return Err(VantaError::new(
            format!("need more than {ddof} observations for covariance"),
            1,
            1,
        ));
    }
    let mx = mean_slice(xs);
    let my = mean_slice(ys);
    let mut s = 0.0;
    for i in 0..xs.len() {
        s += (xs[i] - mx) * (ys[i] - my);
    }
    Ok(s / (n - ddof))
}

fn pearson_slices(xs: &[f64], ys: &[f64]) -> Result<f64> {
    let sx = variance_slice(xs, 1.0)?.sqrt();
    let sy = variance_slice(ys, 1.0)?.sqrt();
    if sx == 0.0 || sy == 0.0 {
        return Err(VantaError::new(
            "correlation undefined for zero-variance input".to_string(),
            1,
            1,
        ));
    }
    Ok(cov_slices(xs, ys, 1.0)? / (sx * sy))
}

fn average_ranks(xs: &[f64]) -> Vec<f64> {
    let mut indexed: Vec<(usize, f64)> = xs.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut ranks = vec![0.0; xs.len()];
    let mut i = 0;
    while i < indexed.len() {
        let mut j = i + 1;
        while j < indexed.len() && indexed[j].1 == indexed[i].1 {
            j += 1;
        }
        let avg_rank = ((i + 1) + j) as f64 / 2.0;
        for k in i..j {
            ranks[indexed[k].0] = avg_rank;
        }
        i = j;
    }
    ranks
}

fn float_array(xs: Vec<f64>) -> Value {
    Value::Array(xs.into_iter().map(Value::Float).collect())
}

fn pack_samples(samples: Vec<f64>) -> Value {
    if samples.len() == 1 {
        Value::Float(samples[0])
    } else {
        float_array(samples)
    }
}

// ---------------------------------------------------------------------------
// Special functions
// ---------------------------------------------------------------------------

fn erf(x: f64) -> f64 {
    // Abramowitz & Stegun 7.1.26
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
            + 0.254829592)
            * t
            * (-x * x).exp();
    sign * y
}

fn normal_cdf_std(z: f64) -> f64 {
    0.5 * (1.0 + erf(z / std::f64::consts::SQRT_2))
}

fn normal_pdf_std(z: f64) -> f64 {
    (-0.5 * z * z).exp() / (std::f64::consts::TAU).sqrt()
}

/// Acklam's inverse normal CDF approximation for p in (0, 1).
fn normal_ppf_std(p: f64) -> f64 {
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285104469687e+02,
        1.383577518672690e+02,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580577e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];
    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }

    if p < P_LOW {
        let q = (-2.0 * p.ln()).sqrt();
        return (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0);
    }
    if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        return (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0);
    }
    let q = (-2.0 * (1.0 - p).ln()).sqrt();
    -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
        / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
}

fn log_gamma(x: f64) -> f64 {
    // Lanczos approximation
    const G: f64 = 7.0;
    const C: [f64; 9] = [
        0.99999999999980993,
        676.5203681218851,
        -1259.1392167224028,
        771.32342877765313,
        -176.61502916214059,
        12.507343278686905,
        -0.13857109526572012,
        9.984369654078691e-6,
        1.5056327351493116e-7,
    ];
    if x < 0.5 {
        return std::f64::consts::PI.ln()
            - (std::f64::consts::PI * x).sin().ln()
            - log_gamma(1.0 - x);
    }
    let z = x - 1.0;
    let mut x_acc = C[0];
    for i in 1..9 {
        x_acc += C[i] / (z + i as f64);
    }
    let t = z + G + 0.5;
    (2.0 * std::f64::consts::PI).sqrt().ln() + (z + 0.5) * t.ln() - t + x_acc.ln()
}

fn gamma_p(s: f64, x: f64) -> f64 {
    // Regularized lower incomplete gamma P(s,x)
    if x < 0.0 || s <= 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x < s + 1.0 {
        // series
        let mut sum = 1.0 / s;
        let mut term = sum;
        for n in 1..200 {
            term *= x / (s + n as f64);
            sum += term;
            if term.abs() < sum.abs() * 1e-15 {
                break;
            }
        }
        (-x + s * x.ln() - log_gamma(s)).exp() * sum
    } else {
        // continued fraction for Q, then 1-Q
        let mut a0 = 1.0;
        let mut a1 = x;
        let mut b0 = 0.0;
        let mut b1 = 1.0;
        let mut fac = 1.0;
        let mut g = b1;
        for n in 1..200 {
            let an = n as f64;
            let ana = an - s;
            a0 = (a1 + a0 * ana) * fac;
            b0 = (b1 + b0 * ana) * fac;
            let anf = an * fac;
            a1 = x * a0 + anf * a1;
            b1 = x * b0 + anf * b1;
            if a1 != 0.0 {
                fac = 1.0 / a1;
                let g_new = b1 * fac;
                if ((g_new - g) / g_new).abs() < 1e-15 {
                    let q = (-x + s * x.ln() - log_gamma(s)).exp() * g_new;
                    return 1.0 - q;
                }
                g = g_new;
            }
        }
        let q = (-x + s * x.ln() - log_gamma(s)).exp() * g;
        1.0 - q
    }
}

fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    // Regularized incomplete beta I_x(a,b)
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let lbeta = log_gamma(a) + log_gamma(b) - log_gamma(a + b);
    let front = (a * x.ln() + b * (1.0 - x).ln() - lbeta).exp() / a;
    // continued fraction (Lentz)
    let mut c = 1.0;
    let mut d = 1.0 - (a + b) * x / (a + 1.0);
    if d.abs() < 1e-30 {
        d = 1e-30;
    }
    d = 1.0 / d;
    let mut f = d;
    for m in 1..200 {
        let m2 = 2 * m;
        // even
        let mut num = m as f64 * (b - m as f64) * x / ((a + m2 as f64 - 1.0) * (a + m2 as f64));
        d = 1.0 + num * d;
        if d.abs() < 1e-30 {
            d = 1e-30;
        }
        c = 1.0 + num / c;
        if c.abs() < 1e-30 {
            c = 1e-30;
        }
        d = 1.0 / d;
        f *= d * c;
        // odd
        num = -((a + m as f64) * (a + b + m as f64) * x)
            / ((a + m2 as f64) * (a + m2 as f64 + 1.0));
        d = 1.0 + num * d;
        if d.abs() < 1e-30 {
            d = 1e-30;
        }
        c = 1.0 + num / c;
        if c.abs() < 1e-30 {
            c = 1e-30;
        }
        d = 1.0 / d;
        let delta = d * c;
        f *= delta;
        if (delta - 1.0).abs() < 1e-15 {
            break;
        }
    }
    front * f
}

fn t_cdf(t: f64, df: f64) -> f64 {
    if df <= 0.0 {
        return f64::NAN;
    }
    let x = df / (df + t * t);
    let ib = 0.5 * beta_inc(df / 2.0, 0.5, x);
    if t >= 0.0 {
        1.0 - ib
    } else {
        ib
    }
}

fn t_pdf(t: f64, df: f64) -> f64 {
    let num = log_gamma((df + 1.0) / 2.0);
    let den = log_gamma(df / 2.0) + 0.5 * (df * std::f64::consts::PI).ln();
    (num - den).exp() * (1.0 + t * t / df).powf(-(df + 1.0) / 2.0)
}

fn chi2_cdf(x: f64, df: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    gamma_p(df / 2.0, x / 2.0)
}

fn chi2_pdf(x: f64, df: f64) -> f64 {
    if x < 0.0 {
        return 0.0;
    }
    if x == 0.0 {
        return if df == 2.0 {
            0.5
        } else if df < 2.0 {
            f64::INFINITY
        } else {
            0.0
        };
    }
    let k = df / 2.0;
    (-x / 2.0 + (k - 1.0) * x.ln() - k * std::f64::consts::LN_2 - log_gamma(k)).exp()
}

fn invert_cdf<F>(p: f64, lo: f64, hi: f64, mut cdf: F) -> f64
where
    F: FnMut(f64) -> f64,
{
    let mut lo = lo;
    let mut hi = hi;
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if cdf(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn factorial_ln(n: u64) -> f64 {
    if n < 2 {
        return 0.0;
    }
    log_gamma(n as f64 + 1.0)
}

fn binom_pmf(k: u64, n: u64, p: f64) -> f64 {
    if k > n {
        return 0.0;
    }
    if p == 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    if p == 1.0 {
        return if k == n { 1.0 } else { 0.0 };
    }
    let log_c = factorial_ln(n) - factorial_ln(k) - factorial_ln(n - k);
    (log_c + k as f64 * p.ln() + (n - k) as f64 * (1.0 - p).ln()).exp()
}

fn poisson_pmf(k: u64, lambda: f64) -> f64 {
    if lambda < 0.0 {
        return f64::NAN;
    }
    if lambda == 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    (k as f64 * lambda.ln() - lambda - factorial_ln(k)).exp()
}

fn box_muller(rng: &mut Rng) -> f64 {
    let u1 = rng.next_f64().max(f64::EPSILON);
    let u2 = rng.next_f64();
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

// ---------------------------------------------------------------------------
// Descriptive
// ---------------------------------------------------------------------------

fn stats_count(values: &[Value]) -> Result<Value> {
    expect_arity("stats.count", values, 1, 1)?;
    let xs = as_numeric_array("stats.count", &values[0])?;
    Ok(Value::Number(xs.len() as i64))
}

fn stats_sum(values: &[Value]) -> Result<Value> {
    expect_arity("stats.sum", values, 1, 1)?;
    let xs = as_numeric_array("stats.sum", &values[0])?;
    Ok(Value::Float(xs.iter().sum()))
}

fn stats_mean(values: &[Value]) -> Result<Value> {
    expect_arity("stats.mean", values, 1, 1)?;
    let xs = as_numeric_array("stats.mean", &values[0])?;
    Ok(Value::Float(mean_slice(&xs)))
}

fn stats_median(values: &[Value]) -> Result<Value> {
    expect_arity("stats.median", values, 1, 1)?;
    let xs = as_numeric_array("stats.median", &values[0])?;
    Ok(Value::Float(median_of(&xs)))
}

fn mode_counts(xs: &[f64]) -> (HashMap<u64, (f64, usize)>, usize) {
    // Key by bit pattern for exact float grouping.
    let mut counts: HashMap<u64, (f64, usize)> = HashMap::new();
    for &x in xs {
        let e = counts.entry(x.to_bits()).or_insert((x, 0));
        e.1 += 1;
    }
    let max_c = counts.values().map(|(_, c)| *c).max().unwrap_or(0);
    (counts, max_c)
}

fn stats_mode(values: &[Value]) -> Result<Value> {
    expect_arity("stats.mode", values, 1, 1)?;
    let xs = as_numeric_array("stats.mode", &values[0])?;
    let (counts, max_c) = mode_counts(&xs);
    // First occurrence among modes.
    for &x in &xs {
        if let Some((_, c)) = counts.get(&x.to_bits()) {
            if *c == max_c {
                return Ok(Value::Float(x));
            }
        }
    }
    Ok(Value::Float(xs[0]))
}

fn stats_modes(values: &[Value]) -> Result<Value> {
    expect_arity("stats.modes", values, 1, 1)?;
    let xs = as_numeric_array("stats.modes", &values[0])?;
    let (counts, max_c) = mode_counts(&xs);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for &x in &xs {
        let bits = x.to_bits();
        if seen.insert(bits) {
            if let Some((_, c)) = counts.get(&bits) {
                if *c == max_c {
                    out.push(Value::Float(x));
                }
            }
        }
    }
    Ok(Value::Array(out))
}

fn stats_min_max(values: &[Value], is_min: bool) -> Result<Value> {
    let name = if is_min { "stats.min" } else { "stats.max" };
    expect_arity(name, values, 1, 1)?;
    let xs = as_numeric_array(name, &values[0])?;
    let v = if is_min {
        xs.iter().cloned().fold(f64::INFINITY, f64::min)
    } else {
        xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
    };
    Ok(Value::Float(v))
}

fn stats_range(values: &[Value]) -> Result<Value> {
    expect_arity("stats.range", values, 1, 1)?;
    let xs = as_numeric_array("stats.range", &values[0])?;
    let lo = xs.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    Ok(Value::Float(hi - lo))
}

fn stats_var(values: &[Value], ddof: f64) -> Result<Value> {
    let name = if ddof == 0.0 {
        "stats.pvar"
    } else {
        "stats.var"
    };
    expect_arity(name, values, 1, 1)?;
    let xs = as_numeric_array(name, &values[0])?;
    Ok(Value::Float(variance_slice(&xs, ddof)?))
}

fn stats_stdev(values: &[Value], ddof: f64) -> Result<Value> {
    let name = if ddof == 0.0 {
        "stats.pstdev"
    } else {
        "stats.stdev"
    };
    expect_arity(name, values, 1, 1)?;
    let xs = as_numeric_array(name, &values[0])?;
    Ok(Value::Float(variance_slice(&xs, ddof)?.sqrt()))
}

fn stats_quantile(values: &[Value]) -> Result<Value> {
    expect_arity("stats.quantile", values, 2, 2)?;
    let xs = as_numeric_array("stats.quantile", &values[0])?;
    let q = as_f64("stats.quantile", &values[1])?;
    if !(0.0..=1.0).contains(&q) {
        return Err(VantaError::new(
            "`stats.quantile` expected q in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    let s = sorted_copy(&xs);
    Ok(Value::Float(quantile_sorted(&s, q)))
}

fn stats_percentile(values: &[Value]) -> Result<Value> {
    expect_arity("stats.percentile", values, 2, 2)?;
    let xs = as_numeric_array("stats.percentile", &values[0])?;
    let p = as_f64("stats.percentile", &values[1])?;
    if !(0.0..=100.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.percentile` expected p in [0, 100]".to_string(),
            1,
            1,
        ));
    }
    let s = sorted_copy(&xs);
    Ok(Value::Float(quantile_sorted(&s, p / 100.0)))
}

fn stats_quantiles(values: &[Value]) -> Result<Value> {
    expect_arity("stats.quantiles", values, 2, 2)?;
    let xs = as_numeric_array("stats.quantiles", &values[0])?;
    let n = as_int("stats.quantiles", &values[1])?;
    if n < 1 {
        return Err(VantaError::new(
            "`stats.quantiles` expected n >= 1".to_string(),
            1,
            1,
        ));
    }
    let s = sorted_copy(&xs);
    let mut out = Vec::with_capacity(n as usize);
    for i in 1..=n {
        let q = i as f64 / (n as f64 + 1.0);
        out.push(Value::Float(quantile_sorted(&s, q)));
    }
    Ok(Value::Array(out))
}

fn stats_iqr(values: &[Value]) -> Result<Value> {
    expect_arity("stats.iqr", values, 1, 1)?;
    let xs = as_numeric_array("stats.iqr", &values[0])?;
    let s = sorted_copy(&xs);
    Ok(Value::Float(
        quantile_sorted(&s, 0.75) - quantile_sorted(&s, 0.25),
    ))
}

fn stats_mad(values: &[Value]) -> Result<Value> {
    expect_arity("stats.mad", values, 1, 1)?;
    let xs = as_numeric_array("stats.mad", &values[0])?;
    let med = median_of(&xs);
    let deviations: Vec<f64> = xs.iter().map(|x| (x - med).abs()).collect();
    Ok(Value::Float(median_of(&deviations)))
}

fn stats_skew(values: &[Value]) -> Result<Value> {
    expect_arity("stats.skew", values, 1, 1)?;
    let xs = as_numeric_array("stats.skew", &values[0])?;
    let n = xs.len() as f64;
    if n < 3.0 {
        return Err(VantaError::new(
            "`stats.skew` needs at least 3 observations".to_string(),
            1,
            1,
        ));
    }
    let m = mean_slice(&xs);
    let m2: f64 = xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n;
    let m3: f64 = xs.iter().map(|x| (x - m).powi(3)).sum::<f64>() / n;
    if m2 == 0.0 {
        return Ok(Value::Float(0.0));
    }
    // Bias-adjusted Fisher-Pearson
    let g1 = m3 / m2.powf(1.5);
    let adj = (n * (n - 1.0)).sqrt() / (n - 2.0);
    Ok(Value::Float(adj * g1))
}

fn stats_kurtosis(values: &[Value]) -> Result<Value> {
    expect_arity("stats.kurtosis", values, 1, 1)?;
    let xs = as_numeric_array("stats.kurtosis", &values[0])?;
    let n = xs.len() as f64;
    if n < 4.0 {
        return Err(VantaError::new(
            "`stats.kurtosis` needs at least 4 observations".to_string(),
            1,
            1,
        ));
    }
    let m = mean_slice(&xs);
    let m2: f64 = xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n;
    let m4: f64 = xs.iter().map(|x| (x - m).powi(4)).sum::<f64>() / n;
    if m2 == 0.0 {
        return Ok(Value::Float(0.0));
    }
    let g2 = m4 / (m2 * m2) - 3.0;
    // Bias-adjusted excess kurtosis
    let adj = ((n - 1.0) / ((n - 2.0) * (n - 3.0))) * ((n + 1.0) * g2 + 6.0);
    Ok(Value::Float(adj))
}

fn stats_gmean(values: &[Value]) -> Result<Value> {
    expect_arity("stats.gmean", values, 1, 1)?;
    let xs = as_numeric_array("stats.gmean", &values[0])?;
    if xs.iter().any(|&x| x <= 0.0) {
        return Err(VantaError::new(
            "`stats.gmean` requires all values > 0".to_string(),
            1,
            1,
        ));
    }
    let log_sum: f64 = xs.iter().map(|x| x.ln()).sum();
    Ok(Value::Float((log_sum / xs.len() as f64).exp()))
}

fn stats_hmean(values: &[Value]) -> Result<Value> {
    expect_arity("stats.hmean", values, 1, 1)?;
    let xs = as_numeric_array("stats.hmean", &values[0])?;
    if xs.iter().any(|&x| x <= 0.0) {
        return Err(VantaError::new(
            "`stats.hmean` requires all values > 0".to_string(),
            1,
            1,
        ));
    }
    let inv: f64 = xs.iter().map(|x| 1.0 / x).sum();
    Ok(Value::Float(xs.len() as f64 / inv))
}

fn stats_describe(values: &[Value]) -> Result<Value> {
    expect_arity("stats.describe", values, 1, 1)?;
    let xs = as_numeric_array("stats.describe", &values[0])?;
    let s = sorted_copy(&xs);
    let n = xs.len() as f64;
    let mean = mean_slice(&xs);
    let std = if n > 1.0 {
        variance_slice(&xs, 1.0)?.sqrt()
    } else {
        f64::NAN
    };
    Ok(object_fields(&[
        ("count", Value::Number(xs.len() as i64)),
        ("mean", Value::Float(mean)),
        ("std", Value::Float(std)),
        ("min", Value::Float(s[0])),
        ("q25", Value::Float(quantile_sorted(&s, 0.25))),
        ("median", Value::Float(quantile_sorted(&s, 0.5))),
        ("q75", Value::Float(quantile_sorted(&s, 0.75))),
        ("max", Value::Float(s[s.len() - 1])),
    ]))
}

// ---------------------------------------------------------------------------
// Bivariate
// ---------------------------------------------------------------------------

fn two_arrays(name: &str, values: &[Value]) -> Result<(Vec<f64>, Vec<f64>)> {
    expect_arity(name, values, 2, 2)?;
    let xs = as_numeric_array(name, &values[0])?;
    let ys = as_numeric_array(name, &values[1])?;
    if xs.len() != ys.len() {
        return Err(VantaError::new(
            format!("`{name}` arrays must have the same length"),
            1,
            1,
        ));
    }
    Ok((xs, ys))
}

fn stats_cov(values: &[Value], ddof: f64) -> Result<Value> {
    let name = if ddof == 0.0 {
        "stats.pcov"
    } else {
        "stats.cov"
    };
    let (xs, ys) = two_arrays(name, values)?;
    Ok(Value::Float(cov_slices(&xs, &ys, ddof)?))
}

fn stats_pearson(values: &[Value]) -> Result<Value> {
    let (xs, ys) = two_arrays("stats.corr", values)?;
    Ok(Value::Float(pearson_slices(&xs, &ys)?))
}

fn stats_spearman(values: &[Value]) -> Result<Value> {
    let (xs, ys) = two_arrays("stats.spearman", values)?;
    let rx = average_ranks(&xs);
    let ry = average_ranks(&ys);
    Ok(Value::Float(pearson_slices(&rx, &ry)?))
}

fn stats_linreg(values: &[Value]) -> Result<Value> {
    let (xs, ys) = two_arrays("stats.linreg", values)?;
    if xs.len() < 2 {
        return Err(VantaError::new(
            "`stats.linreg` needs at least 2 observations".to_string(),
            1,
            1,
        ));
    }
    let mx = mean_slice(&xs);
    let my = mean_slice(&ys);
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    for i in 0..xs.len() {
        let dx = xs[i] - mx;
        sxx += dx * dx;
        sxy += dx * (ys[i] - my);
    }
    if sxx == 0.0 {
        return Err(VantaError::new(
            "`stats.linreg` undefined for zero-variance x".to_string(),
            1,
            1,
        ));
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let r = pearson_slices(&xs, &ys)?;
    let r2 = r * r;
    let n = xs.len() as f64;
    let mut sse = 0.0;
    for i in 0..xs.len() {
        let pred = intercept + slope * xs[i];
        let e = ys[i] - pred;
        sse += e * e;
    }
    let stderr = if n > 2.0 {
        (sse / ((n - 2.0) * sxx)).sqrt()
    } else {
        f64::NAN
    };
    Ok(object_fields(&[
        ("slope", Value::Float(slope)),
        ("intercept", Value::Float(intercept)),
        ("r", Value::Float(r)),
        ("r2", Value::Float(r2)),
        ("stderr", Value::Float(stderr)),
        ("n", Value::Number(xs.len() as i64)),
    ]))
}

// ---------------------------------------------------------------------------
// Transforms
// ---------------------------------------------------------------------------

fn stats_zscore(values: &[Value]) -> Result<Value> {
    expect_arity("stats.zscore", values, 1, 1)?;
    let xs = as_numeric_array("stats.zscore", &values[0])?;
    let m = mean_slice(&xs);
    let s = variance_slice(&xs, 1.0)?.sqrt();
    if s == 0.0 {
        return Err(VantaError::new(
            "`stats.zscore` undefined for zero-variance input".to_string(),
            1,
            1,
        ));
    }
    Ok(float_array(xs.iter().map(|x| (x - m) / s).collect()))
}

fn stats_normalize(values: &[Value]) -> Result<Value> {
    expect_arity("stats.normalize", values, 1, 1)?;
    let xs = as_numeric_array("stats.normalize", &values[0])?;
    let lo = xs.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if hi == lo {
        return Err(VantaError::new(
            "`stats.normalize` undefined when min == max".to_string(),
            1,
            1,
        ));
    }
    Ok(float_array(
        xs.iter().map(|x| (x - lo) / (hi - lo)).collect(),
    ))
}

fn stats_rank(values: &[Value]) -> Result<Value> {
    expect_arity("stats.rank", values, 1, 1)?;
    let xs = as_numeric_array("stats.rank", &values[0])?;
    Ok(float_array(average_ranks(&xs)))
}

fn stats_percentile_rank(values: &[Value]) -> Result<Value> {
    expect_arity("stats.percentile_rank", values, 1, 2)?;
    let xs = as_numeric_array("stats.percentile_rank", &values[0])?;
    let s = sorted_copy(&xs);
    let n = xs.len() as f64;
    if values.len() == 2 {
        let x = as_f64("stats.percentile_rank", &values[1])?;
        let below = s.iter().filter(|&&v| v < x).count() as f64;
        let equal = s.iter().filter(|&&v| v == x).count() as f64;
        Ok(Value::Float(100.0 * (below + 0.5 * equal) / n))
    } else {
        Ok(float_array(
            xs.iter()
                .map(|&x| {
                    let below = s.iter().filter(|&&v| v < x).count() as f64;
                    let equal = s.iter().filter(|&&v| v == x).count() as f64;
                    100.0 * (below + 0.5 * equal) / n
                })
                .collect(),
        ))
    }
}

// ---------------------------------------------------------------------------
// Distributions
// ---------------------------------------------------------------------------

fn normal_params(values: &[Value], min: usize) -> Result<(f64, f64, f64)> {
    // x/p, optional mu, optional sigma — but patterns vary.
    // For pdf/cdf: (x) | (x, mu) | (x, mu, sigma)
    // For ppf: (p) | (p, mu) | (p, mu, sigma)
    expect_arity("stats.normal", values, min, min + 2)?;
    let x = as_f64("stats.normal", &values[0])?;
    let mu = if values.len() >= 2 {
        as_f64("stats.normal", &values[1])?
    } else {
        0.0
    };
    let sigma = if values.len() >= 3 {
        as_f64("stats.normal", &values[2])?
    } else {
        1.0
    };
    if sigma <= 0.0 {
        return Err(VantaError::new(
            "`stats.normal` expected sigma > 0".to_string(),
            1,
            1,
        ));
    }
    Ok((x, mu, sigma))
}

fn dist_normal_pdf(values: &[Value]) -> Result<Value> {
    let (x, mu, sigma) = normal_params(values, 1)?;
    let z = (x - mu) / sigma;
    Ok(Value::Float(normal_pdf_std(z) / sigma))
}

fn dist_normal_cdf(values: &[Value]) -> Result<Value> {
    let (x, mu, sigma) = normal_params(values, 1)?;
    Ok(Value::Float(normal_cdf_std((x - mu) / sigma)))
}

fn dist_normal_ppf(values: &[Value]) -> Result<Value> {
    let (p, mu, sigma) = normal_params(values, 1)?;
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.normal_ppf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(mu + sigma * normal_ppf_std(p)))
}

fn dist_normal_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.normal_sample", values, 0, 3)?;
    let (n, _) = if values.is_empty() {
        (1usize, 0)
    } else if values.len() == 1 {
        // Could be n or mu — treat single arg as n if int-looking large... 
        // Convention: normal_sample() | (mu, sigma) | (mu, sigma, n)
        // Also allow (n) for standard normal samples — if one int arg, treat as n.
        match &values[0] {
            Value::Number(n) if *n >= 1 => ( *n as usize, 0),
            _ => {
                // treat as mu with sigma=1, one sample
                let mu = as_f64("stats.normal_sample", &values[0])?;
                let samples = vec![mu + box_muller(rng)];
                return Ok(pack_samples(samples));
            }
        }
    } else {
        let mu = as_f64("stats.normal_sample", &values[0])?;
        let sigma = as_f64("stats.normal_sample", &values[1])?;
        if sigma <= 0.0 {
            return Err(VantaError::new(
                "`stats.normal_sample` expected sigma > 0".to_string(),
                1,
                1,
            ));
        }
        let n = if values.len() == 3 {
            let n = as_int("stats.normal_sample", &values[2])?;
            if n < 1 {
                return Err(VantaError::new(
                    "`stats.normal_sample` expected n >= 1".to_string(),
                    1,
                    1,
                ));
            }
            n as usize
        } else {
            1
        };
        let samples: Vec<f64> = (0..n).map(|_| mu + sigma * box_muller(rng)).collect();
        return Ok(pack_samples(samples));
    };
    // standard normal, n samples (from single int or empty)
    let mu = 0.0;
    let sigma = 1.0;
    let _ = (mu, sigma);
    let samples: Vec<f64> = (0..n).map(|_| box_muller(rng)).collect();
    Ok(pack_samples(samples))
}

fn dist_uniform_pdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.uniform_pdf", values, 3, 3)?;
    let x = as_f64("stats.uniform_pdf", &values[0])?;
    let a = as_f64("stats.uniform_pdf", &values[1])?;
    let b = as_f64("stats.uniform_pdf", &values[2])?;
    if b <= a {
        return Err(VantaError::new(
            "`stats.uniform_pdf` expected b > a".to_string(),
            1,
            1,
        ));
    }
    let v = if x >= a && x <= b {
        1.0 / (b - a)
    } else {
        0.0
    };
    Ok(Value::Float(v))
}

fn dist_uniform_cdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.uniform_cdf", values, 3, 3)?;
    let x = as_f64("stats.uniform_cdf", &values[0])?;
    let a = as_f64("stats.uniform_cdf", &values[1])?;
    let b = as_f64("stats.uniform_cdf", &values[2])?;
    if b <= a {
        return Err(VantaError::new(
            "`stats.uniform_cdf` expected b > a".to_string(),
            1,
            1,
        ));
    }
    let v = if x < a {
        0.0
    } else if x > b {
        1.0
    } else {
        (x - a) / (b - a)
    };
    Ok(Value::Float(v))
}

fn dist_uniform_ppf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.uniform_ppf", values, 3, 3)?;
    let p = as_f64("stats.uniform_ppf", &values[0])?;
    let a = as_f64("stats.uniform_ppf", &values[1])?;
    let b = as_f64("stats.uniform_ppf", &values[2])?;
    if b <= a {
        return Err(VantaError::new(
            "`stats.uniform_ppf` expected b > a".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.uniform_ppf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(a + p * (b - a)))
}

fn dist_uniform_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.uniform_sample", values, 2, 3)?;
    let a = as_f64("stats.uniform_sample", &values[0])?;
    let b = as_f64("stats.uniform_sample", &values[1])?;
    if b <= a {
        return Err(VantaError::new(
            "`stats.uniform_sample` expected b > a".to_string(),
            1,
            1,
        ));
    }
    let n = if values.len() == 3 {
        let n = as_int("stats.uniform_sample", &values[2])?;
        if n < 1 {
            return Err(VantaError::new(
                "`stats.uniform_sample` expected n >= 1".to_string(),
                1,
                1,
            ));
        }
        n as usize
    } else {
        1
    };
    let samples: Vec<f64> = (0..n)
        .map(|_| a + (b - a) * rng.next_f64())
        .collect();
    Ok(pack_samples(samples))
}

fn dist_expon_pdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.expon_pdf", values, 1, 2)?;
    let x = as_f64("stats.expon_pdf", &values[0])?;
    let lambda = if values.len() == 2 {
        as_f64("stats.expon_pdf", &values[1])?
    } else {
        1.0
    };
    if lambda <= 0.0 {
        return Err(VantaError::new(
            "`stats.expon_pdf` expected lambda > 0".to_string(),
            1,
            1,
        ));
    }
    let v = if x < 0.0 {
        0.0
    } else {
        lambda * (-lambda * x).exp()
    };
    Ok(Value::Float(v))
}

fn dist_expon_cdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.expon_cdf", values, 1, 2)?;
    let x = as_f64("stats.expon_cdf", &values[0])?;
    let lambda = if values.len() == 2 {
        as_f64("stats.expon_cdf", &values[1])?
    } else {
        1.0
    };
    if lambda <= 0.0 {
        return Err(VantaError::new(
            "`stats.expon_cdf` expected lambda > 0".to_string(),
            1,
            1,
        ));
    }
    let v = if x < 0.0 {
        0.0
    } else {
        1.0 - (-lambda * x).exp()
    };
    Ok(Value::Float(v))
}

fn dist_expon_ppf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.expon_ppf", values, 1, 2)?;
    let p = as_f64("stats.expon_ppf", &values[0])?;
    let lambda = if values.len() == 2 {
        as_f64("stats.expon_ppf", &values[1])?
    } else {
        1.0
    };
    if lambda <= 0.0 {
        return Err(VantaError::new(
            "`stats.expon_ppf` expected lambda > 0".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.expon_ppf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    if p == 1.0 {
        return Ok(Value::Float(f64::INFINITY));
    }
    Ok(Value::Float(-(1.0 - p).ln() / lambda))
}

fn dist_expon_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.expon_sample", values, 0, 2)?;
    let (lambda, n) = match values.len() {
        0 => (1.0, 1usize),
        1 => {
            // lambda or n
            match &values[0] {
                Value::Number(k) if *k >= 1 && (*k as f64) == (*k as f64).trunc() && *k <= 1_000_000 => {
                    // Prefer interpreting as n when integer
                    (1.0, *k as usize)
                }
                _ => (as_f64("stats.expon_sample", &values[0])?, 1),
            }
        }
        _ => {
            let lambda = as_f64("stats.expon_sample", &values[0])?;
            let n = as_int("stats.expon_sample", &values[1])?;
            if n < 1 {
                return Err(VantaError::new(
                    "`stats.expon_sample` expected n >= 1".to_string(),
                    1,
                    1,
                ));
            }
            (lambda, n as usize)
        }
    };
    if lambda <= 0.0 {
        return Err(VantaError::new(
            "`stats.expon_sample` expected lambda > 0".to_string(),
            1,
            1,
        ));
    }
    let samples: Vec<f64> = (0..n)
        .map(|_| -rng.next_f64().max(f64::EPSILON).ln() / lambda)
        .collect();
    Ok(pack_samples(samples))
}

fn dist_poisson_pmf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.poisson_pmf", values, 2, 2)?;
    let k = as_int("stats.poisson_pmf", &values[0])?;
    if k < 0 {
        return Err(VantaError::new(
            "`stats.poisson_pmf` expected k >= 0".to_string(),
            1,
            1,
        ));
    }
    let lambda = as_f64("stats.poisson_pmf", &values[1])?;
    if lambda < 0.0 {
        return Err(VantaError::new(
            "`stats.poisson_pmf` expected lambda >= 0".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(poisson_pmf(k as u64, lambda)))
}

fn dist_poisson_cdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.poisson_cdf", values, 2, 2)?;
    let k = as_int("stats.poisson_cdf", &values[0])?;
    let lambda = as_f64("stats.poisson_cdf", &values[1])?;
    if lambda < 0.0 {
        return Err(VantaError::new(
            "`stats.poisson_cdf` expected lambda >= 0".to_string(),
            1,
            1,
        ));
    }
    if k < 0 {
        return Ok(Value::Float(0.0));
    }
    let mut sum = 0.0;
    for i in 0..=k as u64 {
        sum += poisson_pmf(i, lambda);
    }
    Ok(Value::Float(sum.min(1.0)))
}

fn dist_poisson_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.poisson_sample", values, 1, 2)?;
    let lambda = as_f64("stats.poisson_sample", &values[0])?;
    if lambda < 0.0 {
        return Err(VantaError::new(
            "`stats.poisson_sample` expected lambda >= 0".to_string(),
            1,
            1,
        ));
    }
    let n = if values.len() == 2 {
        let n = as_int("stats.poisson_sample", &values[1])?;
        if n < 1 {
            return Err(VantaError::new(
                "`stats.poisson_sample` expected n >= 1".to_string(),
                1,
                1,
            ));
        }
        n as usize
    } else {
        1
    };
    // Knuth algorithm for moderate lambda
    let samples: Vec<f64> = (0..n)
        .map(|_| {
            if lambda < 30.0 {
                let l = (-lambda).exp();
                let mut k = 0u64;
                let mut p = 1.0;
                loop {
                    k += 1;
                    p *= rng.next_f64();
                    if p <= l {
                        break;
                    }
                }
                (k - 1) as f64
            } else {
                // Normal approximation with continuity for large lambda
                let z = box_muller(rng);
                (lambda + lambda.sqrt() * z).round().max(0.0)
            }
        })
        .collect();
    Ok(pack_samples(samples))
}

fn dist_binom_pmf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.binom_pmf", values, 3, 3)?;
    let k = as_int("stats.binom_pmf", &values[0])?;
    let n = as_int("stats.binom_pmf", &values[1])?;
    let p = as_f64("stats.binom_pmf", &values[2])?;
    if n < 0 || k < 0 {
        return Err(VantaError::new(
            "`stats.binom_pmf` expected k, n >= 0".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.binom_pmf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(binom_pmf(k as u64, n as u64, p)))
}

fn dist_binom_cdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.binom_cdf", values, 3, 3)?;
    let k = as_int("stats.binom_cdf", &values[0])?;
    let n = as_int("stats.binom_cdf", &values[1])?;
    let p = as_f64("stats.binom_cdf", &values[2])?;
    if n < 0 {
        return Err(VantaError::new(
            "`stats.binom_cdf` expected n >= 0".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.binom_cdf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    if k < 0 {
        return Ok(Value::Float(0.0));
    }
    let k = k.min(n) as u64;
    let mut sum = 0.0;
    for i in 0..=k {
        sum += binom_pmf(i, n as u64, p);
    }
    Ok(Value::Float(sum.min(1.0)))
}

fn dist_binom_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.binom_sample", values, 2, 3)?;
    let n_trials = as_int("stats.binom_sample", &values[0])?;
    let p = as_f64("stats.binom_sample", &values[1])?;
    if n_trials < 0 {
        return Err(VantaError::new(
            "`stats.binom_sample` expected n >= 0".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.binom_sample` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    let n = if values.len() == 3 {
        let n = as_int("stats.binom_sample", &values[2])?;
        if n < 1 {
            return Err(VantaError::new(
                "`stats.binom_sample` expected count >= 1".to_string(),
                1,
                1,
            ));
        }
        n as usize
    } else {
        1
    };
    let samples: Vec<f64> = (0..n)
        .map(|_| {
            let mut k = 0i64;
            for _ in 0..n_trials {
                if rng.next_f64() < p {
                    k += 1;
                }
            }
            k as f64
        })
        .collect();
    Ok(pack_samples(samples))
}

fn dist_t_pdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.t_pdf", values, 2, 2)?;
    let x = as_f64("stats.t_pdf", &values[0])?;
    let df = as_f64("stats.t_pdf", &values[1])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.t_pdf` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(t_pdf(x, df)))
}

fn dist_t_cdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.t_cdf", values, 2, 2)?;
    let x = as_f64("stats.t_cdf", &values[0])?;
    let df = as_f64("stats.t_cdf", &values[1])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.t_cdf` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(t_cdf(x, df)))
}

fn dist_t_ppf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.t_ppf", values, 2, 2)?;
    let p = as_f64("stats.t_ppf", &values[0])?;
    let df = as_f64("stats.t_ppf", &values[1])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.t_ppf` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.t_ppf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    if p == 0.0 {
        return Ok(Value::Float(f64::NEG_INFINITY));
    }
    if p == 1.0 {
        return Ok(Value::Float(f64::INFINITY));
    }
    // Bracket using normal approx scaled
    let z = normal_ppf_std(p);
    let lo = z - 10.0;
    let hi = z + 10.0;
    let v = invert_cdf(p, lo, hi, |t| t_cdf(t, df));
    Ok(Value::Float(v))
}

fn dist_t_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.t_sample", values, 1, 2)?;
    let df = as_f64("stats.t_sample", &values[0])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.t_sample` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    let n = if values.len() == 2 {
        let n = as_int("stats.t_sample", &values[1])?;
        if n < 1 {
            return Err(VantaError::new(
                "`stats.t_sample` expected n >= 1".to_string(),
                1,
                1,
            ));
        }
        n as usize
    } else {
        1
    };
    // t = Z / sqrt(V/df) where V ~ chi2(df)
    let samples: Vec<f64> = (0..n)
        .map(|_| {
            let z = box_muller(rng);
            let mut v = 0.0;
            // For integer df, sum of squares; else approx
            let df_i = df.floor() as i64;
            if (df - df_i as f64).abs() < 1e-12 && df_i >= 1 {
                for _ in 0..df_i {
                    let g = box_muller(rng);
                    v += g * g;
                }
            } else {
                // Wilson-Hilferty-ish: use gamma via normal for large df
                for _ in 0..(df.ceil() as i64).max(1) {
                    let g = box_muller(rng);
                    v += g * g;
                }
                v *= df / df.ceil();
            }
            z / (v / df).sqrt()
        })
        .collect();
    Ok(pack_samples(samples))
}

fn dist_chi2_pdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.chi2_pdf", values, 2, 2)?;
    let x = as_f64("stats.chi2_pdf", &values[0])?;
    let df = as_f64("stats.chi2_pdf", &values[1])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.chi2_pdf` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(chi2_pdf(x, df)))
}

fn dist_chi2_cdf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.chi2_cdf", values, 2, 2)?;
    let x = as_f64("stats.chi2_cdf", &values[0])?;
    let df = as_f64("stats.chi2_cdf", &values[1])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.chi2_cdf` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    Ok(Value::Float(chi2_cdf(x, df)))
}

fn dist_chi2_ppf(values: &[Value]) -> Result<Value> {
    expect_arity("stats.chi2_ppf", values, 2, 2)?;
    let p = as_f64("stats.chi2_ppf", &values[0])?;
    let df = as_f64("stats.chi2_ppf", &values[1])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.chi2_ppf` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(VantaError::new(
            "`stats.chi2_ppf` expected p in [0, 1]".to_string(),
            1,
            1,
        ));
    }
    if p == 0.0 {
        return Ok(Value::Float(0.0));
    }
    if p == 1.0 {
        return Ok(Value::Float(f64::INFINITY));
    }
    let hi = (df + 10.0 * (2.0 * df).sqrt() + 50.0).max(df * 4.0);
    let v = invert_cdf(p, 0.0, hi, |x| chi2_cdf(x, df));
    Ok(Value::Float(v))
}

fn dist_chi2_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("stats.chi2_sample", values, 1, 2)?;
    let df = as_f64("stats.chi2_sample", &values[0])?;
    if df <= 0.0 {
        return Err(VantaError::new(
            "`stats.chi2_sample` expected df > 0".to_string(),
            1,
            1,
        ));
    }
    let n = if values.len() == 2 {
        let n = as_int("stats.chi2_sample", &values[1])?;
        if n < 1 {
            return Err(VantaError::new(
                "`stats.chi2_sample` expected n >= 1".to_string(),
                1,
                1,
            ));
        }
        n as usize
    } else {
        1
    };
    let df_i = df.round() as i64;
    let samples: Vec<f64> = (0..n)
        .map(|_| {
            let mut v = 0.0;
            let k = df_i.max(1);
            for _ in 0..k {
                let g = box_muller(rng);
                v += g * g;
            }
            if (df - k as f64).abs() > 1e-9 {
                v *= df / k as f64;
            }
            v
        })
        .collect();
    Ok(pack_samples(samples))
}

// ---------------------------------------------------------------------------
// Hypothesis tests
// ---------------------------------------------------------------------------

fn two_sided_from_cdf(cdf_at_stat: f64) -> f64 {
    // For symmetric / general: p = 2 * min(F(s), 1-F(s))
    let p = 2.0 * cdf_at_stat.min(1.0 - cdf_at_stat);
    p.clamp(0.0, 1.0)
}

fn test_result(statistic: f64, pvalue: f64, extra: &[(&str, Value)]) -> Value {
    let mut pairs = vec![
        ("statistic", Value::Float(statistic)),
        ("pvalue", Value::Float(pvalue)),
    ];
    pairs.extend_from_slice(extra);
    object_fields(&pairs)
}

fn test_ztest(values: &[Value]) -> Result<Value> {
    // ztest(xs, mu0) | ztest(xs, mu0, sigma)
    expect_arity("stats.ztest", values, 2, 3)?;
    let xs = as_numeric_array("stats.ztest", &values[0])?;
    let mu0 = as_f64("stats.ztest", &values[1])?;
    let n = xs.len() as f64;
    if n < 1.0 {
        return Err(VantaError::new(
            "`stats.ztest` needs at least 1 observation".to_string(),
            1,
            1,
        ));
    }
    let mean = mean_slice(&xs);
    let sigma = if values.len() == 3 {
        let s = as_f64("stats.ztest", &values[2])?;
        if s <= 0.0 {
            return Err(VantaError::new(
                "`stats.ztest` expected sigma > 0".to_string(),
                1,
                1,
            ));
        }
        s
    } else {
        if n < 2.0 {
            return Err(VantaError::new(
                "`stats.ztest` needs at least 2 observations when sigma is unknown".to_string(),
                1,
                1,
            ));
        }
        variance_slice(&xs, 1.0)?.sqrt()
    };
    let z = (mean - mu0) / (sigma / n.sqrt());
    let p = two_sided_from_cdf(normal_cdf_std(z));
    Ok(test_result(
        z,
        p,
        &[
            ("mean", Value::Float(mean)),
            ("mu0", Value::Float(mu0)),
            ("n", Value::Number(xs.len() as i64)),
        ],
    ))
}

fn test_ttest(values: &[Value]) -> Result<Value> {
    // one-sample: ttest(xs) | ttest(xs, mu0)
    expect_arity("stats.ttest", values, 1, 2)?;
    let xs = as_numeric_array("stats.ttest", &values[0])?;
    let mu0 = if values.len() == 2 {
        as_f64("stats.ttest", &values[1])?
    } else {
        0.0
    };
    let n = xs.len() as f64;
    if n < 2.0 {
        return Err(VantaError::new(
            "`stats.ttest` needs at least 2 observations".to_string(),
            1,
            1,
        ));
    }
    let mean = mean_slice(&xs);
    let s = variance_slice(&xs, 1.0)?.sqrt();
    if s == 0.0 {
        return Err(VantaError::new(
            "`stats.ttest` undefined for zero-variance input".to_string(),
            1,
            1,
        ));
    }
    let df = n - 1.0;
    let t = (mean - mu0) / (s / n.sqrt());
    let p = two_sided_from_cdf(t_cdf(t, df));
    Ok(test_result(
        t,
        p,
        &[
            ("df", Value::Float(df)),
            ("mean", Value::Float(mean)),
            ("mu0", Value::Float(mu0)),
            ("n", Value::Number(xs.len() as i64)),
        ],
    ))
}

fn test_ttest_ind(values: &[Value]) -> Result<Value> {
    // Welch's t-test
    expect_arity("stats.ttest_ind", values, 2, 2)?;
    let xs = as_numeric_array("stats.ttest_ind", &values[0])?;
    let ys = as_numeric_array("stats.ttest_ind", &values[1])?;
    if xs.len() < 2 || ys.len() < 2 {
        return Err(VantaError::new(
            "`stats.ttest_ind` needs at least 2 observations per group".to_string(),
            1,
            1,
        ));
    }
    let nx = xs.len() as f64;
    let ny = ys.len() as f64;
    let mx = mean_slice(&xs);
    let my = mean_slice(&ys);
    let vx = variance_slice(&xs, 1.0)?;
    let vy = variance_slice(&ys, 1.0)?;
    let se = (vx / nx + vy / ny).sqrt();
    if se == 0.0 {
        return Err(VantaError::new(
            "`stats.ttest_ind` undefined for zero pooled variance".to_string(),
            1,
            1,
        ));
    }
    let t = (mx - my) / se;
    // Welch–Satterthwaite df
    let num = (vx / nx + vy / ny).powi(2);
    let den = (vx / nx).powi(2) / (nx - 1.0) + (vy / ny).powi(2) / (ny - 1.0);
    let df = num / den;
    let p = two_sided_from_cdf(t_cdf(t, df));
    Ok(test_result(
        t,
        p,
        &[
            ("df", Value::Float(df)),
            ("mean1", Value::Float(mx)),
            ("mean2", Value::Float(my)),
        ],
    ))
}

fn test_ttest_rel(values: &[Value]) -> Result<Value> {
    let (xs, ys) = two_arrays("stats.ttest_rel", values)?;
    if xs.len() < 2 {
        return Err(VantaError::new(
            "`stats.ttest_rel` needs at least 2 pairs".to_string(),
            1,
            1,
        ));
    }
    let diffs: Vec<f64> = xs.iter().zip(ys.iter()).map(|(a, b)| a - b).collect();
    let n = diffs.len() as f64;
    let mean = mean_slice(&diffs);
    let s = variance_slice(&diffs, 1.0)?.sqrt();
    if s == 0.0 {
        return Err(VantaError::new(
            "`stats.ttest_rel` undefined for zero-variance differences".to_string(),
            1,
            1,
        ));
    }
    let df = n - 1.0;
    let t = mean / (s / n.sqrt());
    let p = two_sided_from_cdf(t_cdf(t, df));
    Ok(test_result(
        t,
        p,
        &[
            ("df", Value::Float(df)),
            ("mean_diff", Value::Float(mean)),
            ("n", Value::Number(diffs.len() as i64)),
        ],
    ))
}

fn test_chisquare(values: &[Value]) -> Result<Value> {
    // chisquare(observed) | chisquare(observed, expected)
    expect_arity("stats.chisquare", values, 1, 2)?;
    let obs = as_numeric_array("stats.chisquare", &values[0])?;
    if obs.iter().any(|&x| x < 0.0) {
        return Err(VantaError::new(
            "`stats.chisquare` observed counts must be >= 0".to_string(),
            1,
            1,
        ));
    }
    let total: f64 = obs.iter().sum();
    if total <= 0.0 {
        return Err(VantaError::new(
            "`stats.chisquare` total of observed must be > 0".to_string(),
            1,
            1,
        ));
    }
    let exp: Vec<f64> = if values.len() == 2 {
        let e = as_numeric_array("stats.chisquare", &values[1])?;
        if e.len() != obs.len() {
            return Err(VantaError::new(
                "`stats.chisquare` observed and expected must have the same length".to_string(),
                1,
                1,
            ));
        }
        if e.iter().any(|&x| x <= 0.0) {
            return Err(VantaError::new(
                "`stats.chisquare` expected counts must be > 0".to_string(),
                1,
                1,
            ));
        }
        e
    } else {
        let e = total / obs.len() as f64;
        vec![e; obs.len()]
    };
    let mut chi2 = 0.0;
    for i in 0..obs.len() {
        let d = obs[i] - exp[i];
        chi2 += d * d / exp[i];
    }
    let df = (obs.len() - 1) as f64;
    let p = 1.0 - chi2_cdf(chi2, df);
    Ok(test_result(
        chi2,
        p.clamp(0.0, 1.0),
        &[("df", Value::Float(df))],
    ))
}

fn test_anova(values: &[Value]) -> Result<Value> {
    // anova([group1, group2, ...])
    expect_arity("stats.anova", values, 1, 1)?;
    let groups_val = match &values[0] {
        Value::Array(items) if !items.is_empty() => items,
        _ => {
            return Err(VantaError::new(
                "`stats.anova` expected a non-empty array of groups".to_string(),
                1,
                1,
            ));
        }
    };
    let mut groups: Vec<Vec<f64>> = Vec::new();
    for (i, g) in groups_val.iter().enumerate() {
        let xs = as_numeric_array(&format!("stats.anova group[{i}]"), g)?;
        if xs.is_empty() {
            return Err(VantaError::new(
                "`stats.anova` groups must be non-empty".to_string(),
                1,
                1,
            ));
        }
        groups.push(xs);
    }
    if groups.len() < 2 {
        return Err(VantaError::new(
            "`stats.anova` needs at least 2 groups".to_string(),
            1,
            1,
        ));
    }
    let k = groups.len() as f64;
    let mut all = Vec::new();
    for g in &groups {
        all.extend_from_slice(g);
    }
    let n = all.len() as f64;
    let grand = mean_slice(&all);
    let mut ss_between = 0.0;
    let mut ss_within = 0.0;
    for g in &groups {
        let ni = g.len() as f64;
        let mi = mean_slice(g);
        ss_between += ni * (mi - grand).powi(2);
        for &x in g {
            ss_within += (x - mi).powi(2);
        }
    }
    let df_between = k - 1.0;
    let df_within = n - k;
    if df_within <= 0.0 {
        return Err(VantaError::new(
            "`stats.anova` not enough observations".to_string(),
            1,
            1,
        ));
    }
    let ms_between = ss_between / df_between;
    let ms_within = ss_within / df_within;
    if ms_within == 0.0 {
        return Err(VantaError::new(
            "`stats.anova` undefined for zero within-group variance".to_string(),
            1,
            1,
        ));
    }
    let f = ms_between / ms_within;
    // F ~ (chi2_b/df_b) / (chi2_w/df_w); use incomplete beta for F CDF
    // P(F <= f) = 1 - I_{dfw/(dfw+dfb*f)}(dfw/2, dfb/2)
    let x = df_within / (df_within + df_between * f);
    let p = beta_inc(df_within / 2.0, df_between / 2.0, x);
    Ok(test_result(
        f,
        p.clamp(0.0, 1.0),
        &[
            ("df_between", Value::Float(df_between)),
            ("df_within", Value::Float(df_within)),
            ("ss_between", Value::Float(ss_between)),
            ("ss_within", Value::Float(ss_within)),
        ],
    ))
}
