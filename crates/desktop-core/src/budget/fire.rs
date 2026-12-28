//! FIRE & Monte Carlo engine — exact port of `FirePanel.tsx` (including the
//! seeded `mulberry32` PRNG so simulations match the web app deterministically).

use chrono::{Datelike, NaiveDate};

use crate::budget::{format_cad, js_number, Expense, Income, Investment};
use crate::date::{js_local_date, parse_date};

#[derive(Debug, Clone, Copy)]
pub struct FireDefaults {
    pub annual_expenses: f64,
    pub annual_income: f64,
    pub annual_savings: f64,
    pub portfolio: f64,
}

pub fn compute_defaults(
    expenses: &[Expense],
    incomes: &[Income],
    investments: &[Investment],
    today: NaiveDate,
) -> FireDefaults {
    let last_year = today.year() - 1;
    let cutoff = js_local_date(today.year() - 1, today.month0() as i32, today.day());
    let sum_rolling: f64 = expenses
        .iter()
        .filter(|e| parse_date(&e.date).is_some_and(|d| d > cutoff))
        .map(|e| e.amount)
        .sum();
    let sum_for_year = |dates: Vec<&str>, amounts: Vec<f64>| -> f64 {
        dates
            .into_iter()
            .zip(amounts)
            .filter(|(d, _)| parse_date(d).is_some_and(|d| d.year() == last_year))
            .map(|(_, a)| a)
            .sum()
    };
    let annual_income = sum_for_year(
        incomes.iter().map(|i| i.date.as_str()).collect(),
        incomes.iter().map(|i| i.amount).collect(),
    );
    let annual_expenses_year = sum_for_year(
        expenses.iter().map(|e| e.date.as_str()).collect(),
        expenses.iter().map(|e| e.amount).collect(),
    );
    let portfolio: f64 = investments.iter().map(Investment::cad_value).sum();
    FireDefaults {
        annual_expenses: sum_rolling,
        annual_income,
        annual_savings: (annual_income - annual_expenses_year).max(0.0),
        portfolio,
    }
}

pub fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        0.0
    } else {
        (v * 100.0).round() / 100.0
    }
}

pub fn num_or(text: &str, fallback: f64) -> f64 {
    let n = js_number(&text.replace(',', ""));
    if n.is_finite() {
        n
    } else {
        fallback
    }
}

pub fn real_return(nominal_pct: &str, inflation_pct: &str) -> f64 {
    let nominal = num_or(nominal_pct, 0.0) / 100.0;
    let inflation = num_or(inflation_pct, 0.0) / 100.0;
    if inflation <= -1.0 {
        nominal
    } else {
        (1.0 + nominal) / (1.0 + inflation) - 1.0
    }
}

pub fn clamp_horizon(n: f64) -> i32 {
    if !n.is_finite() || n <= 0.0 {
        1
    } else {
        (n.round().clamp(1.0, 100.0)) as i32
    }
}

pub fn years_to_reach(pv: f64, fv: f64, sav: f64, r: f64) -> f64 {
    if pv >= fv {
        return 0.0;
    }
    if !fv.is_finite() {
        return f64::INFINITY;
    }
    if r == 0.0 {
        if sav <= 0.0 {
            return f64::INFINITY;
        }
        return (fv - pv) / sav;
    }
    let num = fv * r + sav;
    let den = pv * r + sav;
    if den <= 0.0 || num <= 0.0 {
        return f64::INFINITY;
    }
    let ratio = num / den;
    if ratio <= 1.0 {
        return f64::INFINITY;
    }
    ratio.ln() / (1.0 + r).ln()
}

pub fn format_years(years: f64) -> String {
    if !years.is_finite() {
        return "Never (at this savings rate)".to_string();
    }
    if years <= 0.0 {
        return "Already there".to_string();
    }
    if years < 1.0 {
        return format!("{} mo", (years * 12.0).round().max(1.0) as i64);
    }
    format!("{years:.1} yrs")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Accum,
    Withdraw,
}

#[derive(Debug, Clone, Copy)]
pub struct SimYear {
    pub year: i32,
    pub portfolio: f64,
    pub withdrawn: f64,
    pub phase: Phase,
}

