//! The sales report of `../app`, written directly in Rust.
use indexmap::IndexMap;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    North,
    South,
    East,
    West,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderStatus {
    Paid,
    Pending,
    Refunded,
}

pub struct Product {
    pub sku: String,
    pub category: String,
    pub unit_cents: u64,
}

#[derive(Serialize)]
pub struct Customer {
    pub id: u32,
    pub email: String,
    pub name: String,
    pub region: Region,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub id: u32,
    pub customer_id: u32,
    pub sku: String,
    pub quantity: u32,
    pub region: Region,
    pub status: OrderStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sale<'a> {
    pub order_id: u32,
    pub customer_id: u32,
    pub sku: &'a str,
    pub category: &'a str,
    pub region: Region,
    pub quantity: u32,
    pub revenue_cents: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductTotal<'a> {
    pub sku: &'a str,
    pub units: u32,
    pub revenue_cents: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account<'a> {
    pub customer_id: u32,
    pub name: &'a str,
    pub region: Region,
    pub orders: usize,
    pub spent_cents: u64,
}

pub struct Month {
    pub orders: Vec<Order>,
    pub products: Vec<Product>,
    pub customers: Vec<Customer>,
    pub previous_buyers: Vec<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionTotal {
    region: Region,
    sales: usize,
    revenue_cents: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesReport<'a> {
    revenue_cents: u64,
    open_orders: usize,
    regions: Vec<RegionTotal>,
    largest_sales: Vec<&'a Sale<'a>>,
    top_products: Vec<ProductTotal<'a>>,
    unsold_skus: Vec<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerReport<'a> {
    best: Vec<&'a Account<'a>>,
    active_per_region: IndexMap<Region, usize>,
    dormant: usize,
    returning: usize,
    lapsed_emails: Vec<&'a str>,
    first_picks: Vec<u32>,
}

#[derive(Serialize)]
pub struct MonthReport<'a> {
    sales: &'a SalesReport<'a>,
    customers: &'a CustomerReport<'a>,
}

pub fn drop_redeliveries(orders: &[Order]) -> Vec<&Order> {
    let mut seen = HashSet::with_capacity(orders.len());
    orders
        .iter()
        .filter(|order| seen.insert(order.id))
        .collect()
}

pub fn split_paid<'a>(orders: &[&'a Order]) -> (Vec<&'a Order>, Vec<&'a Order>) {
    orders
        .iter()
        .partition(|order| order.status == OrderStatus::Paid)
}

pub fn price_orders<'a>(paid: &[&'a Order], products: &'a [Product]) -> Vec<Sale<'a>> {
    let by_sku: HashMap<&str, &Product> = products.iter().map(|p| (p.sku.as_str(), p)).collect();
    paid.iter()
        .filter_map(|order| {
            let product = by_sku.get(order.sku.as_str())?;
            Some(Sale {
                order_id: order.id,
                customer_id: order.customer_id,
                sku: &order.sku,
                category: &product.category,
                region: order.region,
                quantity: order.quantity,
                revenue_cents: u64::from(order.quantity) * product.unit_cents,
            })
        })
        .collect()
}

pub fn total_revenue<'a>(sales: impl IntoIterator<Item = &'a Sale<'a>>) -> u64 {
    sales.into_iter().map(|sale| sale.revenue_cents).sum()
}

pub fn sales_by_region<'a>(sales: &'a [Sale<'a>]) -> IndexMap<Region, Vec<&'a Sale<'a>>> {
    let mut groups: IndexMap<_, Vec<_>> = IndexMap::new();
    for sale in sales {
        groups.entry(sale.region).or_default().push(sale);
    }
    groups
}

pub fn largest_first<'a>(sales: &'a [Sale<'a>]) -> Vec<&'a Sale<'a>> {
    let mut sorted: Vec<_> = sales.iter().collect();
    sorted.sort_by_key(|sale| (Reverse(sale.revenue_cents), sale.order_id));
    sorted
}

pub fn top_products<'a>(sales: &[Sale<'a>], limit: usize) -> Vec<ProductTotal<'a>> {
    let mut totals: HashMap<&str, ProductTotal> = HashMap::new();
    for sale in sales {
        let total = totals.entry(sale.sku).or_insert(ProductTotal {
            sku: sale.sku,
            units: 0,
            revenue_cents: 0,
        });
        total.units += sale.quantity;
        total.revenue_cents += sale.revenue_cents;
    }
    let mut totals: Vec<_> = totals.into_values().collect();
    totals.sort_by_key(|total| (Reverse(total.revenue_cents), total.sku));
    totals.truncate(limit);
    totals
}

