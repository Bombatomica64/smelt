//! The emitted number-to-string helper (`runtime/number_format.rs`).

/// What the helper adds to `ryu-js`, which has the layouts and the digits; the
/// parity fixtures `number_text_sweep` and `number_text_ties` check the texts.
#[test]
fn the_helper_adds_the_hole_and_the_console_zero() {
    let text = crate::runtime_prelude::rendered_text(&|_| false);
    for expected in [
        // One helper for both call shapes: a by-value number and the
        // `&f64` a borrowed erased match binds.
        "fn smelt_number_to_string<N: ::std::borrow::Borrow<f64>>(value: N) -> String",
        // A NaN is `NaN`, except the reserved bits a hole of a `number[]` is
        // stored as, which is `undefined`, the value a hole reads as.
        "if smelt_is_number_hole(value) { return \"undefined\".to_owned(); }",
        "const SMELT_NUMBER_HOLE_BITS: u64 = 0x7FF4_0000_0000_0000;",
        // `console.log(-0)` is `-0` where `String(-0)` is `0`.
        "if value == 0.0 && value.is_sign_negative() { return \"-0\".to_owned(); }",
    ] {
        assert!(text.contains(expected), "missing `{expected}`");
    }
}
