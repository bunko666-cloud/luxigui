use crate::error::{LxgError, LxgResult};
use crate::fixed::Fixed;
use crate::model::{
    BinPackResult, DeliveryStop, GeoPoint, PackItemInput, PackedBinResult, RouteEtaInput,
    RouteEtaResult, RouteEtaStop, VrpResult, VrpRouteResult,
};

/// WGS-84 mean Earth radius in km.
const EARTH_RADIUS_KM: f64 = 6371.0088;

fn validate_lat_lon(lat: Fixed, lon: Fixed, label: &str) -> LxgResult<(f64, f64)> {
    let la = lat.to_f64();
    let lo = lon.to_f64();
    if !(-90.0..=90.0).contains(&la) {
        return Err(LxgError::new(format!(
            "{}: latitude {} out of range [-90, 90]",
            label, la
        )));
    }
    if !(-180.0..=180.0).contains(&lo) {
        return Err(LxgError::new(format!(
            "{}: longitude {} out of range [-180, 180]",
            label, lo
        )));
    }
    Ok((la, lo))
}

fn haversine_f64(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let rlat1 = lat1.to_radians();
    let rlat2 = lat2.to_radians();
    let a = (dlat / 2.0).sin().powi(2) + rlat1.cos() * rlat2.cos() * (dlon / 2.0).sin().powi(2);
    let c = 2.0 * a.min(1.0).sqrt().asin();
    EARTH_RADIUS_KM * c
}

/// Module 4.1: Exact WGS-84 great-circle Haversine distance in km.
pub fn haversine_km(lat1: Fixed, lon1: Fixed, lat2: Fixed, lon2: Fixed) -> LxgResult<Fixed> {
    let (la1, lo1) = validate_lat_lon(lat1, lon1, "point1")?;
    let (la2, lo2) = validate_lat_lon(lat2, lon2, "point2")?;
    let dist = haversine_f64(la1, lo1, la2, lo2);
    Ok(Fixed::from_f64_checked(dist)?.round_dp(4))
}

fn route_distance(route: &[usize], dist: &[Vec<f64>]) -> f64 {
    if route.is_empty() {
        return 0.0;
    }
    let mut total = dist[0][route[0]];
    for w in route.windows(2) {
        total += dist[w[0]][w[1]];
    }
    total += dist[*route.last().unwrap()][0];
    total
}

fn route_loaded_tonne_km(route: &[usize], dist: &[Vec<f64>], weights_kg: &[f64]) -> f64 {
    if route.is_empty() {
        return 0.0;
    }
    let mut rem_kg: f64 = route.iter().map(|&idx| weights_kg[idx]).sum();
    let mut tkm = (rem_kg / 1000.0) * dist[0][route[0]];
    rem_kg -= weights_kg[route[0]];
    for w in route.windows(2) {
        tkm += (rem_kg / 1000.0) * dist[w[0]][w[1]];
        rem_kg -= weights_kg[w[1]];
    }
    tkm
}

fn two_opt_polish(route: &mut Vec<usize>, dist: &[Vec<f64>]) {
    let n = route.len();
    if n < 3 {
        return;
    }
    let mut improved = true;
    while improved {
        improved = false;
        let mut best_dist = route_distance(route, dist);
        'outer: for i in 0..(n - 1) {
            for j in (i + 1)..n {
                route[i..=j].reverse();
                let cand = route_distance(route, dist);
                if cand + 1e-9 < best_dist {
                    best_dist = cand;
                    improved = true;
                    break 'outer;
                } else {
                    route[i..=j].reverse();
                }
            }
        }
    }
}

