use crate::classification::parse_iso_date_days;
use crate::error::{LxgError, LxgResult};
use crate::fixed::{Fixed, SCALE};
use crate::model::{
    OrderAllocationResult, RebalanceResult, ShortageAllocResult, ShortageOrderInput,
    TransferCostInput, TransferLeg, WarehousePostState, WarehouseStateInput,
};
use std::collections::{BTreeMap, HashMap};

/// Module 3.1: Deterministic min-cost lateral transshipment across warehouses.
/// Strictly conserves total network inventory using exact i128 arithmetic.
pub fn rebalance_warehouses(
    warehouses: &[WarehouseStateInput],
    transfer_costs: &[TransferCostInput],
) -> LxgResult<RebalanceResult> {
    if warehouses.is_empty() {
        return Err(LxgError::new("warehouses array must not be empty"));
    }

    let mut wh_map: BTreeMap<String, (Fixed, Fixed, Fixed)> = BTreeMap::new();
    let mut pre_total = Fixed::ZERO;
    let mut total_min_stock = Fixed::ZERO;
    let mut pre_deficit = Fixed::ZERO;

    for w in warehouses {
        if w.warehouse_id.trim().is_empty() {
            return Err(LxgError::new("warehouse_id must not be empty"));
        }
        if w.on_hand.is_negative() || w.min_stock.is_negative() || w.target_stock.is_negative() {
            return Err(LxgError::new(
                "on_hand, min_stock, and target_stock must be non-negative",
            ));
        }
        if w.target_stock < w.min_stock {
            return Err(LxgError::new(format!(
                "warehouse '{}': target_stock cannot be less than min_stock",
                w.warehouse_id
            )));
        }
        if wh_map
            .insert(
                w.warehouse_id.clone(),
                (w.on_hand, w.min_stock, w.target_stock),
            )
            .is_some()
        {
            return Err(LxgError::new(format!(
                "duplicate warehouse_id '{}'",
                w.warehouse_id
            )));
        }
        pre_total = pre_total.checked_add(w.on_hand)?;
        total_min_stock = total_min_stock.checked_add(w.min_stock)?;
        if w.on_hand < w.min_stock {
            pre_deficit = pre_deficit.checked_add(w.min_stock.checked_sub(w.on_hand)?)?;
        }
    }

    let mut lanes: Vec<(Fixed, String, String, Option<Fixed>)> =
        Vec::with_capacity(transfer_costs.len());
    for tc in transfer_costs {
        if tc.unit_cost.is_negative() {
            return Err(LxgError::new("transfer unit_cost must be non-negative"));
        }
        if let Some(mx) = tc.max_qty {
            if mx.is_negative() {
                return Err(LxgError::new("transfer max_qty must be non-negative"));
            }
        }
        if tc.from_wh == tc.to_wh {
            continue;
        }
        if !wh_map.contains_key(&tc.from_wh) || !wh_map.contains_key(&tc.to_wh) {
            return Err(LxgError::new(format!(
                "transfer lane '{} -> {}' references unknown warehouse",
                tc.from_wh, tc.to_wh
            )));
        }
        lanes.push((
            tc.unit_cost,
            tc.from_wh.clone(),
            tc.to_wh.clone(),
            tc.max_qty,
        ));
    }

    // Deterministic min-cost lane ordering
    lanes.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let mut surplus: HashMap<String, Fixed> = HashMap::new();
    let mut deficit: HashMap<String, Fixed> = HashMap::new();
    let mut post_hand: BTreeMap<String, Fixed> = BTreeMap::new();

    for (id, &(oh, min_s, tgt_s)) in &wh_map {
        post_hand.insert(id.clone(), oh);
        let sup = if oh > tgt_s {
            oh.checked_sub(tgt_s)?
        } else {
            Fixed::ZERO
        };
        let def = if oh < min_s {
            min_s.checked_sub(oh)?
        } else {
            Fixed::ZERO
        };
        surplus.insert(id.clone(), sup);
        deficit.insert(id.clone(), def);
    }

    let mut transfers: Vec<TransferLeg> = Vec::new();
    let mut total_transferred = Fixed::ZERO;
    let mut total_cost = Fixed::ZERO;

    for (unit_cost, from_wh, to_wh, max_qty) in lanes {
        let sup = *surplus.get(&from_wh).unwrap_or(&Fixed::ZERO);
        let def = *deficit.get(&to_wh).unwrap_or(&Fixed::ZERO);
        if sup.raw() <= 0 || def.raw() <= 0 {
            continue;
        }
        let mut qty = sup.min(def);
        if let Some(cap) = max_qty {
            qty = qty.min(cap);
        }
        if qty.raw() <= 0 {
            continue;
        }

        let leg_cost = qty.checked_mul(unit_cost)?;
        *surplus.get_mut(&from_wh).unwrap() = sup.checked_sub(qty)?;
        *deficit.get_mut(&to_wh).unwrap() = def.checked_sub(qty)?;
        *post_hand.get_mut(&from_wh).unwrap() = post_hand[&from_wh].checked_sub(qty)?;
        *post_hand.get_mut(&to_wh).unwrap() = post_hand[&to_wh].checked_add(qty)?;

        total_transferred = total_transferred.checked_add(qty)?;
        total_cost = total_cost.checked_add(leg_cost)?;

        transfers.push(TransferLeg {
            from_wh,
            to_wh,
            qty: qty.round_dp(4),
            unit_cost: unit_cost.round_dp(4),
            total_cost: leg_cost.round_dp(2),
        });
    }

    let mut wh_states = Vec::with_capacity(wh_map.len());
    let mut post_total = Fixed::ZERO;
    let mut post_deficit = Fixed::ZERO;

    for (id, &(pre_oh, min_s, tgt_s)) in &wh_map {
        let p_oh = post_hand[id];
        post_total = post_total.checked_add(p_oh)?;
        let rem_def = if p_oh < min_s {
            min_s.checked_sub(p_oh)?
        } else {
            Fixed::ZERO
        };
        post_deficit = post_deficit.checked_add(rem_def)?;
        wh_states.push(WarehousePostState {
            warehouse_id: id.clone(),
            pre_on_hand: pre_oh.round_dp(4),
            post_on_hand: p_oh.round_dp(4),
            min_stock: min_s.round_dp(4),
            target_stock: tgt_s.round_dp(4),
            net_change: p_oh.checked_sub(pre_oh)?.round_dp(4),
            remaining_deficit: rem_def.round_dp(4),
        });
    }

    let pre_cov = if total_min_stock.raw() > 0 {
        total_min_stock
            .checked_sub(pre_deficit)?
            .checked_div(total_min_stock)?
            .checked_mul(Fixed::HUNDRED)?
    } else {
        Fixed::HUNDRED
    };

    let post_cov = if total_min_stock.raw() > 0 {
        total_min_stock
            .checked_sub(post_deficit)?
            .checked_div(total_min_stock)?
            .checked_mul(Fixed::HUNDRED)?
    } else {
        Fixed::HUNDRED
    };

    Ok(RebalanceResult {
        transfers,
        warehouses: wh_states,
        total_transferred_qty: total_transferred.round_dp(4),
        total_transfer_cost: total_cost.round_dp(2),
        pre_total_inventory: pre_total.round_dp(4),
        post_total_inventory: post_total.round_dp(4),
        inventory_conserved: pre_total == post_total,
        pre_deficit_qty: pre_deficit.round_dp(4),
        post_deficit_qty: post_deficit.round_dp(4),
        pre_coverage_ratio_pct: pre_cov.round_dp(2),
        post_coverage_ratio_pct: post_cov.round_dp(2),
    })
}

