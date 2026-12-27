//! Reading emitted Rust, on text written here: no plan is behind it.

#![expect(clippy::expect_used, reason = "a test fails fast on its own fixture")]

use super::*;

/// A plan for `name` with so many erased parameters and that result.
fn planned(name: &str, parameters: usize, result: bool) -> PlannedSignature {
    serde_json::from_value(serde_json::json!({
        "name": name,
        "owner": name,
        "file": "a.ts",
        "parameters": parameters,
        "result": result,
    }))
    .expect("a signature")
}

/// The program below the runtime, which itself is never read.
fn program(text: &str) -> String {
    format!("fn runtime(value: SmeltUnknown) {{}}\n{PRELUDE_END_MARKER}\n{text}")
}

/// Every way Smelt spells a parameter or a result is read: a payload inside a
/// container, a callback by its bound, a receiver, a result that can throw.
#[test]
fn a_signature_says_what_is_erased_in_it() {
    let text = program(
        "pub(crate) fn plain(a: f64, b: JsString) -> bool {\n}\n\
         fn nested(a: SmeltList<SmeltUnknown>) -> Option<SmeltUnknown> {\n}\n\
         fn callback<T: Clone, F0: Fn(&T, SmeltUnknown) -> f64 + ?Sized>(item: T, run: &F0) -> f64 {\n}\n\
         impl Held {\n    fn method(&self, a: SmeltUnknown) -> Result<f64, SmeltUnknown> {\n    }\n}\n\
         fn arrow(run: Rc<dyn Fn(f64) -> f64>, a: SmeltUnknown) {\n}\n",
    );
    for (name, parameters, result) in [
        ("plain", 0, false),
        ("nested", 1, true),
        ("callback", 1, false),
        ("method", 1, false),
        ("arrow", 1, false),
    ] {
        let read = Emitted::of(&text, &[planned(name, parameters, result)]);
        assert_eq!((read.agree, read.differ), (1, Vec::new()), "`{name}`");
    }
    assert_eq!(
        Emitted::of(&text, &[planned("runtime", 1, false)]).absent,
        1
    );
}

/// The text is evidence of its own: a function emitted erased where the plan
/// says it is typed is a difference, with both sides.
#[test]
fn a_signature_that_is_not_the_planned_one_is_a_difference() {
    let text = program("fn size(value: SmeltUnknown) -> f64 {\n}\n");
    let plan = planned("size", 0, false);
    let read = Emitted::of(&text, std::slice::from_ref(&plan));
    assert_eq!(read.agree, 0);
    assert_eq!(
        read.differ,
        [Difference {
            planned: plan,
            emitted: vec![(1, false)],
        }]
    );
}

/// A conversion is named by what its two types say: one that restores a
/// concrete destination is told from one that keeps an erased payload.
#[test]
fn a_conversion_is_read_from_its_own_signature() {
    let text = program(
        "fn pick(value: SmeltUnknown) -> Point {\n    __smelt_from_unknown_record_0(value)\n}\n\
         fn twice(value: SmeltUnknown) -> Held {\n    \
         let a = __smelt_from_unknown_record_1(value.clone()); __smelt_from_unknown_record_1(value)\n}\n\
         fn __smelt_from_unknown_record_0(smelt_value: SmeltUnknown) -> Point {\n    todo!()\n}\n\
         fn __smelt_from_unknown_record_1(smelt_value: SmeltUnknown) -> Held<SmeltUnknown> {\n    todo!()\n}\n\
         fn __smelt_adapt_record_0(smelt_value: Exact) -> Wide<SmeltUnknown> {\n    todo!()\n}\n",
    );
    let read = Emitted::of(&text, &[]);
    let found: Vec<_> = read
        .helpers
        .iter()
        .map(|helper| {
            (
                helper.name.as_str(),
                helper.operation,
                helper.nested,
                helper.calls,
                helper
                    .used_in
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("__smelt_adapt_record_0", Operation::Erases, true, 0, vec![]),
            (
                "__smelt_from_unknown_record_0",
                Operation::Restores,
                false,
                1,
                vec!["pick"]
            ),
            (
                "__smelt_from_unknown_record_1",
                Operation::Adapts,
                true,
                2,
                vec!["twice"]
            ),
        ]
    );
}
