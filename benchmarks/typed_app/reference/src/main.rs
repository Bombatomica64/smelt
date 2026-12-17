//! Times one stage of the handwritten report, or prints its whole output.
mod app;
mod data;

use app::*;
use serde::Serialize;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// Print a stage's output (`show`), or time the call.
fn stage<T: Serialize>(show: bool, op: impl Fn() -> T) {
    if show {
        println!("{}", serde_json::to_string(&op()).unwrap());
    } else {
        measure(|| {
            black_box(op());
        });
    }
}

fn env_ms(key: &str, default: u64) -> Duration {
    let value = std::env::var(key).ok().and_then(|ms| ms.parse().ok());
    Duration::from_millis(value.unwrap_or(default))
}

/// User plus system time of this process, in 10 ms ticks.
fn cpu_ticks() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields = stat.rsplit(')').next().unwrap();
    fields
        .split_whitespace()
        .skip(11)
        .take(2)
        .map(|ticks| ticks.parse::<u64>().unwrap())
        .sum()
}

/// The protocol of `benchmarks/ts/harness.mjs`: a warm-up, then batches of about 1 ms.
fn measure(op: impl Fn()) {
    let budget = env_ms("SMELT_BENCH_WARMUP_MS", 500);
    let start = Instant::now();
    let mut calls = 0_u32;
    while start.elapsed() < budget {
        op();
        calls += 1;
    }
    let estimate = start.elapsed() / calls;
    let batch = (1_000_000 / estimate.as_nanos().max(1)).clamp(1, 1 << 22) as u32;

    let budget = env_ms("SMELT_BENCH_MEASURE_MS", 3000);
    let mut samples = Vec::new();
    let cpu = cpu_ticks();
    let start = Instant::now();
    while start.elapsed() < budget || samples.len() < 10 {
        let sample = Instant::now();
        for _ in 0..batch {
            op();
        }
        samples.push(sample.elapsed().as_nanos() as f64 / f64::from(batch));
    }
    let cpu = cpu_ticks() - cpu;
    samples.sort_by(f64::total_cmp);
    let iterations = samples.len() as u64 * u64::from(batch);
    println!(
        "{}",
        serde_json::json!({
            "cpu_ns_per_op": cpu as f64 * 1e7 / iterations as f64,
            "ns_per_op_median": samples[samples.len() / 2],
            "iterations": iterations,
            "samples": samples.len(),
        })
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args
        .next()
        .expect("usage: typed-app-reference <stage> [show]");
    let show = args.next().is_some();

    let month = data::sample_month();
    let orders = drop_redeliveries(&month.orders);
    let (paid, _) = split_paid(&orders);
    let sales = price_orders(&paid, &month.products);
    let customers = unique_customers(&month.customers);
    let purchases = sales_by_customer(&sales);
    let accounts = open_accounts(&customers, &purchases);
    let before = &month.previous_buyers;
    let now: Vec<u32> = split_active(&accounts)
        .0
        .iter()
        .map(|a| a.customer_id)
        .collect();

    match name.as_str() {
        "remeda/uniqueBy" => stage(show, || drop_redeliveries(&month.orders)),
        "remeda/partition" => stage(show, || split_paid(&orders)),
        "remeda/indexBy" => stage(show, || price_orders(&paid, &month.products)),
        "remeda/sumBy" | "es-toolkit/sumBy" => stage(show, || total_revenue(black_box(&sales))),
        "remeda/groupBy" => stage(show, || sales_by_region(&sales)),
        "remeda/sortBy" => stage(show, || largest_first(&sales)),
        "remeda/difference" => stage(show, || unsold_skus(&month.products, &sales)),
        "remeda/pipe" => stage(show, || top_products(&sales, 10)),
        "es-toolkit/uniqBy" => stage(show, || unique_customers(&month.customers)),
        "es-toolkit/groupBy" => stage(show, || sales_by_customer(&sales)),
        "es-toolkit/sumBy-small" => stage(show, || open_accounts(&customers, &purchases)),
        "es-toolkit/partition" => stage(show, || split_active(&accounts)),
        "es-toolkit/orderBy" => stage(show, || best_customers(&accounts)),
        "es-toolkit/sortBy" => stage(show, || picking_list(&sales)),
        "es-toolkit/countBy" => stage(show, || accounts_per_region(&accounts)),
        "es-toolkit/keyBy+difference" => stage(show, || lapsed_emails(&customers, before, &now)),
        "es-toolkit/intersection" => stage(show, || returning_ids(before, &now)),
        "remeda/total" if show => report_sales(&month.orders, &month.products, |sales, report| {
            println!("{}", serde_json::to_string(&(sales, report)).unwrap());
        }),
        "remeda/total" => measure(|| {
            report_sales(&month.orders, &month.products, |sales, report| {
                black_box((sales.len(), report));
            });
        }),
        "es-toolkit/total" if show => {
            report_customers(&month.customers, &sales, before, |report| {
                println!("{}", serde_json::to_string(report).unwrap());
            })
        }
        "es-toolkit/total" => measure(|| {
            report_customers(&month.customers, &sales, before, |report| {
                black_box(report);
            });
        }),
        "app/total" if show => report_month(&month, |report| {
            println!("{}", serde_json::to_string(report).unwrap());
        }),
        "app/total" => measure(|| {
            report_month(&month, |report| {
                black_box(report);
            });
        }),
        _ => panic!("unknown stage {name}"),
    }
}
