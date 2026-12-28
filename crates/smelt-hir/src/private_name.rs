//! The spelling of a private name that a class and one it extends both declare.
//!
//! The two are different members of one instance, whose layout is by name, so
//! the one of the class below carries how many classes above declare it:
//! `#id@1`. No source can spell that.

/// What stands between a private name and the number of classes above that
/// declare it.
const LEVEL_MARK: char = '@';

/// The private name `name` of a class with `level` classes above that declare
/// it.
#[must_use]
pub fn shared_private_name(name: &str, level: usize) -> String {
    format!("{name}{LEVEL_MARK}{level}")
}

/// The private name `name` as the source spells it. A public name may hold any
/// character, so ask this of a private one only.
#[must_use]
pub fn declared_private_name(name: &str) -> &str {
    name.rsplit_once(LEVEL_MARK)
        .filter(|(_, level)| !level.is_empty() && level.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(name, |(declared, _)| declared)
}
