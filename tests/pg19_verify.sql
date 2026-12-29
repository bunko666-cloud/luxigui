\set ON_ERROR_STOP on

-- 1. Verify all 15 lxg_* functions are IMMUTABLE + PARALLEL SAFE + STRICT
DO $$
DECLARE
  v_total int;
  v_pure int;
  v_code text;
  v_res jsonb;
  v_num numeric;
BEGIN
  SELECT count(*),
         count(*) FILTER (WHERE provolatile = 'i' AND proparallel = 's' AND proisstrict)
    INTO v_total, v_pure
    FROM pg_proc
   WHERE proname LIKE 'lxg_%'
     AND pronamespace = 'public'::regnamespace;

  IF v_total <> 15 OR v_pure <> 15 THEN
    RAISE EXCEPTION 'Expected 15/15 IMMUTABLE+PARALLEL SAFE+STRICT lxg_* functions, got %/%', v_pure, v_total;
  END IF;

  -- 2. Functional checks across all 5 modules (15 functions)
  IF lxg_version() <> 'luxigui 0.2.0' THEN
    RAISE EXCEPTION 'version mismatch: %', lxg_version();
  END IF;

  v_res := lxg_safety_stock(100, 20, 4, 0.5, 0.95);
  IF (v_res->>'lead_time_demand')::numeric <> 400 OR (v_res->>'safety_stock')::numeric <= 0 THEN
    RAISE EXCEPTION 'safety_stock mismatch: %', v_res;
  END IF;

  v_res := lxg_eoq(10000, 200, 4, 50);
  IF (v_res->>'eoq')::numeric <> 1000 OR (v_res->>'annual_logistics_cost')::numeric <> 4000 THEN
    RAISE EXCEPTION 'eoq mismatch: %', v_res;
  END IF;

  v_res := lxg_rop_policy('{"sku":"EV-PACK","policy_type":"sQ","on_hand":350,"on_order":100,"allocated":50,"demand_mean":100,"demand_std":20,"lead_time_days":4,"lead_time_std":0.5,"service_level":0.95,"order_qty":500,"lot_multiple":50}'::jsonb);
  IF NOT (v_res->>'order_triggered')::boolean OR (v_res->>'recommended_order_qty')::numeric <> 500 THEN
    RAISE EXCEPTION 'rop_policy mismatch: %', v_res;
  END IF;

  v_res := lxg_abc_xyz('[{"sku":"S1","annual_value":85000,"demand_mean":100,"demand_std":20},{"sku":"S2","annual_value":10000,"demand_mean":50,"demand_std":40},{"sku":"S3","annual_value":5000,"demand_mean":10,"demand_std":15}]'::jsonb);
  IF v_res->'items'->0->>'cell' <> 'AX' OR v_res->'items'->2->>'cell' <> 'CZ' THEN
    RAISE EXCEPTION 'abc_xyz mismatch: %', v_res;
  END IF;

  v_res := lxg_inventory_aging('[{"lot_id":"L1","sku":"S1","received_date":"2026-12-01","qty":10,"unit_cost":100,"expiry_date":"2027-01-10"},{"lot_id":"L2","sku":"S2","received_date":"2026-05-01","qty":5,"unit_cost":200,"expiry_date":"2026-12-10"}]'::jsonb, '2026-12-22', '[30,60,90,180]'::jsonb);
  IF (v_res->>'obsolete_value')::numeric <> 1000 OR (v_res->>'expired_value')::numeric <> 1000 THEN
    RAISE EXCEPTION 'inventory_aging mismatch: %', v_res;
  END IF;

  v_res := lxg_turnover_metrics(365000, 36500, 365);
  IF (v_res->>'turnover_ratio')::numeric <> 10 OR (v_res->>'dio_days')::numeric <> 36.5 THEN
    RAISE EXCEPTION 'turnover_metrics mismatch: %', v_res;
  END IF;

  v_res := lxg_rebalance_warehouses(
    '[{"warehouse_id":"WH-TPE","on_hand":50,"min_stock":120,"target_stock":150},{"warehouse_id":"WH-TXG","on_hand":300,"min_stock":100,"target_stock":180},{"warehouse_id":"WH-KHH","on_hand":60,"min_stock":100,"target_stock":120}]'::jsonb,
    '[{"from_wh":"WH-TXG","to_wh":"WH-TPE","unit_cost":12},{"from_wh":"WH-TXG","to_wh":"WH-KHH","unit_cost":15}]'::jsonb
  );
  IF NOT (v_res->>'inventory_conserved')::boolean OR (v_res->>'post_deficit_qty')::numeric <> 0 THEN
    RAISE EXCEPTION 'rebalance mismatch: %', v_res;
  END IF;

  v_res := lxg_alloc_shortage(10, '[{"order_id":"O1","requested_qty":10,"priority":2},{"order_id":"O2","requested_qty":10,"priority":1},{"order_id":"O3","requested_qty":10,"priority":3}]'::jsonb, 'proportional');
  IF NOT (v_res->>'conserved')::boolean OR (v_res->>'total_allocated_qty')::numeric <> 10 THEN
    RAISE EXCEPTION 'alloc_shortage mismatch: %', v_res;
  END IF;

  v_num := lxg_haversine_km(24.1477, 120.6736, 25.0330, 121.5654);
  IF v_num < 130 OR v_num > 140 THEN
    RAISE EXCEPTION 'haversine mismatch: %', v_num;
  END IF;

  v_res := lxg_vrp_clarke_wright(
    '{"id":"TXG-DC","lat":24.1477,"lon":120.6736}'::jsonb,
    '[{"id":"TPE","lat":25.0330,"lon":121.5654,"weight_kg":800},{"id":"TYN","lat":24.9936,"lon":121.3010,"weight_kg":600},{"id":"HSZ","lat":24.8138,"lon":120.9675,"weight_kg":500},{"id":"TNN","lat":22.9999,"lon":120.2269,"weight_kg":900},{"id":"KHH","lat":22.6273,"lon":120.3014,"weight_kg":1000}]'::jsonb,
    2000, 600
  );
  IF (v_res->>'route_count')::int <> 2 OR (v_res->>'total_tonne_km')::numeric <= 0 THEN
    RAISE EXCEPTION 'vrp mismatch: %', v_res;
  END IF;

  v_res := lxg_route_eta(
    '{"depot":{"id":"TXG-DC","lat":24.1477,"lon":120.6736},"stops":[{"id":"HSZ","lat":24.8138,"lon":120.9675},{"id":"TPE","lat":25.0330,"lon":121.5654}]}'::jsonb,
    60, 15
  );
  IF (v_res->>'total_service_min')::numeric <> 30 OR (v_res->>'total_duration_min')::numeric <= 30 THEN
    RAISE EXCEPTION 'route_eta mismatch: %', v_res;
  END IF;

  v_res := lxg_bin_pack_3d_weight('[{"id":"PAL-A","weight_kg":600,"volume_l":800,"qty":2},{"id":"PAL-B","weight_kg":400,"volume_l":500,"qty":2}]'::jsonb, 1000, 1500);
  IF (v_res->>'bin_count')::int <> 2 THEN
    RAISE EXCEPTION 'bin_pack mismatch: %', v_res;
  END IF;

  v_res := lxg_bullwhip_index('[100,105,95,102,98]'::jsonb, '[100,130,70,125,75]'::jsonb);
  IF v_res->>'severity_band' <> 'severe' THEN
    RAISE EXCEPTION 'bullwhip mismatch: %', v_res;
  END IF;

  v_res := lxg_supply_risk_score('[{"supplier_id":"SUP-A","spend":850000,"otif_pct":92,"lead_time_days":14,"lead_time_std_days":3},{"supplier_id":"SUP-B","spend":150000,"otif_pct":98,"lead_time_days":10,"lead_time_std_days":1}]'::jsonb);
  IF NOT (v_res->>'single_source_flag')::boolean THEN
    RAISE EXCEPTION 'supply_risk mismatch: %', v_res;
  END IF;

  -- 3. SQLSTATE 22023 error handling tests
  BEGIN
    PERFORM lxg_safety_stock(100, 20, 4, 0, 0.5);
    RAISE EXCEPTION 'expected invalid service_level error';
  EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_code = RETURNED_SQLSTATE;
    IF v_code <> '22023' THEN RAISE EXCEPTION 'expected 22023 for service_level=0.5, got %', v_code; END IF;
  END;

  BEGIN
    PERFORM lxg_safety_stock(-10, 20, 4, 0, 0.95);
    RAISE EXCEPTION 'expected negative demand error';
  EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_code = RETURNED_SQLSTATE;
    IF v_code <> '22023' THEN RAISE EXCEPTION 'expected 22023 for negative demand, got %', v_code; END IF;
  END;

  BEGIN
    PERFORM lxg_vrp_clarke_wright('{"id":"D","lat":24.1,"lon":120.6}'::jsonb, '[{"id":"S1","lat":25.0,"lon":121.5,"weight_kg":3000}]'::jsonb, 2000, 600);
    RAISE EXCEPTION 'expected capacity violation error';
  EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_code = RETURNED_SQLSTATE;
    IF v_code <> '22023' THEN RAISE EXCEPTION 'expected 22023 for capacity violation, got %', v_code; END IF;
  END;

  BEGIN
    PERFORM lxg_alloc_shortage(10, '[{"order_id":"O1","requested_qty":10}]'::jsonb, 'invalid_rule');
    RAISE EXCEPTION 'expected invalid rule error';
  EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_code = RETURNED_SQLSTATE;
    IF v_code <> '22023' THEN RAISE EXCEPTION 'expected 22023 for invalid rule, got %', v_code; END IF;
  END;

  BEGIN
    PERFORM lxg_abc_xyz('{"not":"an_array"}'::jsonb);
    RAISE EXCEPTION 'expected bad JSON error';
  EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_code = RETURNED_SQLSTATE;
    IF v_code <> '22023' THEN RAISE EXCEPTION 'expected 22023 for bad JSON, got %', v_code; END IF;
  END;

  RAISE NOTICE 'ALL_15_FUNCTIONS_PURITY_AND_22023_CHECKS_PASSED';
END $$;

-- 0.2.0: JSON 輸入的未知鍵要報錯（SQLSTATE 22023），訊息指出鍵名
DO $$
DECLARE msg text;
BEGIN
  BEGIN
    PERFORM lxg_rop_policy('{"sku":"EV-PACK","policy_type":"sQ","on_hand":350,"on_order":100,"allocated":50,"demand_mean":100,"demand_std":20,"lead_time_days":4,"lead_time_std":0.5,"service_level":0.95,"order_qty":500,"lot_mutiple":50}'::jsonb);
    RAISE EXCEPTION 'unknown key lot_mutiple was accepted';
  EXCEPTION WHEN SQLSTATE '22023' THEN
    GET STACKED DIAGNOSTICS msg = MESSAGE_TEXT;
    IF position('lot_mutiple' IN msg) = 0 THEN RAISE EXCEPTION 'message does not name the key: %', msg; END IF;
  END;
  RAISE NOTICE 'UNKNOWN_JSON_KEY_CHECK_PASSED';
END $$;
