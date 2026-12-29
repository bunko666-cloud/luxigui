<p align="center">
  <img src="assets/luxigui-logo.png" alt="綠蠵龜 luxigui logo" width="160" />
</p>

<h1 align="center">綠蠵龜 luxigui v0.2.0</h1>

<p align="center">
  <strong>台灣野生動物 PostgreSQL 19 純 Rust 擴充家族 #25</strong><br/>
  零 OpenSSL · 15 支 IMMUTABLE + PARALLEL SAFE + STRICT 純函式 · 庫存優化 × 多倉調撥 × CVRP 配送路徑規劃
</p>

<p align="center">
  <img src="assets/luxigui-hero.jpg" alt="綠蠵龜 luxigui hero" width="760" />
</p>

## 核心特色

- **純 Rust 3-Crate 架構**（`luxigui-core` / `luxigui-pg` / `luxigui-cli`），PG 19.0 與獨立 CLI 共用同一套運算核心，**15/15 函式 JSON 輸出 100% 位元一致**。
- **零 OpenSSL 衛生**：`luxigui.so`（4.0 MiB）與 `luxigui` CLI（1.6 MiB）皆只動態連結 `libc` / `libm` / `libgcc_s`。
- **i128 定點守恆引擎**：6 位小數定點算術（half-up rounding），確保多倉調撥與缺貨比例分攤嚴格守恆、零浮點漂移。
- **嚴格平行安全與 SQLSTATE 22023**：15/15 `lxg_*` 函式標註 `IMMUTABLE + PARALLEL SAFE + STRICT`，異常參數統一拋出標準 `SQLSTATE 22023`。

## 五大模組（15 支 `lxg_*` 純函式）

| 模組 | 函式 | 核心能力 |
|---|---|---|
| **1. 安全庫存、ROP 與 EOQ** | `lxg_safety_stock`, `lxg_eoq`, `lxg_rop_policy` | 精確逆常態分位 z-score、需求與交期雙重變異、Wilson EOQ、`(s, Q)` 與 `(R, S)` 補貨決策 |
| **2. ABC/XYZ 與庫齡週轉** | `lxg_abc_xyz`, `lxg_inventory_aging`, `lxg_turnover_metrics` | Pareto 80/95/100 × CV 9 格矩陣、FIFO/FEFO 批次庫齡與效期風險、週轉率與 DIO |
| **3. 多倉調撥與缺貨分攤** | `lxg_rebalance_warehouses`, `lxg_alloc_shortage` | 最低單位運費跨倉調撥（嚴格庫存守恆）、`priority` / `proportional`（最大餘數守恆）/ `due_date` 分攤 |
| **4. CVRP 配送路徑與裝載** | `lxg_haversine_km`, `lxg_vrp_clarke_wright`, `lxg_route_eta`, `lxg_bin_pack_3d_weight` | WGS-84 大圓距離、Clarke-Wright Savings + 2-opt 路徑優化（直出 ISO 14083 載重 `tonne_km`）、累積 ETA、重量+容積 FFD 裝櫃 |
| **5. 供應鏈壓力測試** | `lxg_bullwhip_index`, `lxg_supply_risk_score`, `lxg_version` | 長鞭效應變異放大率 `Var(orders)/Var(demand)`、供應商 HHI 集中度與 OTIF 綜合風險分數 |

## PostgreSQL 19.0 實機平行效能基準

<p align="center">
  <img src="docs/images/luxigui-bench-chart.png" alt="PG 19.0 Parallel Benchmark" width="760" />
</p>

| 基準測試項目 | 規模 | 1-Worker | 4-Worker (`Workers Launched: 4`) | 平行加速比 |
|---|---|---:|---:|---:|
| `lxg_safety_stock` | 50,000 SKUs | 333.81 ms | **81.05 ms** | **4.12x** |
| `lxg_rebalance_warehouses` | 10,000 多倉網路 | 259.96 ms | **59.61 ms** | **4.36x** |
| `lxg_vrp_clarke_wright` | 2,000 批次台灣 15 站 | 106.44 ms | **27.88 ms** | **3.82x** |

## 四擴充單一 SQL CTE 供應鏈閉環

`kuanwei #23`（MRP 淨需求） × `luxigui #25`（安全庫存、多倉調撥、台灣多站 CVRP） × `zibandie #24`（Scope 3 貨運碳排） × `huanghoudiao #18`（財務差異瀑布）可在同一條 SQL CTE 內完成零殘差閉環：

<p align="center">
  <img src="docs/images/luxigui-vrp-chain-chart.png" alt="4-Extension Supply Chain CTE" width="760" />
</p>

- **台灣 5 站 CVRP（台中總倉 -> 新竹／桃園／台北、台南／高雄）**：總里程由點對點直派 1,271.10 km 降至 **630.35 km**（省 **50.41%**），輸出精確載重延噸公里 **570.44 tonne-km**。
- **無縫銜接 `zibandie` Scope 3**：`zbd_scope3_rollup` 直接算出 Cat.4 上游運輸碳排 **54.76224 kgCO2e**。
- **無縫銜接 `huanghoudiao` 差異瀑布**：原計畫總成本 64,673.23 NTD 降至 **36,407.22 NTD**（淨降本 **-28,266.01 NTD / -43.71%**，零殘差 `residual = 0.0`）。

## 快速安裝與驗證

```bash
# 編譯並測試 core 與 CLI
cargo test -p luxigui-core -p luxigui-cli
cargo build --release -p luxigui-cli

# 編譯並安裝 PostgreSQL 19 擴充
cd crates/luxigui-pg
cargo pgrx package --pg-config /usr/lib/postgresql/19/bin/pg_config --out-dir ../../dist/pg19
```

## 0.2.0：JSON 的未知鍵會報錯

0.1.0 會默默忽略 JSON 裡不認得的鍵，拼錯的選填鍵（例如把 `lot_multiple` 寫成 `lot_mutiple`）會直接用預設值計算。0.2.0 起，所有 JSON 參數裡的物件只要出現不認得的鍵，就以 SQLSTATE `22023` 報錯，訊息會指出鍵名和可用的鍵：

```text
ERROR:  lxg_rop_policy: invalid sku_payload JSON: unknown field `lot_mutiple`, expected one of ...
```

升級：`ALTER EXTENSION luxigui UPDATE TO '0.2.0';`（沒有 SQL 物件變更，只換共用函式庫）。升級前請確認既有呼叫沒有多餘或拼錯的鍵。CLI 讀取 JSON 時也採用相同規則。

## 授權

Apache-2.0
