use crate::error::{LxgError, LxgResult};
use crate::fixed::Fixed;
use crate::model::{BullwhipResult, SupplierInput, SupplierShareDetail, SupplyRiskResult};

fn sample_stats(series: &[Fixed], label: &str) -> LxgResult<(f64, f64, f64, f64)> {
    if series.len() < 2 {
        return Err(LxgError::new(format!(
            "{} must contain at least 2 observations",
            label
        )));
    }
    let mut vals = Vec::with_capacity(series.len());
    for &x in series {
        if x.is_negative() {
            return Err(LxgError::new(format!(
                "{} must contain non-negative values",
                label
            )));
        }
        vals.push(x.to_f64());
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let std = var.sqrt();
    let cv = if mean > 0.0 { std / mean } else { 0.0 };
    Ok((mean, std, var, cv))
}

/// Module 5.1: Bullwhip effect amplification ratio Var(orders) / Var(demand).
pub fn bullwhip_index(
    demand_series: &[Fixed],
    order_series: &[Fixed],
) -> LxgResult<BullwhipResult> {
    if demand_series.len() != order_series.len() {
        return Err(LxgError::new(
            "demand_series and order_series must have the same length",
        ));
    }
    let (d_mean, d_std, d_var, d_cv) = sample_stats(demand_series, "demand_series")?;
    let (o_mean, o_std, o_var, o_cv) = sample_stats(order_series, "order_series")?;

    if d_var <= 0.0 {
        return Err(LxgError::new(
            "demand_series variance must be strictly positive to compute bullwhip_index",
        ));
    }

    let bwi = o_var / d_var;
    let cv_ratio = if d_cv > 0.0 { o_cv / d_cv } else { 0.0 };

    let severity = if bwi < 1.0 {
        "dampened"
    } else if bwi <= 1.2 {
        "neutral"
    } else if bwi <= 2.0 {
        "moderate"
    } else {
        "severe"
    };

    Ok(BullwhipResult {
        periods: demand_series.len(),
        demand_mean: Fixed::from_f64_checked(d_mean)?.round_dp(4),
        demand_std: Fixed::from_f64_checked(d_std)?.round_dp(4),
        demand_var: Fixed::from_f64_checked(d_var)?.round_dp(4),
        demand_cv: Fixed::from_f64_checked(d_cv)?.round_dp(4),
        order_mean: Fixed::from_f64_checked(o_mean)?.round_dp(4),
        order_std: Fixed::from_f64_checked(o_std)?.round_dp(4),
        order_var: Fixed::from_f64_checked(o_var)?.round_dp(4),
        order_cv: Fixed::from_f64_checked(o_cv)?.round_dp(4),
        bullwhip_index: Fixed::from_f64_checked(bwi)?.round_dp(4),
        cv_ratio: Fixed::from_f64_checked(cv_ratio)?.round_dp(4),
        severity_band: severity.to_string(),
    })
}

/// Module 5.2: Multi-factor supplier concentration (HHI), OTIF & lead-time risk score.
pub fn supply_risk_score(suppliers: &[SupplierInput]) -> LxgResult<SupplyRiskResult> {
    if suppliers.is_empty() {
        return Err(LxgError::new("suppliers array must not be empty"));
    }

    let mut total_spend = Fixed::ZERO;
    for s in suppliers {
        if s.supplier_id.trim().is_empty() {
            return Err(LxgError::new("supplier_id must not be empty"));
        }
        if s.spend.raw() <= 0 {
            return Err(LxgError::new(format!(
                "supplier '{}' spend must be strictly positive",
                s.supplier_id
            )));
        }
        if s.otif_pct.is_negative() || s.otif_pct > Fixed::HUNDRED {
            return Err(LxgError::new(format!(
                "supplier '{}' otif_pct must be within [0, 100]",
                s.supplier_id
            )));
        }
        if s.lead_time_days.is_negative() || s.lead_time_std_days.is_negative() {
            return Err(LxgError::new(format!(
                "supplier '{}' lead times must be non-negative",
                s.supplier_id
            )));
        }
        total_spend = total_spend.checked_add(s.spend)?;
    }

    let mut details: Vec<SupplierShareDetail> = Vec::with_capacity(suppliers.len());
    let mut hhi = Fixed::ZERO;
    let mut top_share = Fixed::ZERO;
    let mut w_otif = Fixed::ZERO;
    let mut w_lt = Fixed::ZERO;
    let mut w_lt_cv = Fixed::ZERO;

    for s in suppliers {
        let share_frac = s.spend.checked_div(total_spend)?;
        let share_pct = share_frac.checked_mul(Fixed::HUNDRED)?;
        hhi = hhi.checked_add(share_pct.checked_mul(share_pct)?)?;
        if share_pct > top_share {
            top_share = share_pct;
        }
        w_otif = w_otif.checked_add(share_frac.checked_mul(s.otif_pct)?)?;
        w_lt = w_lt.checked_add(share_frac.checked_mul(s.lead_time_days)?)?;
        let lt_cv = if s.lead_time_days.raw() > 0 {
            s.lead_time_std_days.checked_div(s.lead_time_days)?
        } else {
            Fixed::ZERO
        };
        w_lt_cv = w_lt_cv.checked_add(share_frac.checked_mul(lt_cv)?)?;

        details.push(SupplierShareDetail {
            supplier_id: s.supplier_id.clone(),
            spend: s.spend.round_dp(2),
            share_pct: share_pct.round_dp(2),
            otif_pct: s.otif_pct.round_dp(2),
            lead_time_days: s.lead_time_days.round_dp(2),
            lead_time_std_days: s.lead_time_std_days.round_dp(2),
        });
    }

    // Deterministic sort: share_pct DESC, supplier_id ASC
    details.sort_by(|a, b| {
        b.share_pct
            .cmp(&a.share_pct)
            .then_with(|| a.supplier_id.cmp(&b.supplier_id))
    });

    let single_source = suppliers.len() == 1 || top_share >= Fixed::from_int(80);

    // Composite risk score [0, 100]:
    // 45% HHI concentration (HHI/10000 * 100), 35% OTIF shortfall (min(100, (100 - OTIF) * 2.5)), 20% LT variability (min(100, LT_CV * 100))
    let hhi_comp = (hhi.to_f64() / 100.0).min(100.0);
    let otif_comp = ((100.0 - w_otif.to_f64()) * 2.5).clamp(0.0, 100.0);
    let lt_comp = (w_lt_cv.to_f64() * 100.0).clamp(0.0, 100.0);
    let composite = (0.45 * hhi_comp + 0.35 * otif_comp + 0.20 * lt_comp).clamp(0.0, 100.0);

    let band = if composite < 25.0 {
        "low"
    } else if composite < 50.0 {
        "moderate"
    } else if composite < 75.0 {
        "high"
    } else {
        "critical"
    };

    Ok(SupplyRiskResult {
        supplier_count: suppliers.len(),
        total_spend: total_spend.round_dp(2),
        hhi: hhi.round_dp(2),
        top_supplier_share_pct: top_share.round_dp(2),
        single_source_flag: single_source,
        weighted_otif_pct: w_otif.round_dp(2),
        weighted_lead_time_days: w_lt.round_dp(2),
        weighted_lead_time_cv: w_lt_cv.round_dp(4),
        risk_score: Fixed::from_f64_checked(composite)?.round_dp(2),
        risk_band: band.to_string(),
        suppliers: details,
    })
}
