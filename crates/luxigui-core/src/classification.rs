use crate::error::{LxgError, LxgResult};
use crate::fixed::Fixed;
use crate::model::{
    AbcXyzCellSummary, AbcXyzItemInput, AbcXyzItemResult, AbcXyzResult, AgingBucketResult,
    InventoryAgingResult, InventoryLotInput, LotAgingDetail, TurnoverMetricsResult,
};
use std::collections::BTreeMap;

/// Parse ISO-8601 YYYY-MM-DD into days since 1970-01-01 using Howard Hinnant's civil algorithm.
pub fn parse_iso_date_days(s: &str) -> LxgResult<i64> {
    let trimmed = s.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return Err(LxgError::new(format!(
            "invalid ISO date '{}': expected YYYY-MM-DD",
            trimmed
        )));
    }
    let y: i64 = parts[0]
        .parse()
        .map_err(|_| LxgError::new(format!("invalid year in date '{}'", trimmed)))?;
    let m: u32 = parts[1]
        .parse()
        .map_err(|_| LxgError::new(format!("invalid month in date '{}'", trimmed)))?;
    let d: u32 = parts[2]
        .parse()
        .map_err(|_| LxgError::new(format!("invalid day in date '{}'", trimmed)))?;

    if !(1..=12).contains(&m) {
        return Err(LxgError::new(format!("invalid month in date '{}'", trimmed)));
    }
    let is_leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => unreachable!(),
    };
    if d < 1 || d > max_d {
        return Err(LxgError::new(format!("invalid day in date '{}'", trimmed)));
    }

    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let m_u = m as u64;
    let d_u = d as u64;
    let doy = (153 * (if m_u > 2 { m_u - 3 } else { m_u + 9 }) + 2) / 5 + d_u - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Ok(era * 146097 + doe as i64 - 719468)
}

fn cell_policy(cell: &str) -> &'static str {
    match cell {
        "AX" => "JIT_auto_replenish_low_buffer",
        "AY" => "Dynamic_ROP_frequent_review",
        "AZ" => "Make_to_order_or_executive_buffer",
        "BX" => "Automated_EOQ_periodic",
        "BY" => "Standard_ROP_safety_stock",
        "BZ" => "Selective_stock_or_vendor_managed",
        "CX" => "Bulk_min_max_low_touch",
        "CY" => "Simple_two_bin_replenish",
        "CZ" => "Order_on_demand_or_rationalize",
        _ => "Standard_review",
    }
}

/// Module 2.1: Pareto ABC (80/95/100) × XYZ (CV <= 0.5 / <= 1.0 / > 1.0) classification.
pub fn abc_xyz(items: &[AbcXyzItemInput]) -> LxgResult<AbcXyzResult> {
    if items.is_empty() {
        return Err(LxgError::new("items array must not be empty"));
    }

    let mut enriched: Vec<(String, Fixed, Fixed, Fixed)> = Vec::with_capacity(items.len());
    let mut total_val = Fixed::ZERO;

    for it in items {
        if it.sku.trim().is_empty() {
            return Err(LxgError::new("sku must not be empty"));
        }
        if it.demand_mean.is_negative() || it.demand_std.is_negative() {
            return Err(LxgError::new("demand_mean and demand_std must be non-negative"));
        }
        let val = if let Some(v) = it.annual_value {
            if v.is_negative() {
                return Err(LxgError::new("annual_value must be non-negative"));
            }
            v
        } else if let (Some(q), Some(c)) = (it.annual_qty, it.unit_cost) {
            if q.is_negative() || c.is_negative() {
                return Err(LxgError::new("annual_qty and unit_cost must be non-negative"));
            }
            q.checked_mul(c)?
        } else {
            return Err(LxgError::new(
                "each item requires annual_value or both annual_qty and unit_cost",
            ));
        };
        total_val = total_val.checked_add(val)?;
        enriched.push((it.sku.clone(), val, it.demand_mean, it.demand_std));
    }

    if total_val.raw() <= 0 {
        return Err(LxgError::new("total annual_value must be strictly positive"));
    }

    // Deterministic sort: annual_value DESC, sku ASC
    enriched.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut matrix: BTreeMap<String, AbcXyzCellSummary> = BTreeMap::new();
    for a in ["A", "B", "C"] {
        for x in ["X", "Y", "Z"] {
            let key = format!("{}{}", a, x);
            matrix.insert(
                key,
                AbcXyzCellSummary {
                    count: 0,
                    total_value: Fixed::ZERO,
                    value_share_pct: Fixed::ZERO,
                },
            );
        }
    }

    let eighty = Fixed::from_int(80);
    let ninety_five = Fixed::from_int(95);
    let half = Fixed::parse_str("0.5")?;

    let mut cum_val = Fixed::ZERO;
    let mut results = Vec::with_capacity(enriched.len());

    for (sku, val, d_mean, d_std) in enriched {
        let prev_cum_pct = cum_val.checked_div(total_val)?.checked_mul(Fixed::HUNDRED)?;
        cum_val = cum_val.checked_add(val)?;
        let share_pct = val.checked_div(total_val)?.checked_mul(Fixed::HUNDRED)?;
        let cum_pct = cum_val.checked_div(total_val)?.checked_mul(Fixed::HUNDRED)?;

        let abc = if prev_cum_pct < eighty {
            "A"
        } else if prev_cum_pct < ninety_five {
            "B"
        } else {
            "C"
        };

        let cv = if d_mean.raw() > 0 {
            d_std.checked_div(d_mean)?
        } else {
            Fixed::ZERO
        };

        let xyz = if cv <= half {
            "X"
        } else if cv <= Fixed::ONE {
            "Y"
        } else {
            "Z"
        };

        let cell = format!("{}{}", abc, xyz);
        if let Some(entry) = matrix.get_mut(&cell) {
            entry.count += 1;
            entry.total_value = entry.total_value.checked_add(val)?;
        }

        results.push(AbcXyzItemResult {
            sku,
            annual_value: val.round_dp(2),
            value_share_pct: share_pct.round_dp(2),
            cumulative_share_pct: cum_pct.round_dp(2),
            cv: cv.round_dp(4),
            abc_class: abc.to_string(),
            xyz_class: xyz.to_string(),
            recommended_policy: cell_policy(&cell).to_string(),
            cell,
        });
    }

    for entry in matrix.values_mut() {
        entry.value_share_pct = entry
            .total_value
            .checked_div(total_val)?
            .checked_mul(Fixed::HUNDRED)?
            .round_dp(2);
        entry.total_value = entry.total_value.round_dp(2);
    }

    Ok(AbcXyzResult {
        total_skus: results.len(),
        total_annual_value: total_val.round_dp(2),
        items: results,
        matrix,
    })
}