pub fn simulate(
    pv: f64,
    r: f64,
    horizon_years: i32,
    contribution: f64,
    withdrawal: f64,
    switch_at: impl Fn(i32, f64) -> bool,
) -> Vec<SimYear> {
    let mut out = Vec::new();
    let mut cur = pv.max(0.0);
    let mut cum = 0.0;
    let mut phase = if switch_at(0, cur) {
        Phase::Withdraw
    } else {
        Phase::Accum
    };
    out.push(SimYear {
        year: 0,
        portfolio: cur,
        withdrawn: 0.0,
        phase,
    });
    for y in 1..=horizon_years {
        if phase == Phase::Accum {
            cur = cur * (1.0 + r) + contribution;
            if switch_at(y, cur) {
                phase = Phase::Withdraw;
            }
        } else {
            let took = withdrawal.min(cur * (1.0 + r));
            cur = cur * (1.0 + r) - took;
            cum += took;
            if cur < 0.0 {
                cur = 0.0;
            }
        }
        out.push(SimYear {
            year: y,
            portfolio: cur,
            withdrawn: cum,
            phase,
        });
    }
    out
}

pub fn first_withdraw_year(sim: &[SimYear]) -> Option<i32> {
    sim.iter()
        .skip(1)
        .find(|s| s.phase == Phase::Withdraw)
        .map(|s| s.year)
}

struct Mulberry32 {
    seed: i32,
}

impl Mulberry32 {
    fn new(seed: i32) -> Self {
        Self { seed }
    }

    fn next_f64(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(0x6d2b79f5);
        let mut t = (self.seed ^ ((self.seed as u32 >> 15) as i32)).wrapping_mul(1 | self.seed);
        t = t.wrapping_add((t ^ ((t as u32 >> 7) as i32)).wrapping_mul(61 | t)) ^ t;
        let t = t ^ (t as u32 >> 14) as i32;
        let unsigned = t as u32 as f64;
        unsigned / 4_294_967_296.0
    }
}

