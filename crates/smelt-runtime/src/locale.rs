//! What a compiler settles of a date format that a program writes out, by the code
//! the program itself runs (`runtime/locale_*.rs`), and the part of the locale
//! tables (`data/`) that a program needs.
//!
//! A program says which locales, options and time zones its formats have ([`Needs`]).
//! [`date_table`] and [`zone_table`] cut the whole tables to those. Where the options
//! are known, the table holds the pattern they ask for in each locale and calendar,
//! and the program has neither the choice of a pattern nor what it chooses from.

pub use engine::cut::*;

/// The engine, as a generated crate has it.
#[expect(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    missing_docs,
    unreachable_pub,
    reason = "generated-crate text, held verbatim"
)]
mod engine {
    include!("runtime/locale_table.rs");
    include!("runtime/locale_pattern.rs");
    include!("runtime/locale_date.rs");
    include!("runtime/locale_options.rs");
    include!("runtime/locale_range.rs");
    include!("runtime/locale_zone.rs");
    include!("runtime/locale_tag.rs");
    include!("runtime/locale_format.rs");
    include!("runtime/zone.rs");
    include!("runtime/zone_old_names.rs");

    /// The compiler checks what it gives the engine first.
    struct SmeltPanic {
        class: String,
        message: String,
    }
    fn smelt_panic_raise(error: SmeltPanic) -> ! {
        unreachable!("{}: {}", error.class, error.message)
    }

    // What the machine is set to has no part in what the compiler asks.
    const fn smelt_next_object_id() -> usize {
        0
    }
    const fn smelt_date_local_offset(_time: i64) -> Option<i32> {
        None
    }
    const fn smelt_date_zone_id() -> String {
        String::new()
    }

    /// What the compiler asks it.
    pub mod cut;
}