/// Module 4.2: Deterministic Clarke-Wright Savings CVRP + 2-opt polish.
/// Outputs exact route distances, payload utilization, and ISO 14083 loaded tonne-km
/// ready to feed directly into zibandie zbd_scope3_rollup.
pub fn vrp_clarke_wright(
    depot: &GeoPoint,
    stops: &[DeliveryStop],
    vehicle_capacity: Fixed,
    max_route_km: Fixed,
) -> LxgResult<VrpResult> {
    if vehicle_capacity.raw() <= 0 {
        return Err(LxgError::new("vehicle_capacity must be strictly positive"));
    }
    if max_route_km.raw() <= 0 {
        return Err(LxgError::new("max_route_km must be strictly positive"));
    }
    let (d_lat, d_lon) = validate_lat_lon(depot.lat, depot.lon, "depot")?;

    if stops.is_empty() {
        return Ok(VrpResult {
            depot_id: depot.id.clone(),
            vehicle_capacity_kg: vehicle_capacity,
            max_route_km,
            route_count: 0,
            total_stops: 0,
            total_distance_km: Fixed::ZERO,
            total_payload_kg: Fixed::ZERO,
            avg_utilization_pct: Fixed::ZERO,
            total_tonne_km: Fixed::ZERO,
            naive_distance_km: Fixed::ZERO,
            savings_km: Fixed::ZERO,
            savings_pct: Fixed::ZERO,
            routes: Vec::new(),
        });
    }

    let n = stops.len();
    let cap_f = vehicle_capacity.to_f64();
    let max_km_f = max_route_km.to_f64();

    let mut coords: Vec<(f64, f64)> = Vec::with_capacity(n + 1);
    coords.push((d_lat, d_lon));
    let mut weights_kg: Vec<f64> = vec![0.0; n + 1];

    for (idx, s) in stops.iter().enumerate() {
        if s.id.trim().is_empty() {
            return Err(LxgError::new("stop id must not be empty"));
        }
        if s.weight_kg.is_negative() {
            return Err(LxgError::new(format!(
                "stop '{}' weight_kg must be non-negative",
                s.id
            )));
        }
        if s.weight_kg > vehicle_capacity {
            return Err(LxgError::new(format!(
                "capacity violation: stop '{}' weight {} exceeds vehicle_capacity {}",
                s.id, s.weight_kg, vehicle_capacity
            )));
        }
        let (la, lo) = validate_lat_lon(s.lat, s.lon, &s.id)?;
        coords.push((la, lo));
        weights_kg[idx + 1] = s.weight_kg.to_f64();
    }

    let mut dist = vec![vec![0.0_f64; n + 1]; n + 1];
    for i in 0..=n {
        for j in (i + 1)..=n {
            let d = haversine_f64(coords[i].0, coords[i].1, coords[j].0, coords[j].1);
            dist[i][j] = d;
            dist[j][i] = d;
        }
    }

    let mut naive_km = 0.0_f64;
    for i in 1..=n {
        let rt = 2.0 * dist[0][i];
        if rt > max_km_f + 1e-9 {
            return Err(LxgError::new(format!(
                "route distance violation: stop '{}' round-trip {:.2} km exceeds max_route_km {}",
                stops[i - 1].id,
                rt,
                max_route_km
            )));
        }
        naive_km += rt;
    }

    // Initialize one route per stop
    let mut routes: Vec<Vec<usize>> = (1..=n).map(|i| vec![i]).collect();
    let mut route_weight: Vec<f64> = (1..=n).map(|i| weights_kg[i]).collect();
    let mut route_of: Vec<usize> = (0..n).collect(); // index i-1 -> route idx

    // Compute Clarke-Wright savings
    let mut savings: Vec<(i64, usize, usize)> = Vec::with_capacity(n * (n - 1) / 2);
    for i in 1..=n {
        for j in (i + 1)..=n {
            let s = dist[0][i] + dist[0][j] - dist[i][j];
            if s > 1e-9 {
                let s_scaled = (s * 1_000_000.0).round() as i64;
                savings.push((s_scaled, i, j));
            }
        }
    }

    // Deterministic sort: savings DESC, stop_id[i] ASC, stop_id[j] ASC
    savings.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| stops[a.1 - 1].id.cmp(&stops[b.1 - 1].id))
            .then_with(|| stops[a.2 - 1].id.cmp(&stops[b.2 - 1].id))
    });

    for &(_, i, j) in &savings {
        let ri = route_of[i - 1];
        let rj = route_of[j - 1];
        if ri == rj {
            continue;
        }
        if routes[ri].is_empty() || routes[rj].is_empty() {
            continue;
        }
        if route_weight[ri] + route_weight[rj] > cap_f + 1e-9 {
            continue;
        }

        let i_first = routes[ri][0] == i;
        let i_last = *routes[ri].last().unwrap() == i;
        let j_first = routes[rj][0] == j;
        let j_last = *routes[rj].last().unwrap() == j;

        if !(i_first || i_last) || !(j_first || j_last) {
            continue;
        }

        let mut cand = routes[ri].clone();
        if i_first && !i_last {
            cand.reverse();
        }
        let mut other = routes[rj].clone();
        if j_last && !j_first {
            other.reverse();
        }
        cand.extend(other);

        if route_distance(&cand, &dist) <= max_km_f + 1e-9 {
            let new_w = route_weight[ri] + route_weight[rj];
            for &node in &cand {
                route_of[node - 1] = ri;
            }
            routes[ri] = cand;
            route_weight[ri] = new_w;
            routes[rj].clear();
            route_weight[rj] = 0.0;
        }
    }

    // 2-opt polish + optimal freight direction (deliver heavier stops earlier to minimize loaded tonne-km)
    let mut final_routes: Vec<Vec<usize>> = routes.into_iter().filter(|r| !r.is_empty()).collect();
    for r in &mut final_routes {
        two_opt_polish(r, &dist);
        if r.len() >= 2 {
            let fwd_tkm = route_loaded_tonne_km(r, &dist, &weights_kg);
            let mut rev = r.clone();
            rev.reverse();
            let rev_tkm = route_loaded_tonne_km(&rev, &dist, &weights_kg);
            if rev_tkm + 1e-9 < fwd_tkm
                || ((rev_tkm - fwd_tkm).abs() <= 1e-9
                    && stops[rev[0] - 1].id < stops[r[0] - 1].id)
            {
                *r = rev;
            }
        }
    }

    // Deterministic route ordering by first stop ID
    final_routes.sort_by(|a, b| stops[a[0] - 1].id.cmp(&stops[b[0] - 1].id));

    let mut route_results = Vec::with_capacity(final_routes.len());
    let mut total_dist_f = 0.0_f64;
    let mut total_payload_fixed = Fixed::ZERO;
    let mut total_tkm_f = 0.0_f64;

    for (idx, r) in final_routes.iter().enumerate() {
        let d_km = route_distance(r, &dist);
        let tkm = route_loaded_tonne_km(r, &dist, &weights_kg);
        let mut payload = Fixed::ZERO;
        let mut stop_ids = Vec::with_capacity(r.len());
        for &node in r {
            payload = payload.checked_add(stops[node - 1].weight_kg)?;
            stop_ids.push(stops[node - 1].id.clone());
        }
        let util = payload
            .checked_div(vehicle_capacity)?
            .checked_mul(Fixed::HUNDRED)?;

        total_dist_f += d_km;
        total_payload_fixed = total_payload_fixed.checked_add(payload)?;
        total_tkm_f += tkm;

        route_results.push(VrpRouteResult {
            route_id: idx + 1,
            stop_ids,
            stops_count: r.len(),
            distance_km: Fixed::from_f64_checked(d_km)?.round_dp(2),
            payload_kg: payload.round_dp(2),
            capacity_utilization_pct: util.round_dp(2),
            tonne_km: Fixed::from_f64_checked(tkm)?.round_dp(2),
        });
    }

    let total_dist_fixed = Fixed::from_f64_checked(total_dist_f)?.round_dp(2);
    let naive_dist_fixed = Fixed::from_f64_checked(naive_km)?.round_dp(2);
    let savings_km = (naive_dist_fixed.checked_sub(total_dist_fixed)?).max(Fixed::ZERO);
    let savings_pct = if naive_dist_fixed.raw() > 0 {
        savings_km
            .checked_div(naive_dist_fixed)?
            .checked_mul(Fixed::HUNDRED)?
    } else {
        Fixed::ZERO
    };
    let total_cap = vehicle_capacity.checked_mul(Fixed::from_int(route_results.len() as i64))?;
    let avg_util = if total_cap.raw() > 0 {
        total_payload_fixed
            .checked_div(total_cap)?
            .checked_mul(Fixed::HUNDRED)?
    } else {
        Fixed::ZERO
    };

    Ok(VrpResult {
        depot_id: depot.id.clone(),
        vehicle_capacity_kg: vehicle_capacity,
        max_route_km,
        route_count: route_results.len(),
        total_stops: n,
        total_distance_km: total_dist_fixed,
        total_payload_kg: total_payload_fixed.round_dp(2),
        avg_utilization_pct: avg_util.round_dp(2),
        total_tonne_km: Fixed::from_f64_checked(total_tkm_f)?.round_dp(2),
        naive_distance_km: naive_dist_fixed,
        savings_km: savings_km.round_dp(2),
        savings_pct: savings_pct.round_dp(2),
        routes: route_results,
    })
}