/// Module 2.2: FIFO/FEFO inventory lot aging across customizable day buckets.
pub fn inventory_aging(
    lots: &[InventoryLotInput],
    as_of_date: &str,
    buckets_days: &[i64],
) -> LxgResult<InventoryAgingResult> {
    let as_of_days = parse_iso_date_days(as_of_date)?;
    if buckets_days.is_empty() {
        return Err(LxgError::new("buckets_days must not be empty"));
    }
    let mut prev = 0_i64;
    for &b in buckets_days {
        if b <= prev {
            return Err(LxgError::new(
                "buckets_days must be strictly increasing positive integers",
            ));
        }
        prev = b;
    }

    // Build bucket labels
    let mut bucket_labels: Vec<String> = Vec::with_capacity(buckets_days.len() + 1);
    let mut low = 0_i64;
    for &b in buckets_days {
        bucket_labels.push(format!("{}-{}", low, b));
        low = b + 1;
    }
    let last_b = *buckets_days.last().unwrap();
    bucket_labels.push(format!("{}+", last_b));

    let slow_threshold = if buckets_days.len() >= 2 {
        buckets_days[buckets_days.len() - 2]
    } else {
        last_b
    };

    let mut b_counts = vec![0_usize; bucket_labels.len()];
    let mut b_qty = vec![Fixed::ZERO; bucket_labels.len()];
    let mut b_val = vec![Fixed::ZERO; bucket_labels.len()];

    let mut total_qty = Fixed::ZERO;
    let mut total_val = Fixed::ZERO;
    let mut weighted_age_num = Fixed::ZERO;
    let mut slow_moving_val = Fixed::ZERO;
    let mut obsolete_val = Fixed::ZERO;
    let mut expired_val = Fixed::ZERO;
    let mut expiring_30d_val = Fixed::ZERO;
    let mut details: Vec<LotAgingDetail> = Vec::with_capacity(lots.len());

    for lot in lots {
        if lot.qty.is_negative() || lot.unit_cost.is_negative() {
            return Err(LxgError::new("lot qty and unit_cost must be non-negative"));
        }
        let rec_days = parse_iso_date_days(&lot.received_date)?;
        if rec_days > as_of_days {
            return Err(LxgError::new(format!(
                "lot '{}' received_date {} is after as_of_date {}",
                lot.lot_id, lot.received_date, as_of_date
            )));
        }
        let age = as_of_days - rec_days;
        let val = lot.qty.checked_mul(lot.unit_cost)?;

        let mut b_idx = buckets_days.len();
        for (i, &upper) in buckets_days.iter().enumerate() {
            if age <= upper {
                b_idx = i;
                break;
            }
        }

        b_counts[b_idx] += 1;
        b_qty[b_idx] = b_qty[b_idx].checked_add(lot.qty)?;
        b_val[b_idx] = b_val[b_idx].checked_add(val)?;

        total_qty = total_qty.checked_add(lot.qty)?;
        total_val = total_val.checked_add(val)?;
        weighted_age_num = weighted_age_num.checked_add(val.checked_mul(Fixed::from_int(age))?)?;

        if age > last_b {
            obsolete_val = obsolete_val.checked_add(val)?;
        }
        if age > slow_threshold {
            slow_moving_val = slow_moving_val.checked_add(val)?;
        }

        let (days_to_expiry, expiry_status) = if let Some(ref exp_str) = lot.expiry_date {
            let exp_days = parse_iso_date_days(exp_str)?;
            let dte = exp_days - as_of_days;
            if dte < 0 {
                expired_val = expired_val.checked_add(val)?;
                (Some(dte), "expired".to_string())
            } else if dte <= 30 {
                expiring_30d_val = expiring_30d_val.checked_add(val)?;
                (Some(dte), "expiring_soon".to_string())
            } else {
                (Some(dte), "fresh".to_string())
            }
        } else {
            (None, "non_perishable".to_string())
        };

        details.push(LotAgingDetail {
            lot_id: lot.lot_id.clone(),
            sku: lot.sku.clone(),
            age_days: age,
            bucket: bucket_labels[b_idx].clone(),
            qty: lot.qty.round_dp(4),
            value: val.round_dp(2),
            days_to_expiry,
            expiry_status,
        });
    }

    // FEFO then FIFO deterministic sort: earliest expiry first (None last), then oldest age desc, then lot_id asc
    details.sort_by(|a, b| {
        let a_exp = a.days_to_expiry.unwrap_or(i64::MAX);
        let b_exp = b.days_to_expiry.unwrap_or(i64::MAX);
        a_exp
            .cmp(&b_exp)
            .then_with(|| b.age_days.cmp(&a.age_days))
            .then_with(|| a.lot_id.cmp(&b.lot_id))
    });

    let weighted_avg_age = if total_val.raw() > 0 {
        weighted_age_num.checked_div(total_val)?
    } else {
        Fixed::ZERO
    };

    let mut buckets = Vec::with_capacity(bucket_labels.len());
    for i in 0..bucket_labels.len() {
        let share = if total_val.raw() > 0 {
            b_val[i]
                .checked_div(total_val)?
                .checked_mul(Fixed::HUNDRED)?
        } else {
            Fixed::ZERO
        };
        buckets.push(AgingBucketResult {
            bucket: bucket_labels[i].clone(),
            lot_count: b_counts[i],
            total_qty: b_qty[i].round_dp(4),
            total_value: b_val[i].round_dp(2),
            value_share_pct: share.round_dp(2),
        });
    }

    Ok(InventoryAgingResult {
        as_of_date: as_of_date.trim().to_string(),
        total_lots: lots.len(),
        total_qty: total_qty.round_dp(4),
        total_value: total_val.round_dp(2),
        weighted_avg_age_days: weighted_avg_age.round_dp(2),
        slow_moving_value: slow_moving_val.round_dp(2),
        obsolete_value: obsolete_val.round_dp(2),
        expired_value: expired_val.round_dp(2),
        expiring_30d_value: expiring_30d_val.round_dp(2),
        buckets,
        lots: details,
    })
}