fn normal_random(rng: &mut Mulberry32) -> f64 {
    let u1 = rng.next_f64();
    let u2 = rng.next_f64();
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

fn pct_value(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = p * (sorted.len() - 1) as f64;
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    let lo_val = sorted.get(lo).copied().unwrap_or(0.0);
    if lo == hi {
        lo_val
    } else {
        lo_val + (sorted.get(hi).copied().unwrap_or(0.0) - lo_val) * (idx - lo as f64)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct McPercentile {
    pub year: i32,
    pub p1: f64,
    pub p2: f64,
    pub p3: f64,
    pub p4: f64,
    pub p5: f64,
    pub p10: f64,
    pub p25: f64,
    pub p50: f64,
}

#[derive(Debug, Clone)]
pub struct MonteCarloResult {
    pub success_rate: f64,
    pub median_end: f64,
    pub p10_end: f64,
    pub p5_end: f64,
    pub p4_end: f64,
    pub p3_end: f64,
    pub p2_end: f64,
    pub p1_end: f64,
    pub median_retire_portfolio: f64,
    pub effective_withdrawal_rate: f64,
    pub percentiles: Vec<McPercentile>,
}

pub struct McInput {
    pub start_portfolio: f64,
    pub accumulation_years: i32,
    pub annual_contribution: f64,
    pub coast_years: i32,
    pub annual_withdrawal: f64,
    pub real_return: f64,
    pub real_std_dev: f64,
    pub horizon_years: i32,
    pub num_sims: usize,
}

pub fn monte_carlo_simulate(mc: &McInput) -> Option<MonteCarloResult> {
    if mc.start_portfolio <= 0.0
        || mc.annual_withdrawal <= 0.0
        || mc.horizon_years <= 0
        || mc.num_sims == 0
    {
        return None;
    }
    let horizon = mc.horizon_years;
    let accum_end = mc.accumulation_years.clamp(0, horizon);
    let coast_end = (accum_end + mc.coast_years.max(0)).min(horizon);
    let arithmetic_return = mc.real_return + 0.5 * mc.real_std_dev * mc.real_std_dev;
    let mut rng = Mulberry32::new(42);
    let mut all_paths: Vec<Vec<f64>> = Vec::with_capacity(mc.num_sims);
    let mut successes = 0usize;

    for _ in 0..mc.num_sims {
        let mut path = Vec::with_capacity(horizon as usize + 1);
        let mut portfolio = mc.start_portfolio;
        let mut survived = true;
        path.push(portfolio);
        for y in 1..=horizon {
            let ret = arithmetic_return + mc.real_std_dev * normal_random(&mut rng);
            if y <= accum_end {
                portfolio = portfolio * (1.0 + ret) + mc.annual_contribution;
                if portfolio < 0.0 {
                    portfolio = 0.0;
                }
            } else if y <= coast_end {
                portfolio *= 1.0 + ret;
                if portfolio < 0.0 {
                    portfolio = 0.0;
                }
            } else {
                portfolio = portfolio * (1.0 + ret) - mc.annual_withdrawal;
                if portfolio <= 0.0 {
                    portfolio = 0.0;
                    survived = false;
                }
            }
            path.push(portfolio);
        }
        if survived {
            successes += 1;
        }
        all_paths.push(path);
    }

    let mut percentiles = Vec::with_capacity(horizon as usize + 1);
    for y in 0..=horizon {
        let mut vals: Vec<f64> = all_paths.iter().map(|p| p[y as usize]).collect();
        vals.sort_by(f64::total_cmp);
        percentiles.push(McPercentile {
            year: y,
            p1: pct_value(&vals, 0.01),
            p2: pct_value(&vals, 0.02),
            p3: pct_value(&vals, 0.03),
            p4: pct_value(&vals, 0.04),
            p5: pct_value(&vals, 0.05),
            p10: pct_value(&vals, 0.1),
            p25: pct_value(&vals, 0.25),
            p50: pct_value(&vals, 0.5),
        });
    }

    let mut end_vals: Vec<f64> = all_paths.iter().map(|p| p[horizon as usize]).collect();
    end_vals.sort_by(f64::total_cmp);
    let mut retire_vals: Vec<f64> = all_paths.iter().map(|p| p[coast_end as usize]).collect();
    retire_vals.sort_by(f64::total_cmp);
    let median_retire = pct_value(&retire_vals, 0.5);

    Some(MonteCarloResult {
        success_rate: successes as f64 / mc.num_sims as f64,
        median_end: pct_value(&end_vals, 0.5),
        p10_end: pct_value(&end_vals, 0.1),
        p5_end: pct_value(&end_vals, 0.05),
        p4_end: pct_value(&end_vals, 0.04),
        p3_end: pct_value(&end_vals, 0.03),
        p2_end: pct_value(&end_vals, 0.02),
        p1_end: pct_value(&end_vals, 0.01),
        median_retire_portfolio: median_retire,
        effective_withdrawal_rate: if median_retire > 0.0 {
            mc.annual_withdrawal / median_retire
        } else {
            0.0
        },
        percentiles,
    })
}

pub fn format_cad_or_dash(v: f64) -> String {
    format_cad(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mulberry32_matches_js() {
        let mut rng = Mulberry32::new(42);
        let expected = [
            0.6011037519201636,
            0.44829055899754167,
            0.8524657934904099,
            0.6697340414393693,
            0.17481389874592423,
        ];
        for e in expected {
            assert!((rng.next_f64() - e).abs() < 1e-15);
        }
    }

    #[test]
    fn mc_deterministic_and_formats() {
        let mc = McInput {
            start_portfolio: 500_000.0,
            accumulation_years: 5,
            annual_contribution: 60_000.0,
            coast_years: 5,
            annual_withdrawal: 50_000.0,
            real_return: real_return("7", "2.5"),
            real_std_dev: 0.12,
            horizon_years: 50,
            num_sims: 1000,
        };
        let a = monte_carlo_simulate(&mc).unwrap();
        let b = monte_carlo_simulate(&mc).unwrap();
        assert!((a.median_end - b.median_end).abs() < 1e-6);
        assert_eq!(format_cad(1234.5), "$1,234.50");
        assert_eq!(format_cad(-45.67), "-$45.67");
        assert_eq!(super::super::format_cad_compact(1_500_000.0), "$1.5M");
        assert_eq!(super::super::format_cad_compact(1234.5), "$1.2K");
        assert_eq!(format_years(0.25), "3 mo");
    }
}
