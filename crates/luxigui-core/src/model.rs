use crate::fixed::Fixed;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── Module 1: Safety Stock, ROP, EOQ & Service-Level Policy ──

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SafetyStockResult {
    pub service_level: Fixed,
    pub z_score: Fixed,
    pub lead_time_demand: Fixed,
    pub combined_std: Fixed,
    pub safety_stock: Fixed,
    pub reorder_point: Fixed,
    pub stockout_risk_pct: Fixed,
    pub expected_shortage_per_cycle: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EoqResult {
    pub annual_demand: Fixed,
    pub ordering_cost: Fixed,
    pub holding_cost_per_unit: Fixed,
    pub unit_price: Fixed,
    pub eoq: Fixed,
    pub orders_per_year: Fixed,
    pub cycle_days: Fixed,
    pub annual_ordering_cost: Fixed,
    pub annual_holding_cost: Fixed,
    pub annual_logistics_cost: Fixed,
    pub annual_purchase_cost: Fixed,
    pub annual_total_cost: Fixed,
    pub holding_rate_pct: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RopPolicyInput {
    pub sku: String,
    #[serde(default = "default_policy_type")]
    pub policy_type: String,
    pub on_hand: Fixed,
    #[serde(default)]
    pub on_order: Fixed,
    #[serde(default)]
    pub allocated: Fixed,
    pub demand_mean: Fixed,
    pub demand_std: Fixed,
    pub lead_time_days: Fixed,
    #[serde(default)]
    pub lead_time_std: Fixed,
    pub service_level: Fixed,
    #[serde(default)]
    pub order_qty: Option<Fixed>,
    #[serde(default)]
    pub review_period_days: Option<Fixed>,
    #[serde(default)]
    pub min_order_qty: Option<Fixed>,
    #[serde(default)]
    pub lot_multiple: Option<Fixed>,
}

fn default_policy_type() -> String {
    "sQ".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RopPolicyResult {
    pub sku: String,
    pub policy_type: String,
    pub net_inventory_position: Fixed,
    pub protection_period_days: Fixed,
    pub z_score: Fixed,
    pub safety_stock: Fixed,
    pub reorder_point: Fixed,
    pub order_up_to_level: Option<Fixed>,
    pub order_triggered: bool,
    pub recommended_order_qty: Fixed,
    pub post_order_position: Fixed,
}

// ── Module 2: ABC / XYZ Classification & Inventory Aging / Turnover ──

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AbcXyzItemInput {
    pub sku: String,
    #[serde(default)]
    pub annual_value: Option<Fixed>,
    #[serde(default)]
    pub annual_qty: Option<Fixed>,
    #[serde(default)]
    pub unit_cost: Option<Fixed>,
    pub demand_mean: Fixed,
    pub demand_std: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AbcXyzItemResult {
    pub sku: String,
    pub annual_value: Fixed,
    pub value_share_pct: Fixed,
    pub cumulative_share_pct: Fixed,
    pub cv: Fixed,
    pub abc_class: String,
    pub xyz_class: String,
    pub cell: String,
    pub recommended_policy: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AbcXyzCellSummary {
    pub count: usize,
    pub total_value: Fixed,
    pub value_share_pct: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AbcXyzResult {
    pub total_skus: usize,
    pub total_annual_value: Fixed,
    pub items: Vec<AbcXyzItemResult>,
    pub matrix: BTreeMap<String, AbcXyzCellSummary>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryLotInput {
    pub lot_id: String,
    pub sku: String,
    pub received_date: String,
    pub qty: Fixed,
    pub unit_cost: Fixed,
    #[serde(default)]
    pub expiry_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgingBucketResult {
    pub bucket: String,
    pub lot_count: usize,
    pub total_qty: Fixed,
    pub total_value: Fixed,
    pub value_share_pct: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LotAgingDetail {
    pub lot_id: String,
    pub sku: String,
    pub age_days: i64,
    pub bucket: String,
    pub qty: Fixed,
    pub value: Fixed,
    pub days_to_expiry: Option<i64>,
    pub expiry_status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryAgingResult {
    pub as_of_date: String,
    pub total_lots: usize,
    pub total_qty: Fixed,
    pub total_value: Fixed,
    pub weighted_avg_age_days: Fixed,
    pub slow_moving_value: Fixed,
    pub obsolete_value: Fixed,
    pub expired_value: Fixed,
    pub expiring_30d_value: Fixed,
    pub buckets: Vec<AgingBucketResult>,
    pub lots: Vec<LotAgingDetail>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TurnoverMetricsResult {
    pub cogs: Fixed,
    pub avg_inventory: Fixed,
    pub period_days: Fixed,
    pub turnover_ratio: Fixed,
    pub annualized_turns: Fixed,
    pub dio_days: Fixed,
    pub annualized_dio_days: Fixed,
    pub gmroi_per_1pct_margin: Fixed,
    pub inventory_to_cogs_ratio: Fixed,
}

// ── Module 3: Multi-Warehouse Rebalancing & Shortage Allocation ──

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WarehouseStateInput {
    pub warehouse_id: String,
    pub on_hand: Fixed,
    pub min_stock: Fixed,
    pub target_stock: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TransferCostInput {
    pub from_wh: String,
    pub to_wh: String,
    pub unit_cost: Fixed,
    #[serde(default)]
    pub max_qty: Option<Fixed>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TransferLeg {
    pub from_wh: String,
    pub to_wh: String,
    pub qty: Fixed,
    pub unit_cost: Fixed,
    pub total_cost: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WarehousePostState {
    pub warehouse_id: String,
    pub pre_on_hand: Fixed,
    pub post_on_hand: Fixed,
    pub min_stock: Fixed,
    pub target_stock: Fixed,
    pub net_change: Fixed,
    pub remaining_deficit: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RebalanceResult {
    pub transfers: Vec<TransferLeg>,
    pub warehouses: Vec<WarehousePostState>,
    pub total_transferred_qty: Fixed,
    pub total_transfer_cost: Fixed,
    pub pre_total_inventory: Fixed,
    pub post_total_inventory: Fixed,
    pub inventory_conserved: bool,
    pub pre_deficit_qty: Fixed,
    pub post_deficit_qty: Fixed,
    pub pre_coverage_ratio_pct: Fixed,
    pub post_coverage_ratio_pct: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShortageOrderInput {
    pub order_id: String,
    pub requested_qty: Fixed,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default)]
    pub due_date: Option<String>,
}

fn default_priority() -> i32 {
    100
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrderAllocationResult {
    pub order_id: String,
    pub requested_qty: Fixed,
    pub allocated_qty: Fixed,
    pub backorder_qty: Fixed,
    pub fill_rate_pct: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShortageAllocResult {
    pub rule: String,
    pub available_qty: Fixed,
    pub total_requested_qty: Fixed,
    pub total_allocated_qty: Fixed,
    pub total_backorder_qty: Fixed,
    pub conserved: bool,
    pub overall_fill_rate_pct: Fixed,
    pub allocations: Vec<OrderAllocationResult>,
}

// ── Module 4: Capacitated Vehicle Routing (CVRP) & Delivery Planning ──

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GeoPoint {
    #[serde(default = "default_depot_id")]
    pub id: String,
    pub lat: Fixed,
    pub lon: Fixed,
}

fn default_depot_id() -> String {
    "DEPOT".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryStop {
    pub id: String,
    pub lat: Fixed,
    pub lon: Fixed,
    pub weight_kg: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VrpRouteResult {
    pub route_id: usize,
    pub stop_ids: Vec<String>,
    pub stops_count: usize,
    pub distance_km: Fixed,
    pub payload_kg: Fixed,
    pub capacity_utilization_pct: Fixed,
    pub tonne_km: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VrpResult {
    pub depot_id: String,
    pub vehicle_capacity_kg: Fixed,
    pub max_route_km: Fixed,
    pub route_count: usize,
    pub total_stops: usize,
    pub total_distance_km: Fixed,
    pub total_payload_kg: Fixed,
    pub avg_utilization_pct: Fixed,
    pub total_tonne_km: Fixed,
    pub naive_distance_km: Fixed,
    pub savings_km: Fixed,
    pub savings_pct: Fixed,
    pub routes: Vec<VrpRouteResult>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RouteEtaInput {
    pub depot: GeoPoint,
    pub stops: Vec<GeoPoint>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RouteEtaStop {
    pub sequence: usize,
    pub stop_id: String,
    pub leg_distance_km: Fixed,
    pub leg_drive_min: Fixed,
    pub arrival_min: Fixed,
    pub service_min: Fixed,
    pub departure_min: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RouteEtaResult {
    pub depot_id: String,
    pub stops_count: usize,
    pub avg_speed_kmh: Fixed,
    pub stop_service_min: Fixed,
    pub total_distance_km: Fixed,
    pub return_leg_km: Fixed,
    pub total_drive_min: Fixed,
    pub total_service_min: Fixed,
    pub total_duration_min: Fixed,
    pub stops: Vec<RouteEtaStop>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackItemInput {
    pub id: String,
    pub weight_kg: Fixed,
    pub volume_l: Fixed,
    #[serde(default = "default_qty_one")]
    pub qty: usize,
}

fn default_qty_one() -> usize {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackedBinResult {
    pub bin_id: usize,
    pub item_ids: Vec<String>,
    pub item_count: usize,
    pub total_weight_kg: Fixed,
    pub total_volume_l: Fixed,
    pub weight_utilization_pct: Fixed,
    pub volume_utilization_pct: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BinPackResult {
    pub max_weight_kg: Fixed,
    pub max_volume_l: Fixed,
    pub bin_count: usize,
    pub total_items: usize,
    pub total_weight_kg: Fixed,
    pub total_volume_l: Fixed,
    pub avg_weight_utilization_pct: Fixed,
    pub avg_volume_utilization_pct: Fixed,
    pub bins: Vec<PackedBinResult>,
}

// ── Module 5: Supply-Chain Stress Test ──

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BullwhipResult {
    pub periods: usize,
    pub demand_mean: Fixed,
    pub demand_std: Fixed,
    pub demand_var: Fixed,
    pub demand_cv: Fixed,
    pub order_mean: Fixed,
    pub order_std: Fixed,
    pub order_var: Fixed,
    pub order_cv: Fixed,
    pub bullwhip_index: Fixed,
    pub cv_ratio: Fixed,
    pub severity_band: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SupplierInput {
    pub supplier_id: String,
    pub spend: Fixed,
    pub otif_pct: Fixed,
    pub lead_time_days: Fixed,
    #[serde(default)]
    pub lead_time_std_days: Fixed,
    #[serde(default)]
    pub country: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SupplierShareDetail {
    pub supplier_id: String,
    pub spend: Fixed,
    pub share_pct: Fixed,
    pub otif_pct: Fixed,
    pub lead_time_days: Fixed,
    pub lead_time_std_days: Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SupplyRiskResult {
    pub supplier_count: usize,
    pub total_spend: Fixed,
    pub hhi: Fixed,
    pub top_supplier_share_pct: Fixed,
    pub single_source_flag: bool,
    pub weighted_otif_pct: Fixed,
    pub weighted_lead_time_days: Fixed,
    pub weighted_lead_time_cv: Fixed,
    pub risk_score: Fixed,
    pub risk_band: String,
    pub suppliers: Vec<SupplierShareDetail>,
}