/// Module 2.3: Inventory turnover, DIO, and GMROI helper.
pub fn turnover_metrics(
    cogs: Fixed,
    avg_inventory: Fixed,
    period_days: Fixed,
) -> LxgResult<TurnoverMetricsResult> {
    if cogs.is_negative() {
        return Err(LxgError::new("cogs must be non-negative"));
    }
    if avg_inventory.raw() <= 0 {
        return Err(LxgError::new("avg_inventory must be strictly positive"));
    }
    if period_days.raw() <= 0 {
        return Err(LxgError::new("period_days must be strictly positive"));
    }

    let turns = cogs.checked_div(avg_inventory)?;
    let ann_factor = Fixed::from_int(365).checked_div(period_days)?;
    let ann_turns = turns.checked_mul(ann_factor)?;

    let (dio, ann_dio, inv_to_cogs) = if cogs.raw() > 0 {
        let d = avg_inventory.checked_div(cogs)?.checked_mul(period_days)?;
        let ad = Fixed::from_int(365).checked_div(ann_turns)?;
        let ratio = avg_inventory.checked_div(cogs)?;
        (d, ad, ratio)
    } else {
        (Fixed::ZERO, Fixed::ZERO, Fixed::ZERO)
    };

    let gmroi_per_1pct = ann_turns.checked_div(Fixed::HUNDRED)?;

    Ok(TurnoverMetricsResult {
        cogs,
        avg_inventory,
        period_days,
        turnover_ratio: turns.round_dp(4),
        annualized_turns: ann_turns.round_dp(4),
        dio_days: dio.round_dp(2),
        annualized_dio_days: ann_dio.round_dp(2),
        gmroi_per_1pct_margin: gmroi_per_1pct.round_dp(4),
        inventory_to_cogs_ratio: inv_to_cogs.round_dp(4),
    })
}