/// Module 4.3: Cumulative route ETA & duration schedule.
pub fn route_eta(
    input: &RouteEtaInput,
    avg_speed_kmh: Fixed,
    stop_service_min: Fixed,
) -> LxgResult<RouteEtaResult> {
    if avg_speed_kmh.raw() <= 0 {
        return Err(LxgError::new("avg_speed_kmh must be strictly positive"));
    }
    if stop_service_min.is_negative() {
        return Err(LxgError::new("stop_service_min must be non-negative"));
    }
    let (d_lat, d_lon) = validate_lat_lon(input.depot.lat, input.depot.lon, "depot")?;
    let speed_f = avg_speed_kmh.to_f64();
    let svc_f = stop_service_min.to_f64();

    let mut cur_lat = d_lat;
    let mut cur_lon = d_lon;
    let mut elapsed_min = 0.0_f64;
    let mut total_dist_km = 0.0_f64;
    let mut total_drive_min = 0.0_f64;
    let mut total_svc_min = 0.0_f64;
    let mut out_stops = Vec::with_capacity(input.stops.len());

    for (idx, s) in input.stops.iter().enumerate() {
        let (la, lo) = validate_lat_lon(s.lat, s.lon, &s.id)?;
        let leg_km = haversine_f64(cur_lat, cur_lon, la, lo);
        let drive_min = (leg_km / speed_f) * 60.0;
        let arr = elapsed_min + drive_min;
        let dep = arr + svc_f;

        total_dist_km += leg_km;
        total_drive_min += drive_min;
        total_svc_min += svc_f;
        elapsed_min = dep;
        cur_lat = la;
        cur_lon = lo;

        out_stops.push(RouteEtaStop {
            sequence: idx + 1,
            stop_id: s.id.clone(),
            leg_distance_km: Fixed::from_f64_checked(leg_km)?.round_dp(2),
            leg_drive_min: Fixed::from_f64_checked(drive_min)?.round_dp(2),
            arrival_min: Fixed::from_f64_checked(arr)?.round_dp(2),
            service_min: stop_service_min.round_dp(2),
            departure_min: Fixed::from_f64_checked(dep)?.round_dp(2),
        });
    }

    let return_km = if !input.stops.is_empty() {
        haversine_f64(cur_lat, cur_lon, d_lat, d_lon)
    } else {
        0.0
    };
    let return_drive_min = (return_km / speed_f) * 60.0;
    total_dist_km += return_km;
    total_drive_min += return_drive_min;
    let total_dur_min = total_drive_min + total_svc_min;

    Ok(RouteEtaResult {
        depot_id: input.depot.id.clone(),
        stops_count: input.stops.len(),
        avg_speed_kmh,
        stop_service_min,
        total_distance_km: Fixed::from_f64_checked(total_dist_km)?.round_dp(2),
        return_leg_km: Fixed::from_f64_checked(return_km)?.round_dp(2),
        total_drive_min: Fixed::from_f64_checked(total_drive_min)?.round_dp(2),
        total_service_min: Fixed::from_f64_checked(total_svc_min)?.round_dp(2),
        total_duration_min: Fixed::from_f64_checked(total_dur_min)?.round_dp(2),
        stops: out_stops,
    })
}