/// Each sale cancels one listing of its SKU, as remeda's multiset `difference` does.
pub fn unsold_skus<'a>(products: &'a [Product], sales: &[Sale]) -> Vec<&'a str> {
    let mut sold: HashMap<&str, usize> = HashMap::new();
    for sale in sales {
        *sold.entry(sale.sku).or_default() += 1;
    }
    products
        .iter()
        .map(|product| product.sku.as_str())
        .filter(|sku| match sold.get_mut(sku) {
            Some(copies) if *copies > 0 => {
                *copies -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

pub fn unique_customers(customers: &[Customer]) -> Vec<&Customer> {
    let mut seen = HashSet::with_capacity(customers.len());
    customers
        .iter()
        .filter(|customer| seen.insert(customer.email.as_str()))
        .collect()
}

/// Ordered by customer, as a JavaScript object orders integer keys.
pub fn sales_by_customer<'a>(sales: &'a [Sale<'a>]) -> BTreeMap<u32, Vec<&'a Sale<'a>>> {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for sale in sales {
        groups.entry(sale.customer_id).or_default().push(sale);
    }
    groups
}

pub fn open_accounts<'a>(
    customers: &[&'a Customer],
    purchases: &BTreeMap<u32, Vec<&Sale>>,
) -> Vec<Account<'a>> {
    customers
        .iter()
        .map(|customer| {
            let sales = purchases.get(&customer.id).map_or(&[][..], Vec::as_slice);
            Account {
                customer_id: customer.id,
                name: &customer.name,
                region: customer.region,
                orders: sales.len(),
                spent_cents: sales.iter().map(|sale| sale.revenue_cents).sum(),
            }
        })
        .collect()
}

pub fn split_active<'a>(
    accounts: &'a [Account<'a>],
) -> (Vec<&'a Account<'a>>, Vec<&'a Account<'a>>) {
    accounts.iter().partition(|account| account.orders > 0)
}

pub fn best_customers<'a>(
    accounts: impl IntoIterator<Item = &'a Account<'a>>,
) -> Vec<&'a Account<'a>> {
    let mut sorted: Vec<_> = accounts.into_iter().collect();
    sorted.sort_by_key(|account| (Reverse(account.spent_cents), account.name));
    sorted
}

pub fn picking_list<'a>(sales: &'a [Sale<'a>]) -> Vec<&'a Sale<'a>> {
    let mut sorted: Vec<_> = sales.iter().collect();
    sorted.sort_by_key(|sale| (sale.category, sale.sku, sale.order_id));
    sorted
}

pub fn accounts_per_region<'a>(
    accounts: impl IntoIterator<Item = &'a Account<'a>>,
) -> IndexMap<Region, usize> {
    let mut counts = IndexMap::new();
    for account in accounts {
        *counts.entry(account.region).or_default() += 1;
    }
    counts
}

pub fn lapsed_emails<'a>(customers: &[&'a Customer], before: &[u32], now: &[u32]) -> Vec<&'a str> {
    let by_id: HashMap<u32, &Customer> = customers.iter().map(|c| (c.id, *c)).collect();
    let now: HashSet<u32> = now.iter().copied().collect();
    before
        .iter()
        .filter(|id| !now.contains(id))
        .map(|id| by_id[id].email.as_str())
        .collect()
}

pub fn returning_ids(before: &[u32], now: &[u32]) -> Vec<u32> {
    let now: HashSet<u32> = now.iter().copied().collect();
    before
        .iter()
        .copied()
        .filter(|id| now.contains(id))
        .collect()
}

/// Hand the sales and their report to `read`; both borrow from tables that live here.
pub fn report_sales<T>(
    orders: &[Order],
    products: &[Product],
    read: impl FnOnce(&[Sale], &SalesReport) -> T,
) -> T {
    let (paid, open) = split_paid(&drop_redeliveries(orders));
    let sales = price_orders(&paid, products);
    let regions = sales_by_region(&sales)
        .into_iter()
        .map(|(region, lines)| RegionTotal {
            region,
            sales: lines.len(),
            revenue_cents: total_revenue(lines),
        })
        .collect();
    let mut largest_sales = largest_first(&sales);
    largest_sales.truncate(10);
    let report = SalesReport {
        revenue_cents: total_revenue(&sales),
        open_orders: open.len(),
        regions,
        largest_sales,
        top_products: top_products(&sales, 10),
        unsold_skus: unsold_skus(products, &sales),
    };
    read(&sales, &report)
}

/// Hand the customer report to `read`; it borrows from tables that live here.
pub fn report_customers<T>(
    entries: &[Customer],
    sales: &[Sale],
    previous_buyers: &[u32],
    read: impl FnOnce(&CustomerReport) -> T,
) -> T {
    let customers = unique_customers(entries);
    let purchases = sales_by_customer(sales);
    let accounts = open_accounts(&customers, &purchases);
    let (active, dormant) = split_active(&accounts);
    let buyers: Vec<u32> = active.iter().map(|account| account.customer_id).collect();
    let mut best = best_customers(active.iter().copied());
    best.truncate(10);
    read(&CustomerReport {
        best,
        active_per_region: accounts_per_region(active.iter().copied()),
        dormant: dormant.len(),
        returning: returning_ids(previous_buyers, &buyers).len(),
        lapsed_emails: lapsed_emails(&customers, previous_buyers, &buyers),
        first_picks: picking_list(sales)
            .iter()
            .take(25)
            .map(|sale| sale.order_id)
            .collect(),
    })
}

pub fn report_month<T>(month: &Month, read: impl FnOnce(&MonthReport) -> T) -> T {
    report_sales(&month.orders, &month.products, |sales, report| {
        report_customers(
            &month.customers,
            sales,
            &month.previous_buyers,
            |customers| {
                read(&MonthReport {
                    sales: report,
                    customers,
                })
            },
        )
    })
}