/// Module 3.2: Deterministic shortage allocation ('priority', 'proportional', 'due_date').
/// Proportional mode uses exact largest-remainder conservation so sum(allocated) == min(available, requested).
pub fn alloc_shortage(
    available_qty: Fixed,
    orders: &[ShortageOrderInput],
    rule: &str,
) -> LxgResult<ShortageAllocResult> {
    if available_qty.is_negative() {
        return Err(LxgError::new("available_qty must be non-negative"));
    }
    if orders.is_empty() {
        return Err(LxgError::new("orders array must not be empty"));
    }
    let rule_norm = rule.trim().to_ascii_lowercase();
    if rule_norm != "priority" && rule_norm != "proportional" && rule_norm != "due_date" {
        return Err(LxgError::new(format!(
            "unsupported allocation rule '{}': expected 'priority', 'proportional', or 'due_date'",
            rule
        )));
    }

    let mut total_req = Fixed::ZERO;
    let mut parsed_dates: Vec<Option<i64>> = Vec::with_capacity(orders.len());

    for o in orders {
        if o.order_id.trim().is_empty() {
            return Err(LxgError::new("order_id must not be empty"));
        }
        if o.requested_qty.is_negative() {
            return Err(LxgError::new("requested_qty must be non-negative"));
        }
        total_req = total_req.checked_add(o.requested_qty)?;
        if let Some(ref d) = o.due_date {
            parsed_dates.push(Some(parse_iso_date_days(d)?));
        } else if rule_norm == "due_date" {
            return Err(LxgError::new(format!(
                "order '{}' missing due_date for 'due_date' rule",
                o.order_id
            )));
        } else {
            parsed_dates.push(None);
        }
    }

    let target_alloc = available_qty.min(total_req);
    let mut alloc_map: HashMap<usize, Fixed> = HashMap::new();

    if total_req <= available_qty {
        for (i, o) in orders.iter().enumerate() {
            alloc_map.insert(i, o.requested_qty);
        }
    } else if rule_norm == "priority" || rule_norm == "due_date" {
        let mut idxs: Vec<usize> = (0..orders.len()).collect();
        if rule_norm == "priority" {
            idxs.sort_by(|&a, &b| {
                orders[a]
                    .priority
                    .cmp(&orders[b].priority)
                    .then_with(|| orders[a].order_id.cmp(&orders[b].order_id))
            });
        } else {
            idxs.sort_by(|&a, &b| {
                parsed_dates[a]
                    .unwrap()
                    .cmp(&parsed_dates[b].unwrap())
                    .then_with(|| orders[a].priority.cmp(&orders[b].priority))
                    .then_with(|| orders[a].order_id.cmp(&orders[b].order_id))
            });
        }
        let mut rem = available_qty;
        for i in idxs {
            let give = orders[i].requested_qty.min(rem);
            alloc_map.insert(i, give);
            rem = rem.checked_sub(give)?;
        }
    } else {
        // Proportional fair-share with largest-remainder exact conservation.
        // If available_qty and all requested_qty are integers, conserve exact integers;
        // otherwise conserve exact 10^-6 scaled units.
        let all_int = available_qty.raw() % SCALE == 0
            && orders.iter().all(|o| o.requested_qty.raw() % SCALE == 0);
        let unit: i128 = if all_int { SCALE } else { 1 };

        let avail_u = available_qty.raw() / unit;
        let tot_req_u = total_req.raw() / unit;

        let mut floors: Vec<i128> = Vec::with_capacity(orders.len());
        let mut rems: Vec<(i128, usize)> = Vec::with_capacity(orders.len());
        let mut sum_floor: i128 = 0;

        for (i, o) in orders.iter().enumerate() {
            let req_u = o.requested_qty.raw() / unit;
            let num = req_u
                .checked_mul(avail_u)
                .ok_or_else(|| LxgError::new("proportional allocation overflow"))?;
            let q = num / tot_req_u;
            let r = num % tot_req_u;
            floors.push(q);
            rems.push((r, i));
            sum_floor += q;
        }

        let mut leftover = avail_u - sum_floor;
        // Deterministic largest remainder tie-break: remainder DESC, order_id ASC
        rems.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| orders[a.1].order_id.cmp(&orders[b.1].order_id))
        });

        for &(_, idx) in &rems {
            if leftover <= 0 {
                break;
            }
            let cap_u = orders[idx].requested_qty.raw() / unit;
            if floors[idx] < cap_u {
                floors[idx] += 1;
                leftover -= 1;
            }
        }

        for (i, &u) in floors.iter().enumerate() {
            alloc_map.insert(i, Fixed::from_scaled(u * unit));
        }
    }

    let mut total_alloc = Fixed::ZERO;
    let mut total_back = Fixed::ZERO;
    let mut allocations = Vec::with_capacity(orders.len());

    for (i, o) in orders.iter().enumerate() {
        let a = alloc_map[&i];
        let b = o.requested_qty.checked_sub(a)?;
        total_alloc = total_alloc.checked_add(a)?;
        total_back = total_back.checked_add(b)?;
        let fr = if o.requested_qty.raw() > 0 {
            a.checked_div(o.requested_qty)?.checked_mul(Fixed::HUNDRED)?
        } else {
            Fixed::HUNDRED
        };
        allocations.push(OrderAllocationResult {
            order_id: o.order_id.clone(),
            requested_qty: o.requested_qty,
            allocated_qty: a,
            backorder_qty: b,
            fill_rate_pct: fr.round_dp(2),
        });
    }

    let overall_fr = if total_req.raw() > 0 {
        total_alloc
            .checked_div(total_req)?
            .checked_mul(Fixed::HUNDRED)?
    } else {
        Fixed::HUNDRED
    };

    Ok(ShortageAllocResult {
        rule: rule_norm,
        available_qty,
        total_requested_qty: total_req,
        total_allocated_qty: total_alloc,
        total_backorder_qty: total_back,
        conserved: total_alloc == target_alloc,
        overall_fill_rate_pct: overall_fr.round_dp(2),
        allocations,
    })
}
