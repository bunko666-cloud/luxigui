use luxigui_core::model::RopPolicyInput;

#[test]
fn unknown_key_is_rejected_with_key_name() {
    let err = serde_json::from_str::<RopPolicyInput>(r#"{"sku":"S1","lot_mutiple":50}"#)
        .expect_err("lot_mutiple is a typo");
    let msg = err.to_string();
    assert!(msg.contains("unknown field `lot_mutiple`"), "{msg}");
}
