use clap::{Parser, Subcommand};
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
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "luxigui",
    version = env!("CARGO_PKG_VERSION"),
    about = "Green Sea Turtle (luxigui) — Pure-Rust Inventory Optimization, Rebalancing & VRP CLI"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Version,
    SafetyStock {
        #[arg(long)]
        demand_mean: String,
        #[arg(long)]
        demand_std: String,
        #[arg(long)]
        lead_time_days: String,
        #[arg(long)]
        lead_time_std: String,
        #[arg(long)]
        service_level: String,
    },
    Eoq {
        #[arg(long)]
        annual_demand: String,
        #[arg(long)]
        ordering_cost: String,
        #[arg(long)]
        holding_cost_per_unit: String,
        #[arg(long)]
        unit_price: String,
    },
    RopPolicy {
        #[arg(long)]
        sku_payload: String,
    },
    AbcXyz {
        #[arg(long)]
        items: String,
    },
    InventoryAging {
        #[arg(long)]
        lots: String,
        #[arg(long)]
        as_of_date: String,
        #[arg(long)]
        buckets_days: String,
    },
    TurnoverMetrics {
        #[arg(long)]
        cogs: String,
        #[arg(long)]
        avg_inventory: String,
        #[arg(long)]
        period_days: String,
    },
    RebalanceWarehouses {
        #[arg(long)]
        warehouses: String,
        #[arg(long)]
        transfer_costs: String,
    },
    AllocShortage {
        #[arg(long)]
        available_qty: String,
        #[arg(long)]
        orders: String,
        #[arg(long)]
        rule: String,
    },
    HaversineKm {
        #[arg(long)]
        lat1: String,
        #[arg(long)]
        lon1: String,
        #[arg(long)]
        lat2: String,
        #[arg(long)]
        lon2: String,
    },
    VrpClarkeWright {
        #[arg(long)]
        depot: String,
        #[arg(long)]
        stops: String,
        #[arg(long)]
        vehicle_capacity: String,
        #[arg(long)]
        max_route_km: String,
    },
    RouteEta {
        #[arg(long)]
        route: String,
        #[arg(long)]
        avg_speed_kmh: String,
        #[arg(long)]
        stop_service_min: String,
    },
    BinPack {
        #[arg(long)]
        items: String,
        #[arg(long)]
        max_weight_kg: String,
        #[arg(long)]
        max_volume_l: String,
    },
    BullwhipIndex {
        #[arg(long)]
        demand_series: String,
        #[arg(long)]
        order_series: String,
    },
    SupplyRiskScore {
        #[arg(long)]
        suppliers: String,
    },
}

fn parse_json<T: DeserializeOwned>(raw: &str) -> Result<T, LxgError> {
    serde_json::from_str(raw).map_err(|e| LxgError::new(format!("invalid JSON: {}", e)))
}

