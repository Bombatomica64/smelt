//! es-toolkit benchmark cases, Rust side.
//!
//! Every non-`_typed` case here has a twin in the es-toolkit entry of `benchmarks/ts/cases.mjs`; the `_typed` rows are Rust-only instantiations:
//! same input data, same library call, same checksum fold. Inputs are built once,
//! outside the timed closure, so what is measured is the library call and nothing else.
//!
//! es-toolkit's generated surface is mostly *typed* — `camelCase` comes out as
//! `fn(String) -> String`, `chunk` as `fn(SmeltList<SmeltUnknown>, f64)`, and there is
//! a family of generic
//! `fn f<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown>(...)`. Where a
//! function is generic, two cases are registered: the `SmeltUnknown` instantiation
//! that erased callers get, and (suffix `_typed`) a concrete `f64` or `Rec`
//! instantiation. The gap between them is the cost of erasure.
//!
//! Callback closures below take their array parameter as `&SmeltList<..>`: a list-typed
//! callback parameter is passed by shared reference, because by value it cost a full
//! deep copy of the list on every element.

use super::smelt_bench_harness::*;
use super::smelt_bench_entry::*;
use super::*;

/// Fold an erased list of erased values.
fn hash_list(h: u32, list: &SmeltList<SmeltUnknown>) -> u32 {
    let mut acc = mix(h, list.len() as u32);
    for v in list.iter() {
        acc = hash_unknown(acc, &v);
    }
    acc
}

/// Folds a string-keyed record the way the JS side folds the object it gets back:
/// size, then each key and value in insertion order (`hash_unknown`'s object fold).
fn hash_record<V: Clone>(h: u32, record: &SmeltPropKeyRecord<V>, value: impl Fn(u32, &V) -> u32) -> u32 {
    let entries = record.string_entries();
    let mut acc = mix(h, entries.len() as u32);
    for (k, v) in &entries {
        acc = hash_string(acc, k);
        acc = value(acc, v);
    }
    acc
}

const N: usize = 10_000;
const N_SMALL: usize = 2_000;
const N_STR: usize = 5_000;

