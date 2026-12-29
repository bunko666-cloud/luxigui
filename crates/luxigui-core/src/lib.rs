pub mod classification;
pub mod error;
pub mod fixed;
pub mod inventory;
pub mod model;
pub mod rebalance;
pub mod routing;
pub mod stress;

pub const VERSION: &str = concat!("luxigui ", env!("CARGO_PKG_VERSION"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed::Fixed;
    use crate::model::*;

    fn f(s: &str) -> Fixed {
        Fixed::parse_str(s).unwrap()
    }

    #[test]
    fn test_safety_stock_and_eoq() {
        let ss = inventory::safety_stock(f("100"), f("20"), f("4"), f("0"), f("0.95")).unwrap();
        // z(0.95) = 1.6449, combined_std = sqrt(4*400) = 40, SS = 65.7941
        assert!((ss.z_score.to_f64() - 1.6449).abs() < 0.001);
        assert_eq!(ss.lead_time_demand, f("400"));
        assert!((ss.safety_stock.to_f64() - 65.7941).abs() < 0.01);
        assert!(inventory::safety_stock(f("100"), f("20"), f("4"), f("0"), f("0.5")).is_err());
        assert!(inventory::safety_stock(f("-1"), f("20"), f("4"), f("0"), f("0.95")).is_err());

        let e = inventory::eoq(f("10000"), f("200"), f("4"), f("50")).unwrap();
        assert_eq!(e.eoq, f("1000"));
        assert_eq!(e.orders_per_year, f("10"));
        assert_eq!(e.annual_ordering_cost, f("2000"));
        assert_eq!(e.annual_holding_cost, f("2000"));
    }

    #[test]
    fn test_rop_policy_sq_and_rs() {
        let inp = RopPolicyInput {
            sku: "EV-PACK".into(),
            policy_type: "sQ".into(),
            on_hand: f("350"),
            on_order: f("100"),
            allocated: f("50"),
            demand_mean: f("100"),
            demand_std: f("20"),
            lead_time_days: f("4"),
            lead_time_std: f("0.5"),
            service_level: f("0.95"),
            order_qty: Some(f("500")),
            review_period_days: None,
            min_order_qty: Some(f("100")),
            lot_multiple: Some(f("50")),
        };
        let res = inventory::rop_policy(&inp).unwrap();
        assert_eq!(res.net_inventory_position, f("400"));
        assert!(res.order_triggered);
        assert_eq!(res.recommended_order_qty, f("500"));
    }

    #[test]
    fn test_abc_xyz_aging_turnover() {
        let items = vec![
            AbcXyzItemInput {
                sku: "S1".into(),
                annual_value: Some(f("85000")),
                annual_qty: None,
                unit_cost: None,
                demand_mean: f("100"),
                demand_std: f("20"),
            },
            AbcXyzItemInput {
                sku: "S2".into(),
                annual_value: Some(f("10000")),
                annual_qty: None,
                unit_cost: None,
                demand_mean: f("50"),
                demand_std: f("40"),
            },
            AbcXyzItemInput {
                sku: "S3".into(),
                annual_value: Some(f("5000")),
                annual_qty: None,
                unit_cost: None,
                demand_mean: f("10"),
                demand_std: f("15"),
            },
        ];
        let abc = classification::abc_xyz(&items).unwrap();
        assert_eq!(abc.items[0].cell, "AX");
        assert_eq!(abc.items[1].cell, "BY");
        assert_eq!(abc.items[2].cell, "CZ");

        let lots = vec![
            InventoryLotInput {
                lot_id: "L1".into(),
                sku: "S1".into(),
                received_date: "2026-12-01".into(),
                qty: f("10"),
                unit_cost: f("100"),
                expiry_date: Some("2027-01-10".into()),
            },
            InventoryLotInput {
                lot_id: "L2".into(),
                sku: "S2".into(),
                received_date: "2026-05-01".into(),
                qty: f("5"),
                unit_cost: f("200"),
                expiry_date: Some("2026-12-10".into()),
            },
        ];
        let ag = classification::inventory_aging(&lots, "2026-12-22", &[30, 60, 90, 180]).unwrap();
        assert_eq!(ag.total_value, f("2000"));
        assert_eq!(ag.obsolete_value, f("1000"));
        assert_eq!(ag.expired_value, f("1000"));
        assert_eq!(ag.expiring_30d_value, f("1000"));

        let tm = classification::turnover_metrics(f("365000"), f("36500"), f("365")).unwrap();
        assert_eq!(tm.turnover_ratio, f("10"));
        assert_eq!(tm.dio_days, f("36.5"));
    }

    #[test]
    fn test_rebalance_and_shortage_conservation() {
        let whs = vec![
            WarehouseStateInput {
                warehouse_id: "WH-TPE".into(),
                on_hand: f("50"),
                min_stock: f("120"),
                target_stock: f("150"),
            },
            WarehouseStateInput {
                warehouse_id: "WH-TXG".into(),
                on_hand: f("300"),
                min_stock: f("100"),
                target_stock: f("180"),
            },
            WarehouseStateInput {
                warehouse_id: "WH-KHH".into(),
                on_hand: f("60"),
                min_stock: f("100"),
                target_stock: f("120"),
            },
        ];
        let costs = vec![
            TransferCostInput {
                from_wh: "WH-TXG".into(),
                to_wh: "WH-TPE".into(),
                unit_cost: f("12"),
                max_qty: None,
            },
            TransferCostInput {
                from_wh: "WH-TXG".into(),
                to_wh: "WH-KHH".into(),
                unit_cost: f("15"),
                max_qty: None,
            },
        ];
        let rb = rebalance::rebalance_warehouses(&whs, &costs).unwrap();
        assert!(rb.inventory_conserved);
        assert_eq!(rb.pre_total_inventory, f("410"));
        assert_eq!(rb.post_total_inventory, f("410"));
        assert_eq!(rb.total_transferred_qty, f("110"));
        assert_eq!(rb.post_deficit_qty, f("0"));

        let orders = vec![
            ShortageOrderInput {
                order_id: "O1".into(),
                requested_qty: f("10"),
                priority: 2,
                due_date: Some("2026-12-25".into()),
            },
            ShortageOrderInput {
                order_id: "O2".into(),
                requested_qty: f("10"),
                priority: 1,
                due_date: Some("2026-12-24".into()),
            },
            ShortageOrderInput {
                order_id: "O3".into(),
                requested_qty: f("10"),
                priority: 3,
                due_date: Some("2026-12-23".into()),
            },
        ];
        let prop = rebalance::alloc_shortage(f("10"), &orders, "proportional").unwrap();
        assert!(prop.conserved);
        assert_eq!(prop.total_allocated_qty, f("10"));
        // 10 split across 3 equal orders -> 4, 3, 3 (exact integer conservation)
        assert_eq!(prop.allocations[0].allocated_qty, f("4"));
        assert_eq!(prop.allocations[1].allocated_qty, f("3"));
        assert_eq!(prop.allocations[2].allocated_qty, f("3"));
    }

    #[test]
    fn test_routing_vrp_eta_binpack() {
        let d = routing::haversine_km(f("24.1477"), f("120.6736"), f("25.0330"), f("121.5654")).unwrap();
        assert!((d.to_f64() - 133.5).abs() < 2.0);

        let depot = GeoPoint {
            id: "TXG-DC".into(),
            lat: f("24.1477"),
            lon: f("120.6736"),
        };
        let stops = vec![
            DeliveryStop { id: "TPE".into(), lat: f("25.0330"), lon: f("121.5654"), weight_kg: f("800") },
            DeliveryStop { id: "TYN".into(), lat: f("24.9936"), lon: f("121.3010"), weight_kg: f("600") },
            DeliveryStop { id: "HSZ".into(), lat: f("24.8138"), lon: f("120.9675"), weight_kg: f("500") },
            DeliveryStop { id: "TNN".into(), lat: f("22.9999"), lon: f("120.2269"), weight_kg: f("900") },
            DeliveryStop { id: "KHH".into(), lat: f("22.6273"), lon: f("120.3014"), weight_kg: f("1000") },
        ];
        let vrp = routing::vrp_clarke_wright(&depot, &stops, f("2000"), f("600")).unwrap();
        assert_eq!(vrp.route_count, 2);
        assert!(vrp.savings_km.raw() > 0);
        assert!(vrp.total_tonne_km.raw() > 0);

        let items = vec![
            PackItemInput { id: "PAL-A".into(), weight_kg: f("600"), volume_l: f("800"), qty: 2 },
            PackItemInput { id: "PAL-B".into(), weight_kg: f("400"), volume_l: f("500"), qty: 2 },
        ];
        let bp = routing::bin_pack_3d_weight(&items, f("1000"), f("1500")).unwrap();
        assert_eq!(bp.bin_count, 2);
    }

    #[test]
    fn test_stress_bullwhip_and_risk() {
        let dem = vec![f("100"), f("105"), f("95"), f("102"), f("98")];
        let ord = vec![f("100"), f("130"), f("70"), f("125"), f("75")];
        let bw = stress::bullwhip_index(&dem, &ord).unwrap();
        assert!(bw.bullwhip_index.to_f64() > 2.0);
        assert_eq!(bw.severity_band, "severe");

        let sups = vec![
            SupplierInput {
                supplier_id: "SUP-A".into(),
                spend: f("850000"),
                otif_pct: f("92"),
                lead_time_days: f("14"),
                lead_time_std_days: f("3"),
                country: Some("TW".into()),
            },
            SupplierInput {
                supplier_id: "SUP-B".into(),
                spend: f("150000"),
                otif_pct: f("98"),
                lead_time_days: f("10"),
                lead_time_std_days: f("1"),
                country: Some("JP".into()),
            },
        ];
        let sr = stress::supply_risk_score(&sups).unwrap();
        assert!(sr.single_source_flag);
        assert!(sr.hhi.to_f64() > 7000.0);
    }
}