fn print_json<T: Serialize>(res: Result<T, LxgError>) -> ExitCode {
    match res {
        Ok(val) => match serde_json::to_string(&val) {
            Ok(s) => {
                println!("{}", s);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {}", e);
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("error: {}", e);
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Version => {
            println!("{}", VERSION);
            ExitCode::SUCCESS
        }
        Commands::SafetyStock {
            demand_mean,
            demand_std,
            lead_time_days,
            lead_time_std,
            service_level,
        } => {
            let res = (|| {
                safety_stock(
                    Fixed::parse_str(&demand_mean)?,
                    Fixed::parse_str(&demand_std)?,
                    Fixed::parse_str(&lead_time_days)?,
                    Fixed::parse_str(&lead_time_std)?,
                    Fixed::parse_str(&service_level)?,
                )
            })();
            print_json(res)
        }
        Commands::Eoq {
            annual_demand,
            ordering_cost,
            holding_cost_per_unit,
            unit_price,
        } => {
            let res = (|| {
                eoq(
                    Fixed::parse_str(&annual_demand)?,
                    Fixed::parse_str(&ordering_cost)?,
                    Fixed::parse_str(&holding_cost_per_unit)?,
                    Fixed::parse_str(&unit_price)?,
                )
            })();
            print_json(res)
        }
        Commands::RopPolicy { sku_payload } => {
            let res = parse_json::<RopPolicyInput>(&sku_payload).and_then(|p| rop_policy(&p));
            print_json(res)
        }
        Commands::AbcXyz { items } => {
            let res = parse_json::<Vec<AbcXyzItemInput>>(&items).and_then(|v| abc_xyz(&v));
            print_json(res)
        }
        Commands::InventoryAging {
            lots,
            as_of_date,
            buckets_days,
        } => {
            let res = (|| {
                let l = parse_json::<Vec<InventoryLotInput>>(&lots)?;
                let b = parse_json::<Vec<i64>>(&buckets_days)?;
                inventory_aging(&l, &as_of_date, &b)
            })();
            print_json(res)
        }
        Commands::TurnoverMetrics {
            cogs,
            avg_inventory,
            period_days,
        } => {
            let res = (|| {
                turnover_metrics(
                    Fixed::parse_str(&cogs)?,
                    Fixed::parse_str(&avg_inventory)?,
                    Fixed::parse_str(&period_days)?,
                )
            })();
            print_json(res)
        }
        Commands::RebalanceWarehouses {
            warehouses,
            transfer_costs,
        } => {
            let res = (|| {
                let w = parse_json::<Vec<WarehouseStateInput>>(&warehouses)?;
                let t = parse_json::<Vec<TransferCostInput>>(&transfer_costs)?;
                rebalance_warehouses(&w, &t)
            })();
            print_json(res)
        }
        Commands::AllocShortage {
            available_qty,
            orders,
            rule,
        } => {
            let res = (|| {
                let a = Fixed::parse_str(&available_qty)?;
                let o = parse_json::<Vec<ShortageOrderInput>>(&orders)?;
                alloc_shortage(a, &o, &rule)
            })();
            print_json(res)
        }
        Commands::HaversineKm {
            lat1,
            lon1,
            lat2,
            lon2,
        } => {
            let res = (|| {
                haversine_km(
                    Fixed::parse_str(&lat1)?,
                    Fixed::parse_str(&lon1)?,
                    Fixed::parse_str(&lat2)?,
                    Fixed::parse_str(&lon2)?,
                )
            })();
            match res {
                Ok(v) => {
                    println!("{}", v.to_decimal_string());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    ExitCode::FAILURE
                }
            }
        }
        Commands::VrpClarkeWright {
            depot,
            stops,
            vehicle_capacity,
            max_route_km,
        } => {
            let res = (|| {
                let d = parse_json::<GeoPoint>(&depot)?;
                let s = parse_json::<Vec<DeliveryStop>>(&stops)?;
                let c = Fixed::parse_str(&vehicle_capacity)?;
                let m = Fixed::parse_str(&max_route_km)?;
                vrp_clarke_wright(&d, &s, c, m)
            })();
            print_json(res)
        }
        Commands::RouteEta {
            route,
            avg_speed_kmh,
            stop_service_min,
        } => {
            let res = (|| {
                let r = parse_json::<RouteEtaInput>(&route)?;
                let sp = Fixed::parse_str(&avg_speed_kmh)?;
                let sv = Fixed::parse_str(&stop_service_min)?;
                route_eta(&r, sp, sv)
            })();
            print_json(res)
        }
        Commands::BinPack {
            items,
            max_weight_kg,
            max_volume_l,
        } => {
            let res = (|| {
                let it = parse_json::<Vec<PackItemInput>>(&items)?;
                let mw = Fixed::parse_str(&max_weight_kg)?;
                let mv = Fixed::parse_str(&max_volume_l)?;
                bin_pack_3d_weight(&it, mw, mv)
            })();
            print_json(res)
        }
        Commands::BullwhipIndex {
            demand_series,
            order_series,
        } => {
            let res = (|| {
                let d = parse_json::<Vec<Fixed>>(&demand_series)?;
                let o = parse_json::<Vec<Fixed>>(&order_series)?;
                bullwhip_index(&d, &o)
            })();
            print_json(res)
        }
        Commands::SupplyRiskScore { suppliers } => {
            let res = parse_json::<Vec<SupplierInput>>(&suppliers).and_then(|s| supply_risk_score(&s));
            print_json(res)
        }
    }
}