/// Run one named case, or return `None` if this crate does not define it.
pub fn run_case(name: &str) -> Option<Measurement> {
    Some(match name {
        // --- array shaping ---
        "chunk" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(numbers(N, 1));
            measure(
                || entry_chunk(data.clone(), 7.0).unwrap(),
                |out: &SmeltList<SmeltList<SmeltUnknown>>| {
                    let mut h = mix(0, out.len() as u32);
                    for inner in out.iter() {
                        h = hash_list(h, &inner);
                    }
                    h
                },
            )
        }
        "unique" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(numbers(N, 2));
            measure(|| entry_uniq::<SmeltUnknown>(data.clone()), |out| hash_list(0, out))
        }
        "unique_typed" => {
            // The instantiation a caller with a real `number[]` gets: no tag, no
            // erasure, monomorphized comparisons.
            let data: SmeltList<f64> = SmeltList::from(
                numbers(N, 2).into_iter().map(|v| match v { SmeltUnknown::Number(n) => n, _ => 0.0 }).collect::<Vec<_>>(),
            );
            measure(
                || entry_uniq::<f64>(data.clone()),
                |out: &SmeltList<f64>| {
                    let mut h = mix(0, out.len() as u32);
                    for v in out.iter() {
                        h = hash_number(h, v);
                    }
                    h
                },
            )
        }
        "flatten" => {
            let nested: SmeltList<SmeltUnknown> = SmeltList::from(
                (0..1000)
                    .map(|i| arr(numbers(10, 3 + i as u32)))
                    .collect::<Vec<_>>(),
            );
            measure(
                || entry_flatten(nested.clone(), Some(1.0)),
                |out| hash_list(0, out),
            )
        }
        "zip" => {
            let pair: SmeltList<SmeltList<SmeltUnknown>> = SmeltList::from(vec![
                SmeltList::from(numbers(N, 4)),
                SmeltList::from(numbers(N, 5)),
            ]);
            measure(
                || entry_zip(pair.clone()),
                |out: &SmeltList<SmeltList<SmeltUnknown>>| {
                    let mut h = mix(0, out.len() as u32);
                    for inner in out.iter() {
                        h = hash_list(h, &inner);
                    }
                    h
                },
            )
        }

        // --- set-like ---
        "difference" => {
            let a: SmeltList<SmeltUnknown> = SmeltList::from(numbers(N / 2, 6));
            let b: SmeltList<SmeltUnknown> = SmeltList::from(numbers(N / 2, 7));
            measure(
                || entry_difference::<SmeltUnknown>(a.clone(), b.clone()),
                |out| hash_list(0, out),
            )
        }
        "intersection" => {
            let a: SmeltList<SmeltUnknown> = SmeltList::from(numbers(N / 2, 6));
            let b: SmeltList<SmeltUnknown> = SmeltList::from(numbers(N / 2, 7));
            measure(
                || entry_intersection::<SmeltUnknown>(a.clone(), b.clone()),
                |out| hash_list(0, out),
            )
        }

        // --- keyed aggregation (callback-taking) ---
        "group_by" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(records(N, 8));
            let key = |item: &SmeltUnknown, _i: f64, _all: &SmeltList<SmeltUnknown>| field(item, "group");
            measure(|| entry_group_by(data.clone(), &key), |out| hash_record(0, out, |h, v| hash_list(h, v)))
        }
        "count_by" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(records(N, 8));
            let key = |item: &SmeltUnknown, _i: f64, _all: &SmeltList<SmeltUnknown>| field(item, "group");
            measure(|| entry_count_by(data.clone(), &key), |out| hash_record(0, out, |h, v| hash_number(h, *v)))
        }
        "unique_by" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(records(N, 8));
            let key = |item: &SmeltUnknown, _i: f64, _all: &SmeltList<SmeltUnknown>| field(item, "group");
            measure(|| entry_uniq_by(data.clone(), &key), |out| hash_list(0, out))
        }
        "unique_by_typed" => {
            // Same input and fold as unique_by. Convert only the output of the
            // single untimed checksum call, keeping both T and K concrete.
            let data: SmeltList<Rec> = SmeltList::from(records(N, 8).iter().map(Rec::from_unknown_record).collect::<Vec<_>>());
            let key = |item: &Rec, _i: f64, _all: &SmeltList<Rec>| item.group.clone();
            measure(|| entry_uniq_by(data.clone(), &key), |out| {
                out.iter().fold(mix(0, out.len() as u32), |h, item| hash_unknown(h, &item.into_smelt_unknown()))
            })
        }
        "sum_by" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(records(N, 8));
            let get = |item: &SmeltUnknown, _i: f64| match field(item, "value") {
                SmeltUnknown::Number(n) => n,
                _ => 0.0,
            };
            measure(
                || entry_sum_by::<SmeltUnknown, _>(data.clone(), &get),
                |out: &f64| hash_number(0, *out),
            )
        }
        "sum_by_typed" => {
            // The same generated `sum_by` at `T = Rec`, a plain struct: the type a
            // hand port gives the `{id, group, value, flag}` records. Same records,
            // same seed, same callback, so the checksum equals `sum_by`'s. A
            // struct element is where a per-element copy costs an allocation (the
            // `group` String), which is what this row prices.
            let data: SmeltList<Rec> = SmeltList::from(records(N, 8).iter().map(Rec::from_unknown_record).collect::<Vec<_>>());
            let get = |item: &Rec, _i: f64| item.value;
            measure(|| entry_sum_by::<Rec, _>(data.clone(), &get), |out: &f64| hash_number(0, *out))
        }
        "count_by_typed" => {
            // `count_by` at `T = Rec`, keyed by the `group` field: same records and
            // key as `count_by`, so the checksum equals its. Prices the element
            // read and the keyed-record update without erasure.
            let data: SmeltList<Rec> = SmeltList::from(records(N, 8).iter().map(Rec::from_unknown_record).collect::<Vec<_>>());
            let key = |item: &Rec, _i: f64, _all: &SmeltList<Rec>| item.group.clone();
            measure(|| entry_count_by(data.clone(), &key), |out| hash_record(0, out, |h, v| hash_number(h, *v)))
        }
        "partition" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(records(N, 8));
            let pred = |item: &SmeltUnknown, _i: f64, _all: &SmeltList<SmeltUnknown>| {
                matches!(field(item, "flag"), SmeltUnknown::Bool(true))
            };
            measure(
                || entry_partition::<SmeltUnknown, _>(data.clone(), &pred),
                // es-toolkit's `partition` returns a 2-tuple here but a 2-element
                // array in JS, so fold the outer length first to match the JS side's
                // `hashValue` on `[truthy, falsy]`.
                |(yes, no): &(SmeltList<SmeltUnknown>, SmeltList<SmeltUnknown>)| {
                    hash_list(hash_list(mix(0, 2), yes), no)
                },
            )
        }
        "chunk_typed" => {
            // `chunk` only became callable at a concrete `T` once the throw-payload
            // exemption landed: a single `throw new Error(..)` used to disqualify the
            // whole function from real generics, so this row could not be written
            // before that change. It is the direct measurement of what that
            // exemption buys — same source, same work, tag removed.
            let data: SmeltList<f64> = SmeltList::from(
                numbers(N, 1).into_iter().map(|v| match v { SmeltUnknown::Number(n) => n, _ => 0.0 }).collect::<Vec<_>>(),
            );
            measure(
                || entry_chunk::<f64>(data.clone(), 7.0).unwrap(),
                |out: &SmeltList<SmeltList<f64>>| {
                    let mut h = mix(0, out.len() as u32);
                    for inner in out.iter() {
                        h = mix(h, inner.len() as u32);
                        for v in inner.iter() {
                            h = hash_number(h, v);
                        }
                    }
                    h
                },
            )
        }
        "partition_typed" => {
            // The same call as `partition`, monomorphized at `T = f64` instead of
            // `T = SmeltUnknown`. `partition` is already emitted generic, so this
            // row prices ERASURE on its own: identical source, identical shape of
            // work, one with a tag on every element and one without. It is the
            // control the erasure stages are judged against, and it exists before
            // any of them so the comparison cannot be built to flatter a change.
            let data: SmeltList<f64> = SmeltList::from(
                numbers(N, 8).into_iter().map(|v| match v { SmeltUnknown::Number(n) => n, _ => 0.0 }).collect::<Vec<_>>(),
            );
            let pred = |item: &f64, _i: f64, _all: &SmeltList<f64>| *item as u32 % 2 == 0;
            measure(
                || entry_partition::<f64, _>(data.clone(), &pred),
                |(yes, no): &(SmeltList<f64>, SmeltList<f64>)| {
                    let mut h = mix(0, 2);
                    h = mix(h, yes.len() as u32);
                    for v in yes.iter() {
                        h = hash_number(h, v);
                    }
                    h = mix(h, no.len() as u32);
                    for v in no.iter() {
                        h = hash_number(h, v);
                    }
                    h
                },
            )
        }
        "sort_by" => {
            let data: SmeltList<SmeltUnknown> = SmeltList::from(records(N, 8));
            let criteria: SmeltList<SmeltUnknown> =
                SmeltList::from(vec![SmeltUnknown::String("value".into())]);
            measure(
                || entry_sort_by(data.clone(), criteria.clone()),
                |out| hash_list(0, out),
            )
        }

        // --- deep structural work ---
        "deep_equal" => {
            let a = arr(records(N_SMALL, 9));
            let b = arr(records(N_SMALL, 9));
            measure(|| entry_is_equal(a.clone(), b.clone()).unwrap(), |out: &bool| hash_bool(0, *out))
        }
        "clone_deep" => {
            let a = arr(records(N_SMALL, 9));
            measure(|| entry_clone_deep(a.clone()).unwrap(), |out| hash_unknown(0, out))
        }

        // --- strings ---
        "camel_case" => {
            let data: Vec<JsString> = strings(N_STR, 10)
                .into_iter()
                .map(|v| match v { SmeltUnknown::String(s) => s, _ => JsString::new() })
                .collect();
            measure(
                || data.iter().map(|s| entry_camel_case(s.clone())).collect::<Vec<_>>(),
                |out: &Vec<JsString>| {
                    let mut h = mix(0, out.len() as u32);
                    for s in out {
                        h = hash_string(h, s);
                    }
                    h
                },
            )
        }
        "kebab_case" => {
            let data: Vec<JsString> = strings(N_STR, 10)
                .into_iter()
                .map(|v| match v { SmeltUnknown::String(s) => s, _ => JsString::new() })
                .collect();
            measure(
                || data.iter().map(|s| entry_kebab_case(s.clone())).collect::<Vec<_>>(),
                |out: &Vec<JsString>| {
                    let mut h = mix(0, out.len() as u32);
                    for s in out {
                        h = hash_string(h, s);
                    }
                    h
                },
            )
        }

        _ => return None,
    })
}

