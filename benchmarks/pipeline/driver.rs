use super::{IntoSmeltUnknown, Row, SmeltFromUnknown, SmeltList, harness, select_rows};

pub(super) fn run() {
    let rows = SmeltList::from(
        harness::records(10_000, 8)
            .into_iter()
            .map(Row::smelt_from_unknown)
            .collect::<Vec<_>>(),
    );
    let m = harness::measure(
        || select_rows(rows.clone()),
        |out| {
            out.iter()
                .fold(harness::mix(0, out.len() as u32), |h, item| {
                    harness::hash_unknown(h, &item.into_smelt_unknown())
                })
        },
    );
    println!(
        r#"{{"checksum":{},"cpu_ns_per_op":{},"ns_per_op_median":{},"iterations":{},"samples":{}}}"#,
        m.checksum,
        m.cpu_ns_per_op.unwrap(),
        m.ns_per_op_median,
        m.iterations,
        m.samples
    );
}
