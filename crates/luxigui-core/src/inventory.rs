use crate::error::{LxgError, LxgResult};
use crate::fixed::Fixed;
use crate::model::{EoqResult, RopPolicyInput, RopPolicyResult, SafetyStockResult};

/// Peter Acklam's rational approximation for the inverse standard normal CDF.
/// Max relative error < 1.15e-9 over (0, 1).
pub fn norm_inv(p: f64) -> LxgResult<f64> {
    if !(p > 0.5 && p <= 0.9999) {
        return Err(LxgError::new(
            "service_level must be strictly greater than 0.5 and at most 0.9999",
        ));
    }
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
        1.615858368580409e+02,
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
    const P_HIGH: f64 = 1.0 - 0.02425;

    let z = if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    Ok(z)
}

fn std_normal_pdf(z: f64) -> f64 {
    (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// Module 1.1: Exact safety stock & reorder point under stochastic demand & lead time.
pub fn safety_stock(
    demand_mean: Fixed,
    demand_std: Fixed,
    lead_time_days: Fixed,
    lead_time_std: Fixed,
    service_level: Fixed,
) -> LxgResult<SafetyStockResult> {
    if demand_mean.is_negative() {
        return Err(LxgError::new("demand_mean must be non-negative"));
    }
    if demand_std.is_negative() {
        return Err(LxgError::new("demand_std must be non-negative"));
    }
    if lead_time_days.is_negative() {
        return Err(LxgError::new("lead_time_days must be non-negative"));
    }
    if lead_time_std.is_negative() {
        return Err(LxgError::new("lead_time_std must be non-negative"));
    }

    let sl = service_level.to_f64();
    let z = norm_inv(sl)?;

    let d = demand_mean.to_f64();
    let sd = demand_std.to_f64();
    let l = lead_time_days.to_f64();
    let slt = lead_time_std.to_f64();

    let combined_var = l * sd * sd + d * d * slt * slt;
    let combined_std = combined_var.sqrt();
    let ss = z * combined_std;

    let ltd = demand_mean.checked_mul(lead_time_days)?;
    let ss_fixed = Fixed::from_f64_checked(ss)?;
    let rop_fixed = ltd.checked_add(ss_fixed)?;
    let z_fixed = Fixed::from_f64_checked(z)?;
    let combined_std_fixed = Fixed::from_f64_checked(combined_std)?;

    let risk_pct = Fixed::ONE
        .checked_sub(service_level)?
        .checked_mul(Fixed::HUNDRED)?;

    // Standard normal loss function L(z) = phi(z) - z * (1 - Phi(z))
    let loss_z = (std_normal_pdf(z) - z * (1.0 - sl)).max(0.0);
    let expected_shortage = Fixed::from_f64_checked(combined_std * loss_z)?;

    Ok(SafetyStockResult {
        service_level,
        z_score: z_fixed.round_dp(4),
        lead_time_demand: ltd.round_dp(4),
        combined_std: combined_std_fixed.round_dp(4),
        safety_stock: ss_fixed.round_dp(4),
        reorder_point: rop_fixed.round_dp(4),
        stockout_risk_pct: risk_pct.round_dp(4),
        expected_shortage_per_cycle: expected_shortage.round_dp(4),
    })
}

/// Module 1.2: Economic Order Quantity (Wilson EOQ) & annual cost breakdown.
pub fn eoq(
    annual_demand: Fixed,
    ordering_cost: Fixed,
    holding_cost_per_unit: Fixed,
    unit_price: Fixed,
) -> LxgResult<EoqResult> {
    if annual_demand.raw() <= 0 {
        return Err(LxgError::new("annual_demand must be strictly positive"));
    }
    if ordering_cost.raw() <= 0 {
        return Err(LxgError::new("ordering_cost must be strictly positive"));
    }
    if holding_cost_per_unit.raw() <= 0 {
        return Err(LxgError::new("holding_cost_per_unit must be strictly positive"));
    }
    if unit_price.is_negative() {
        return Err(LxgError::new("unit_price must be non-negative"));
    }

    let d = annual_demand.to_f64();
    let s = ordering_cost.to_f64();
    let h = holding_cost_per_unit.to_f64();

    let eoq_val = ((2.0 * d * s) / h).sqrt();
    let eoq_fixed = Fixed::from_f64_checked(eoq_val)?;
    let orders_per_year = annual_demand.checked_div(eoq_fixed)?;
    let cycle_days = Fixed::from_int(365).checked_div(orders_per_year)?;

    let annual_ordering = orders_per_year.checked_mul(ordering_cost)?;
    let half_eoq = eoq_fixed.checked_div(Fixed::from_int(2))?;
    let annual_holding = half_eoq.checked_mul(holding_cost_per_unit)?;
    let annual_logistics = annual_ordering.checked_add(annual_holding)?;
    let annual_purchase = annual_demand.checked_mul(unit_price)?;
    let annual_total = annual_purchase.checked_add(annual_logistics)?;

    let holding_rate_pct = if unit_price.raw() > 0 {
        holding_cost_per_unit
            .checked_div(unit_price)?
            .checked_mul(Fixed::HUNDRED)?
    } else {
        Fixed::ZERO
    };

    Ok(EoqResult {
        annual_demand,
        ordering_cost,
        holding_cost_per_unit,
        unit_price,
        eoq: eoq_fixed.round_dp(4),
        orders_per_year: orders_per_year.round_dp(4),
        cycle_days: cycle_days.round_dp(2),
        annual_ordering_cost: annual_ordering.round_dp(2),
        annual_holding_cost: annual_holding.round_dp(2),
        annual_logistics_cost: annual_logistics.round_dp(2),
        annual_purchase_cost: annual_purchase.round_dp(2),
        annual_total_cost: annual_total.round_dp(2),
        holding_rate_pct: holding_rate_pct.round_dp(2),
    })
}

/// Module 1.3: SKU replenishment policy engine supporting (s, Q) and (R, S).
pub fn rop_policy(input: &RopPolicyInput) -> LxgResult<RopPolicyResult> {
    if input.sku.trim().is_empty() {
        return Err(LxgError::new("sku must not be empty"));
    }
    if input.on_hand.is_negative() || input.on_order.is_negative() || input.allocated.is_negative() {
        return Err(LxgError::new("on_hand, on_order, and allocated must be non-negative"));
    }
    let policy_norm = input.policy_type.trim().to_ascii_uppercase();
    if policy_norm != "SQ" && policy_norm != "RS" {
        return Err(LxgError::new(format!(
            "unsupported policy_type '{}': expected 'sQ' or 'RS'",
            input.policy_type
        )));
    }

    let net_pos = input
        .on_hand
        .checked_add(input.on_order)?
        .checked_sub(input.allocated)?;

    let review_days = if policy_norm == "RS" {
        let r = input.review_period_days.ok_or_else(|| {
            LxgError::new("review_period_days is required for (R, S) periodic review policy")
        })?;
        if r.raw() <= 0 {
            return Err(LxgError::new("review_period_days must be strictly positive"));
        }
        r
    } else {
        Fixed::ZERO
    };

    let protection_days = input.lead_time_days.checked_add(review_days)?;
    let ss_res = safety_stock(
        input.demand_mean,
        input.demand_std,
        protection_days,
        input.lead_time_std,
        input.service_level,
    )?;

    let (triggered, raw_qty, order_up_to, canonical_policy) = if policy_norm == "SQ" {
        let trig = net_pos <= ss_res.reorder_point;
        let q = if trig {
            if let Some(fixed_q) = input.order_qty {
                if fixed_q.raw() <= 0 {
                    return Err(LxgError::new("order_qty must be strictly positive"));
                }
                let deficit = ss_res.reorder_point.checked_sub(net_pos)?;
                fixed_q.max(deficit)
            } else {
                ss_res.reorder_point.checked_sub(net_pos)?.max(Fixed::ZERO)
            }
        } else {
            Fixed::ZERO
        };
        (trig, q, None, "sQ".to_string())
    } else {
        let s_level = ss_res.reorder_point;
        let trig = net_pos < s_level;
        let q = if trig {
            s_level.checked_sub(net_pos)?
        } else {
            Fixed::ZERO
        };
        (trig, q, Some(s_level), "RS".to_string())
    };

    let mut rec_qty = raw_qty;
    if triggered && rec_qty.raw() > 0 {
        if let Some(moq) = input.min_order_qty {
            if moq.is_negative() {
                return Err(LxgError::new("min_order_qty must be non-negative"));
            }
            if rec_qty < moq {
                rec_qty = moq;
            }
        }
        if let Some(mult) = input.lot_multiple {
            rec_qty = rec_qty.ceil_to_multiple(mult)?;
        }
    }

    let post_pos = net_pos.checked_add(rec_qty)?;

    Ok(RopPolicyResult {
        sku: input.sku.clone(),
        policy_type: canonical_policy,
        net_inventory_position: net_pos.round_dp(4),
        protection_period_days: protection_days.round_dp(4),
        z_score: ss_res.z_score,
        safety_stock: ss_res.safety_stock,
        reorder_point: ss_res.reorder_point,
        order_up_to_level: order_up_to,
        order_triggered: triggered,
        recommended_order_qty: rec_qty.round_dp(4),
        post_order_position: post_pos.round_dp(4),
    })
}
