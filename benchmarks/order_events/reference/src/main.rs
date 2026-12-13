//! Typed, synchronous projection of a trusted order event log.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hint::black_box;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    event_id: u64,
    order_id: u64,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Action {
    Placed { customer: String, cents: u64 },
    Paid { cents: u64 },
    Shipped { tracking: String },
    Cancelled,
}

enum Status {
    Pending,
    Paid,
    Shipped,
    Cancelled,
}

struct Order<'a> {
    customer: &'a str,
    cents: u64,
    status: Status,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Notice<'a> {
    customer: &'a str,
    order_id: u64,
    tracking: &'a str,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    orders: usize,
    paid_cents: u64,
    shipped: usize,
    cancelled: usize,
    duplicates: usize,
    rejected: usize,
}

fn replay<'a>(events: &'a [Event], mut notify: impl FnMut(Notice<'a>)) -> Report {
    let mut report = Report::default();
    let mut seen = HashSet::with_capacity(events.len());
    let mut orders = HashMap::<u64, Order>::new();
    for event in events {
        if !seen.insert(event.event_id) {
            report.duplicates += 1;
            continue;
        }
        let id = event.order_id;
        match (&event.action, orders.get_mut(&id)) {
            (Action::Placed { customer, cents }, None) if *cents > 0 => {
                orders.insert(
                    id,
                    Order {
                        customer,
                        cents: *cents,
                        status: Status::Pending,
                    },
                );
            }
            (Action::Paid { cents }, Some(order))
                if matches!(order.status, Status::Pending) && order.cents == *cents =>
            {
                order.status = Status::Paid;
                report.paid_cents += cents;
            }
            (Action::Shipped { tracking }, Some(order)) if matches!(order.status, Status::Paid) => {
                order.status = Status::Shipped;
                report.shipped += 1;
                notify(Notice {
                    customer: order.customer,
                    order_id: id,
                    tracking,
                });
            }
            (Action::Cancelled, Some(order)) if matches!(order.status, Status::Pending) => {
                order.status = Status::Cancelled;
                report.cancelled += 1;
            }
            _ => report.rejected += 1,
        }
    }
    report.orders = orders.len();
    report
}

#[derive(Serialize)]
struct Delivery<'a> {
    report: Report,
    notices: Vec<Notice<'a>>,
}

fn deliver(events: &[Event]) -> Delivery<'_> {
    let mut notices = Vec::new();
    let report = replay(events, |notice| notices.push(notice));
    Delivery { report, notices }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::var("ORDER_EVENTS")?;
    let events: Vec<Event> = serde_json::from_str(&input)?;
    let json = std::env::var("MODE").as_deref() == Ok("json");
    println!("{}", serde_json::to_string(&deliver(&events))?);
    for duration in [300, 1200] {
        let start = Instant::now();
        let mut iterations = 0_u64;
        let mut checksum = 0_u64;
        while start.elapsed() < Duration::from_millis(duration) {
            checksum += if json {
                let parsed: Vec<Event> = serde_json::from_str(black_box(&input))?;
                let output = serde_json::to_string(&deliver(&parsed))?;
                black_box(output).len() as u64
            } else {
                let output = black_box(deliver(black_box(&events)));
                output.report.paid_cents + (output.report.rejected + output.notices.len()) as u64
            };
            iterations += 1;
        }
        let elapsed = start.elapsed().as_millis();
        println!(
            "{}",
            serde_json::json!({"iterations": iterations, "checksum": checksum, "elapsed": elapsed})
        );
    }
    Ok(())
}
