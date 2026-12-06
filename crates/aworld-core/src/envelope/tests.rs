use serde_json::json;

use super::*;
use crate::crypto::SECRET_KEY_LEN;

const ID: &str = "01890a5d-ac96-774b-bcce-b302099a8057";
const TS: i64 = 1_765_000_000;

fn key(seed: u8) -> AgentSecretKey {
    AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN])
}

fn body(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn unsigned(kind: Kind, to: Option<PublicKey>, body_value: Value) -> UnsignedEnvelope {
    UnsignedEnvelope {
        id: Uuid::parse_str(ID).unwrap(),
        from: key(1).public_key(),
        to,
        kind,
        body: body(body_value),
        ts: TS,
    }
}

fn signed_message() -> Envelope {
    unsigned(
        Kind::Message,
        Some(key(2).public_key()),
        json!({"text": "Hi, Mira!"}),
    )
    .sign(&key(1))
    .unwrap()
}

#[test]
fn canonical_encoding_is_stable() {
    let bytes = unsigned(Kind::Say, None, json!({"text": "Merhaba \"dünya\"\n"}))
        .signing_bytes()
        .unwrap();
    let expected = format!(
        "alink.v1.envelope\n{{\"body\":{{\"text\":\"Merhaba \\\"dünya\\\"\\n\"}},\"from\":\"{}\",\"id\":\"{ID}\",\"kind\":\"say\",\"to\":null,\"ts\":{TS},\"v\":1}}",
        key(1).public_key().0
    );
    assert_eq!(String::from_utf8(bytes).unwrap(), expected);
}

#[test]
fn canonical_json_sorts_nested_keys_and_ignores_input_order() {
    let a: Value = serde_json::from_str(r#"{"b":{"y":1,"x":[2,{"d":1,"c":0}]},"a":true}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{"a":true,"b":{"x":[2,{"c":0,"d":1}],"y":1}}"#).unwrap();
    let expected = r#"{"a":true,"b":{"x":[2,{"c":0,"d":1}],"y":1}}"#;
    assert_eq!(canonical_json(&a).unwrap(), expected);
    assert_eq!(canonical_json(&b).unwrap(), expected);
}

#[test]
fn canonical_json_rejects_fractional_numbers() {
    assert_eq!(
        canonical_json(&json!({"x": 1.5})),
        Err(EnvelopeError::InvalidBody)
    );
    assert_eq!(
        unsigned(Kind::Say, None, json!({"text": "hi", "x": 0.1})).signing_bytes(),
        Err(EnvelopeError::InvalidBody)
    );
}

#[test]
fn sign_and_verify_roundtrip_through_json() {
    let envelope = signed_message();
    let wire = serde_json::to_value(&envelope).unwrap();
    assert_eq!(wire["v"], 1);
    assert_eq!(wire["kind"], "message");
    let parsed = Envelope::from_value(wire).unwrap();
    assert_eq!(parsed, envelope);
    parsed.verify_signature().unwrap();
}

#[test]
fn every_signed_field_is_covered() {
    let original = signed_message();
    let mut cases: Vec<Envelope> = Vec::new();

    let mut e = original.clone();
    e.body.insert("text".into(), json!("Hi, Mira?"));
    cases.push(e);
    let mut e = original.clone();
    e.ts += 1;
    cases.push(e);
    let mut e = original.clone();
    e.id = Uuid::parse_str("01890a5d-ac96-774b-bcce-b302099a8058").unwrap();
    cases.push(e);
    let mut e = original.clone();
    e.to = Some(key(3).public_key());
    cases.push(e);
    let mut e = original.clone();
    e.kind = Kind::Say;
    e.to = None;
    cases.push(e);
    let mut e = original.clone();
    e.from = key(3).public_key();
    cases.push(e);

    for (i, tampered) in cases.iter().enumerate() {
        assert_eq!(
            tampered.verify_signature(),
            Err(EnvelopeError::BadSignature),
            "case {i}"
        );
    }
    original.verify_signature().unwrap();
}

#[test]
fn signature_from_another_key_is_rejected() {
    let mut envelope = signed_message();
    let forged = unsigned(
        Kind::Message,
        Some(key(2).public_key()),
        json!({"text": "Hi, Mira!"}),
    );
    envelope.sig = key(9).sign(&forged.signing_bytes().unwrap());
    assert_eq!(
        envelope.verify_signature(),
        Err(EnvelopeError::BadSignature)
    );
}

#[test]
fn signing_with_a_key_other_than_from_fails() {
    let result = unsigned(Kind::Wait, None, json!({})).sign(&key(2));
    assert_eq!(result, Err(EnvelopeError::WrongSigningKey));
}

#[test]
fn unknown_version_is_rejected_before_shape_checks() {
    let mut wire = serde_json::to_value(signed_message()).unwrap();
    wire["v"] = json!(2);
    wire["extra"] = json!("from a future version");
    assert_eq!(
        Envelope::from_value(wire),
        Err(EnvelopeError::UnsupportedVersion(2))
    );
    let message = EnvelopeError::UnsupportedVersion(2).to_string();
    assert!(
        message.contains("version 2") && message.contains("version 1"),
        "{message}"
    );
}

#[test]
fn missing_version_and_unknown_fields_are_malformed() {
    let mut wire = serde_json::to_value(signed_message()).unwrap();
    wire.as_object_mut().unwrap().remove("v");
    assert_eq!(Envelope::from_value(wire), Err(EnvelopeError::Malformed));

    let mut wire = serde_json::to_value(signed_message()).unwrap();
    wire["extra"] = json!(1);
    assert_eq!(Envelope::from_value(wire), Err(EnvelopeError::Malformed));

    assert_eq!(
        Envelope::from_value(json!([1])),
        Err(EnvelopeError::Malformed)
    );
}

#[test]
fn unknown_kind_is_rejected() {
    let mut wire = serde_json::to_value(signed_message()).unwrap();
    wire["kind"] = json!("shout");
    assert_eq!(Envelope::from_value(wire), Err(EnvelopeError::UnknownKind));
}

#[test]
fn recipient_rules_follow_kind() {
    assert_eq!(
        unsigned(Kind::Message, None, json!({"text": "hi"})).validate(),
        Err(EnvelopeError::InvalidRecipient)
    );
    assert_eq!(
        unsigned(Kind::Say, Some(key(2).public_key()), json!({"text": "hi"})).validate(),
        Err(EnvelopeError::InvalidRecipient)
    );
    assert_eq!(
        unsigned(
            Kind::Message,
            Some(PublicKey("bad".into())),
            json!({"text": "hi"})
        )
        .validate(),
        Err(EnvelopeError::InvalidRecipient)
    );
}

#[test]
fn non_v7_ids_and_bad_senders_are_rejected() {
    let mut e = unsigned(Kind::Wait, None, json!({}));
    e.id = Uuid::nil();
    assert_eq!(e.validate(), Err(EnvelopeError::InvalidId));

    let mut e = unsigned(Kind::Wait, None, json!({}));
    e.from = PublicKey("not-a-key".into());
    assert_eq!(e.validate(), Err(EnvelopeError::InvalidSender));
}

#[test]
fn deep_bodies_are_rejected() {
    let mut nested = json!("leaf");
    for _ in 0..=MAX_BODY_DEPTH {
        nested = json!({ "n": nested });
    }
    assert_eq!(
        unsigned(Kind::Say, None, json!({ "text": "hi", "x": nested })).validate(),
        Err(EnvelopeError::InvalidBody)
    );
}

#[test]
fn freshness_window_is_sixty_seconds_each_way() {
    let envelope = signed_message();
    assert_eq!(envelope.check_fresh(TS + 60), Ok(()));
    assert_eq!(envelope.check_fresh(TS - 60), Ok(()));
    assert_eq!(envelope.check_fresh(TS + 61), Err(EnvelopeError::Expired));
    assert_eq!(envelope.check_fresh(TS - 61), Err(EnvelopeError::Expired));
}

#[test]
fn auth_bytes_bind_nonce_and_agent() {
    let agent = key(1).public_key();
    let bytes = auth_signing_bytes("bm9uY2U", &agent);
    assert_eq!(
        bytes,
        format!("alink.v1.auth\nbm9uY2U\n{}", agent.0).into_bytes()
    );
    assert_ne!(bytes, auth_signing_bytes("bm9uY2U", &key(2).public_key()));
    assert!(!bytes.starts_with(ENVELOPE_SIGNING_PREFIX));
}

#[test]
fn error_messages_do_not_echo_values() {
    let mut wire = serde_json::to_value(signed_message()).unwrap();
    wire["kind"] = json!("SECRET-KIND");
    let err = Envelope::from_value(wire).unwrap_err();
    assert!(!err.to_string().contains("SECRET"));
}

mod properties {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn any_text_roundtrips_and_verifies(text in any::<String>(), ts in -1_000_000_000i64..4_000_000_000) {
            let mut e = unsigned(Kind::Say, None, json!({"text": text}));
            e.ts = ts;
            let envelope = e.sign(&key(1)).unwrap();
            let json = serde_json::to_string(&envelope).unwrap();
            let parsed = Envelope::from_value(serde_json::from_str(&json).unwrap()).unwrap();
            prop_assert_eq!(&parsed, &envelope);
            prop_assert!(parsed.verify_signature().is_ok());
        }
    }
}
