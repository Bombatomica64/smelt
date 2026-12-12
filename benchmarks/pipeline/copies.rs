// Untimed replacement for driver.rs. Count only whole-record copies made
// inside the generated call, excluding input creation and result inspection.
use super::{Row, SmeltList, select_rows};
use std::sync::atomic::{AtomicUsize, Ordering};

static COPIES: AtomicUsize = AtomicUsize::new(0);

impl Clone for Row {
    fn clone(&self) -> Self {
        COPIES.fetch_add(1, Ordering::Relaxed);
        Self {
            id: self.id,
            group: self.group.clone(),
            value: self.value,
            flag: self.flag,
        }
    }
}

pub(super) fn run() {
    for (size, groups) in [(0, 0), (1, 1), (10_000, 1), (10_000, 8), (10_000, 10_000)] {
        let rows = SmeltList::from(
            (0..size)
                .map(|i| Row {
                    id: i as f64,
                    group: format!("key{}", i % groups).into(),
                    value: 1.0,
                    flag: false,
                })
                .collect::<Vec<_>>(),
        );
        COPIES.store(0, Ordering::Relaxed);
        let output = select_rows(rows.clone());
        let copies = COPIES.load(Ordering::Relaxed);
        assert_eq!(output.len(), groups);
        for (i, row) in output.borrow().iter().enumerate() {
            assert_eq!(row.id, i as f64);
        }
        println!("rows {size} groups {groups} clones {copies}");
    }
}
