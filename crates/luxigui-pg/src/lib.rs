use luxigui_core::{
    classification::{abc_xyz, inventory_aging, turnover_metrics},
    error::LxgError,
    fixed::Fixed,
    inventory::{eoq, rop_policy, safety_stock},
    model::{
        AbcXyzItemInput, DeliveryStop, GeoPoint, InventoryLotInput, PackItemInput, RopPolicyInput,
        RouteEtaInput, ShortageOrderInput, SupplierInput, TransferCostInput, WarehouseStateInput,
    },
    rebalance::{alloc_shortage, rebalance_warehouses},
    routing::{bin_pack_3d_weight, haversine_km, route_eta, vrp_clarke_wright},
    stress::{bullwhip_index, supply_risk_score},
    VERSION,
};
use pgrx::prelude::*;
use pgrx::{AnyNumeric, JsonB};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::str::FromStr;

::pgrx::pg_module_magic!();

#[inline]
fn invalid_param(fn_name: &str, msg: impl std::fmt::Display) -> ! {
    ereport!(
        PgLogLevel::ERROR,
        PgSqlErrorCode::ERRCODE_INVALID_PARAMETER_VALUE,
        format!("{}: {}", fn_name, msg)
    );
    unreachable!()
}

fn parse_json<T: DeserializeOwned>(fn_name: &str, label: &str, val: JsonB) -> T {
    serde_json::from_value(val.0)
        .unwrap_or_else(|e| invalid_param(fn_name, format!("invalid {} JSON: {}", label, e)))
}

fn to_jsonb<T: Serialize>(fn_name: &str, res: Result<T, LxgError>) -> JsonB {
    let ok = res.unwrap_or_else(|e| invalid_param(fn_name, e));
    JsonB(
        serde_json::to_value(ok)
            .unwrap_or_else(|e| invalid_param(fn_name, format!("serialization error: {}", e))),
    )
}

fn numeric_to_fixed(fn_name: &str, label: &str, n: AnyNumeric) -> Fixed {
    let s = n.to_string();
    Fixed::parse_str(&s).unwrap_or_else(|e| {
        invalid_param(fn_name, format!("invalid {} numeric '{}': {}", label, s, e))
    })
}

fn fixed_to_numeric(fn_name: &str, f: Fixed) -> AnyNumeric {
    let s = f.to_decimal_string();
    AnyNumeric::from_str(&s)
        .unwrap_or_else(|e| invalid_param(fn_name, format!("numeric conversion error '{}': {}", s, e)))
}