/// Every case this crate knows how to run, in report order.
pub const CASES: &[&str] = &[
    "chunk", "unique", "unique_typed", "flatten", "zip",
    "partition_typed", "chunk_typed",
    "difference", "intersection",
    "group_by", "count_by", "count_by_typed", "unique_by", "unique_by_typed", "sum_by", "sum_by_typed", "partition", "sort_by",
    "deep_equal", "clone_deep",
    "camel_case", "kebab_case",
];

/// The benchmark record as a hand port types it: a struct, not an erased object.
#[derive(Clone, Default)]
pub struct Rec {
    pub id: f64,
    pub group: String,
    pub value: f64,
    pub flag: bool,
}

impl Rec {
    /// The struct twin of one `records()` object.
    fn from_unknown_record(record: &SmeltUnknown) -> Self {
        let number = |key| match field(record, key) { SmeltUnknown::Number(n) => n, _ => 0.0 };
        Rec {
            id: number("id"),
            group: match field(record, "group") { SmeltUnknown::String(s) => s.to_string(), _ => String::new() },
            value: number("value"),
            flag: matches!(field(record, "flag"), SmeltUnknown::Bool(true)),
        }
    }
}

impl IntoSmeltUnknown for Rec {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Object(SmeltObject::new(vec![
            ("id".to_owned(), SmeltUnknown::Number(self.id)),
            ("group".to_owned(), SmeltUnknown::String(self.group.into())),
            ("value".to_owned(), SmeltUnknown::Number(self.value)),
            ("flag".to_owned(), SmeltUnknown::Bool(self.flag)),
        ]))
    }
}

impl SmeltFromUnknown for Rec {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { Rec::from_unknown_record(&value) }
}
