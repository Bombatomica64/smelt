//! The twin of `../data.ts`: the same generator, draws and records.
use crate::app::{Customer, Month, Order, OrderStatus, Product, Region};

const REGIONS: [Region; 4] = [Region::North, Region::South, Region::East, Region::West];
const CATEGORIES: [&str; 5] = ["garden", "kitchen", "office", "outdoor", "toys"];

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0 * 48271 % 2_147_483_647;
        (self.0 % u64::from(limit)) as u32
    }
}

pub fn sample_month() -> Month {
    let mut random = Random(20_260_301);

    let products = (0..500)
        .map(|i| Product {
            sku: format!("SKU-{}", 1000 + i),
            category: CATEGORIES[random.below(5) as usize].to_owned(),
            unit_cents: 100 + u64::from(random.below(20_000)),
        })
        .collect();

    let customers = (0..2400)
        .map(|i| {
            let id = if i < 2000 {
                i + 1
            } else {
                1 + random.below(2000)
            };
            Customer {
                id,
                email: format!("user{id}@example.com"),
                name: format!("Customer {}", id * 7919 % 2003),
                region: REGIONS[(id % 4) as usize],
            }
        })
        .collect();

    let mut orders: Vec<Order> = Vec::with_capacity(10_000);
    for i in 0..10_000 {
        if i % 20 == 19 {
            let copy = random.below(orders.len() as u32) as usize;
            orders.push(orders[copy].clone());
            continue;
        }
        let customer_id = 1 + random.below(1900);
        let sku = if random.below(100) == 0 {
            1500 + random.below(9)
        } else {
            1000 + random.below(480)
        };
        orders.push(Order {
            id: 50_000 + i,
            customer_id,
            sku: format!("SKU-{sku}"),
            quantity: 1 + random.below(5),
            region: REGIONS[(customer_id % 4) as usize],
            status: match random.below(100) {
                0..80 => OrderStatus::Paid,
                80..95 => OrderStatus::Pending,
                _ => OrderStatus::Refunded,
            },
        });
    }

    let mut previous_buyers = Vec::new();
    let mut id = 1;
    while id <= 2000 {
        previous_buyers.push(id);
        id += 1 + random.below(3);
    }

    Month {
        orders,
        products,
        customers,
        previous_buyers,
    }
}