/// Module 4.4: First-Fit Decreasing multi-constraint bin packing (weight + volume).
pub fn bin_pack_3d_weight(
    items: &[PackItemInput],
    max_weight_kg: Fixed,
    max_volume_l: Fixed,
) -> LxgResult<BinPackResult> {
    if max_weight_kg.raw() <= 0 {
        return Err(LxgError::new("max_weight_kg must be strictly positive"));
    }
    if max_volume_l.raw() <= 0 {
        return Err(LxgError::new("max_volume_l must be strictly positive"));
    }
    if items.is_empty() {
        return Err(LxgError::new("items array must not be empty"));
    }

    let mut expanded: Vec<(String, Fixed, Fixed)> = Vec::new();
    let mut total_w = Fixed::ZERO;
    let mut total_v = Fixed::ZERO;

    for it in items {
        if it.id.trim().is_empty() {
            return Err(LxgError::new("item id must not be empty"));
        }
        if it.qty == 0 {
            return Err(LxgError::new(format!("item '{}' qty must be >= 1", it.id)));
        }
        if it.weight_kg.raw() <= 0 || it.volume_l.raw() <= 0 {
            return Err(LxgError::new(format!(
                "item '{}' weight_kg and volume_l must be strictly positive",
                it.id
            )));
        }
        if it.weight_kg > max_weight_kg {
            return Err(LxgError::new(format!(
                "capacity violation: item '{}' weight {} exceeds max_weight_kg {}",
                it.id, it.weight_kg, max_weight_kg
            )));
        }
        if it.volume_l > max_volume_l {
            return Err(LxgError::new(format!(
                "capacity violation: item '{}' volume {} exceeds max_volume_l {}",
                it.id, it.volume_l, max_volume_l
            )));
        }
        for k in 0..it.qty {
            let label = if it.qty == 1 {
                it.id.clone()
            } else {
                format!("{}#{}", it.id, k + 1)
            };
            total_w = total_w.checked_add(it.weight_kg)?;
            total_v = total_v.checked_add(it.volume_l)?;
            expanded.push((label, it.weight_kg, it.volume_l));
        }
    }

    // FFD sort by normalized bottleneck ratio DESC, weight DESC, volume DESC, id ASC
    let max_w_f = max_weight_kg.to_f64();
    let max_v_f = max_volume_l.to_f64();
    expanded.sort_by(|a, b| {
        let sa = ((a.1.to_f64() / max_w_f).max(a.2.to_f64() / max_v_f) * 1_000_000.0) as i64;
        let sb = ((b.1.to_f64() / max_w_f).max(b.2.to_f64() / max_v_f) * 1_000_000.0) as i64;
        sb.cmp(&sa)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut bins: Vec<(Vec<String>, Fixed, Fixed)> = Vec::new();
    for (id, w, v) in &expanded {
        let mut placed = false;
        for bin in &mut bins {
            let nw = bin.1.checked_add(*w)?;
            let nv = bin.2.checked_add(*v)?;
            if nw <= max_weight_kg && nv <= max_volume_l {
                bin.0.push(id.clone());
                bin.1 = nw;
                bin.2 = nv;
                placed = true;
                break;
            }
        }
        if !placed {
            bins.push((vec![id.clone()], *w, *v));
        }
    }

    let mut out_bins = Vec::with_capacity(bins.len());
    for (idx, (ids, bw, bv)) in bins.into_iter().enumerate() {
        let wu = bw.checked_div(max_weight_kg)?.checked_mul(Fixed::HUNDRED)?;
        let vu = bv.checked_div(max_volume_l)?.checked_mul(Fixed::HUNDRED)?;
        out_bins.push(PackedBinResult {
            bin_id: idx + 1,
            item_count: ids.len(),
            item_ids: ids,
            total_weight_kg: bw.round_dp(2),
            total_volume_l: bv.round_dp(2),
            weight_utilization_pct: wu.round_dp(2),
            volume_utilization_pct: vu.round_dp(2),
        });
    }

    let n_bins = Fixed::from_int(out_bins.len() as i64);
    let avg_wu = total_w
        .checked_div(max_weight_kg.checked_mul(n_bins)?)?
        .checked_mul(Fixed::HUNDRED)?;
    let avg_vu = total_v
        .checked_div(max_volume_l.checked_mul(n_bins)?)?
        .checked_mul(Fixed::HUNDRED)?;

    Ok(BinPackResult {
        max_weight_kg,
        max_volume_l,
        bin_count: out_bins.len(),
        total_items: expanded.len(),
        total_weight_kg: total_w.round_dp(2),
        total_volume_l: total_v.round_dp(2),
        avg_weight_utilization_pct: avg_wu.round_dp(2),
        avg_volume_utilization_pct: avg_vu.round_dp(2),
        bins: out_bins,
    })
}