// ── Module 1: Safety Stock, ROP, EOQ & Service-Level Policy ──

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_safety_stock(
    demand_mean: AnyNumeric,
    demand_std: AnyNumeric,
    lead_time_days: AnyNumeric,
    lead_time_std: AnyNumeric,
    service_level: AnyNumeric,
) -> JsonB {
    let dm = numeric_to_fixed("lxg_safety_stock", "demand_mean", demand_mean);
    let ds = numeric_to_fixed("lxg_safety_stock", "demand_std", demand_std);
    let lt = numeric_to_fixed("lxg_safety_stock", "lead_time_days", lead_time_days);
    let lts = numeric_to_fixed("lxg_safety_stock", "lead_time_std", lead_time_std);
    let sl = numeric_to_fixed("lxg_safety_stock", "service_level", service_level);
    to_jsonb("lxg_safety_stock", safety_stock(dm, ds, lt, lts, sl))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_eoq(
    annual_demand: AnyNumeric,
    ordering_cost: AnyNumeric,
    holding_cost_per_unit: AnyNumeric,
    unit_price: AnyNumeric,
) -> JsonB {
    let d = numeric_to_fixed("lxg_eoq", "annual_demand", annual_demand);
    let s = numeric_to_fixed("lxg_eoq", "ordering_cost", ordering_cost);
    let h = numeric_to_fixed("lxg_eoq", "holding_cost_per_unit", holding_cost_per_unit);
    let p = numeric_to_fixed("lxg_eoq", "unit_price", unit_price);
    to_jsonb("lxg_eoq", eoq(d, s, h, p))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_rop_policy(sku_payload: JsonB) -> JsonB {
    let inp: RopPolicyInput = parse_json("lxg_rop_policy", "sku_payload", sku_payload);
    to_jsonb("lxg_rop_policy", rop_policy(&inp))
}

// ── Module 2: ABC / XYZ Classification & Inventory Aging / Turnover ──

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_abc_xyz(items: JsonB) -> JsonB {
    let list: Vec<AbcXyzItemInput> = parse_json("lxg_abc_xyz", "items", items);
    to_jsonb("lxg_abc_xyz", abc_xyz(&list))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_inventory_aging(lots: JsonB, as_of_date: &str, buckets_days: JsonB) -> JsonB {
    let lot_list: Vec<InventoryLotInput> = parse_json("lxg_inventory_aging", "lots", lots);
    let buckets: Vec<i64> = parse_json("lxg_inventory_aging", "buckets_days", buckets_days);
    to_jsonb(
        "lxg_inventory_aging",
        inventory_aging(&lot_list, as_of_date, &buckets),
    )
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_turnover_metrics(
    cogs: AnyNumeric,
    avg_inventory: AnyNumeric,
    period_days: AnyNumeric,
) -> JsonB {
    let c = numeric_to_fixed("lxg_turnover_metrics", "cogs", cogs);
    let a = numeric_to_fixed("lxg_turnover_metrics", "avg_inventory", avg_inventory);
    let p = numeric_to_fixed("lxg_turnover_metrics", "period_days", period_days);
    to_jsonb("lxg_turnover_metrics", turnover_metrics(c, a, p))
}

// ── Module 3: Multi-Warehouse Rebalancing & Shortage Allocation ──

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_rebalance_warehouses(warehouses: JsonB, transfer_costs: JsonB) -> JsonB {
    let whs: Vec<WarehouseStateInput> =
        parse_json("lxg_rebalance_warehouses", "warehouses", warehouses);
    let tcs: Vec<TransferCostInput> =
        parse_json("lxg_rebalance_warehouses", "transfer_costs", transfer_costs);
    to_jsonb("lxg_rebalance_warehouses", rebalance_warehouses(&whs, &tcs))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_alloc_shortage(available_qty: AnyNumeric, orders: JsonB, rule: &str) -> JsonB {
    let avail = numeric_to_fixed("lxg_alloc_shortage", "available_qty", available_qty);
    let ords: Vec<ShortageOrderInput> = parse_json("lxg_alloc_shortage", "orders", orders);
    to_jsonb("lxg_alloc_shortage", alloc_shortage(avail, &ords, rule))
}

// ── Module 4: Capacitated Vehicle Routing (CVRP) & Delivery Planning ──

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_haversine_km(
    lat1: AnyNumeric,
    lon1: AnyNumeric,
    lat2: AnyNumeric,
    lon2: AnyNumeric,
) -> AnyNumeric {
    let la1 = numeric_to_fixed("lxg_haversine_km", "lat1", lat1);
    let lo1 = numeric_to_fixed("lxg_haversine_km", "lon1", lon1);
    let la2 = numeric_to_fixed("lxg_haversine_km", "lat2", lat2);
    let lo2 = numeric_to_fixed("lxg_haversine_km", "lon2", lon2);
    let res = haversine_km(la1, lo1, la2, lo2)
        .unwrap_or_else(|e| invalid_param("lxg_haversine_km", e));
    fixed_to_numeric("lxg_haversine_km", res)
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_vrp_clarke_wright(
    depot: JsonB,
    stops: JsonB,
    vehicle_capacity: AnyNumeric,
    max_route_km: AnyNumeric,
) -> JsonB {
    let dep: GeoPoint = parse_json("lxg_vrp_clarke_wright", "depot", depot);
    let stp: Vec<DeliveryStop> = parse_json("lxg_vrp_clarke_wright", "stops", stops);
    let cap = numeric_to_fixed("lxg_vrp_clarke_wright", "vehicle_capacity", vehicle_capacity);
    let max_km = numeric_to_fixed("lxg_vrp_clarke_wright", "max_route_km", max_route_km);
    to_jsonb(
        "lxg_vrp_clarke_wright",
        vrp_clarke_wright(&dep, &stp, cap, max_km),
    )
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_route_eta(
    route: JsonB,
    avg_speed_kmh: AnyNumeric,
    stop_service_min: AnyNumeric,
) -> JsonB {
    let rt: RouteEtaInput = parse_json("lxg_route_eta", "route", route);
    let spd = numeric_to_fixed("lxg_route_eta", "avg_speed_kmh", avg_speed_kmh);
    let svc = numeric_to_fixed("lxg_route_eta", "stop_service_min", stop_service_min);
    to_jsonb("lxg_route_eta", route_eta(&rt, spd, svc))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_bin_pack_3d_weight(
    items: JsonB,
    max_weight_kg: AnyNumeric,
    max_volume_l: AnyNumeric,
) -> JsonB {
    let list: Vec<PackItemInput> = parse_json("lxg_bin_pack_3d_weight", "items", items);
    let mw = numeric_to_fixed("lxg_bin_pack_3d_weight", "max_weight_kg", max_weight_kg);
    let mv = numeric_to_fixed("lxg_bin_pack_3d_weight", "max_volume_l", max_volume_l);
    to_jsonb("lxg_bin_pack_3d_weight", bin_pack_3d_weight(&list, mw, mv))
}

// ── Module 5: Supply-Chain Stress Test & Version ──

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_bullwhip_index(demand_series: JsonB, order_series: JsonB) -> JsonB {
    let dem: Vec<Fixed> = parse_json("lxg_bullwhip_index", "demand_series", demand_series);
    let ord: Vec<Fixed> = parse_json("lxg_bullwhip_index", "order_series", order_series);
    to_jsonb("lxg_bullwhip_index", bullwhip_index(&dem, &ord))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_supply_risk_score(suppliers: JsonB) -> JsonB {
    let sups: Vec<SupplierInput> = parse_json("lxg_supply_risk_score", "suppliers", suppliers);
    to_jsonb("lxg_supply_risk_score", supply_risk_score(&sups))
}

#[pg_extern(immutable, parallel_safe, strict)]
fn lxg_version() -> &'static str {
    VERSION
}
