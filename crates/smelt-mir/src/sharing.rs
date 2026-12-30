//! Which values are handed on without a copy, for the whole program at once.
//!
//! A source program hands a value on by naming it: `y = x`, an argument, a
//! `return`. Every such place is a [`Site`]. Two things are decided. Each name
//! either owns its value or is a reference to where another name holds it; each
//! site either copies or does not. A site that does not copy borrows when it
//! fills a reference and moves when it fills an owner. A parameter is a name
//! like any other, and an argument is a site.
//!
//! This module is the model that `proofs/src/Sharing.antt` is about.
//! [`check::settled`] is the check the compiler makes of a whole answer, however
//! it was found: `Settled.settled_valid` proves that no path of a program that
//! passes it has a clash, and `Sharing.reads_same` that it then reads what the
//! program with a copy at every site reads.

use std::rc::Rc;

mod check;
mod clauses;
mod decide;
mod facts;
mod measure;
mod moves;
mod region;
mod runs;
mod search;
mod signatures;
mod size;
mod table;
mod translate;
mod uses;
mod views;

use region::Region;

use smelt_hir::{Type, TypeId, TypeInterner};

use crate::{LocalId, Rvalue};

pub use facts::Facts;
pub use measure::{Lender, Measured, Tried, measure};
pub use table::{Class, Handed, Least, Obstacle, Position, References, Row, Table, Witness};
pub use uses::Held;
pub use views::{BodyViews, LoanEnd, View, Views};

#[cfg(test)]
mod decide_tests;
#[cfg(test)]
mod shared_cases;
#[cfg(test)]
mod translate_tests;
#[cfg(test)]
mod views_tests;

/// Calls `visit` with each local whose whole value `operation` holds on to. A value of
/// a type parameter, which `is_erased` tells, is taken by what asks what it is.
pub(crate) fn held_locals(
    operation: &Rvalue,
    is_erased: impl Fn(LocalId) -> bool,
    mut visit: impl FnMut(LocalId),
) {
    let held = uses::Held::by(operation);
    let converts = uses::converts_a_parameter(operation);
    operation.reads(|operand| {
        if let Some(local) = operand.local()
            && (held.holds(operand) || converts && is_erased(local))
        {
            visit(local);
        }
    });
}

/// Whether a reference that replaces the copy of a value of type `ty` saves work.
///
/// Copying a record copies each field, and copying a counted handle (a
/// string, a collection, a function, an erased value, an instance) writes
/// its count twice and leaves a drop behind. A number, a boolean or an
/// absence is copied for less than a guard costs. A type parameter may be
/// instantiated at a record.
#[must_use]
pub fn copy_costs(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(
            Type::TypeParam { .. }
            | Type::Class { .. }
            | Type::String
            | Type::Unknown
            | Type::List(_)
            | Type::Set(_)
            | Type::Dict(..)
            | Type::JsMap(..)
            | Type::Function(_),
        ) => true,
        Some(Type::Tuple(items) | Type::Union(items)) => {
            items.iter().any(|item| copy_costs(types, *item))
        }
        Some(Type::Optional(inner, _)) => copy_costs(types, *inner),
        _ => false,
    }
}

/// A name of one function: a local, a parameter, or the place that a store, a
/// `return` or an argument fills. Numbered in each function, parameters first.
pub(crate) type Name = usize;

/// A place that hands a value on. Numbered over the whole program.
pub(crate) type Site = usize;
/// A site, the name it fills and the one it reads.
pub(crate) type Handing = (Site, Name, Name);

/// A function of the program.
pub(crate) type Function = usize;

/// The way from a value to a part of it that the same variable holds: the number
/// of a field at every step. Empty for the whole value.
pub(crate) type Path = Vec<usize>;

/// The path of a whole value.
const WHOLE: &Path = &Path::new();

/// One step of a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The program makes a value for `name`. A reference takes it from a
    /// temporary of its own, the one numbered `place`.
    Fresh {
        /// The temporary. No site has the same number.
        place: usize,
        /// The name.
        name: Name,
    },
    /// A part of the value of the name changes where it is held.
    ///
    /// Only a value Rust holds in the variable itself changes this way. A write
    /// through a handle that several names share is a [`Step::Look`]: every
    /// holder has to see it.
    Change(Name, Path),
    /// A part of the value of the name is replaced. What is around it has to be
    /// there, and nothing else: a field beside it may be moved out.
    Store(Name, Path),
    /// The program looks at the value, or at a part of it.
    Look(Name, Path),
    /// `to = ` the part of `from` at `path`.
    Site {
        /// Its number.
        site: Site,
        /// The name filled.
        to: Name,
        /// The name read.
        from: Name,
        /// The way to what is handed on.
        path: Path,
    },
    /// `to = ` something behind the handle that is the part of `from` at `path`.
    /// Without a copy `to` is a guard: it refers to what is there, and the handle
    /// stays borrowed.
    Part {
        /// Its number, one of the same row as [`Step::Site`].
        site: Site,
        /// The name filled.
        to: Name,
        /// The name that holds the handle.
        from: Name,
        /// The way to the handle.
        path: Path,
    },
    /// What was taken from behind a handle at these sites may be written here.
    ///
    /// The check takes this from the program and cannot find one left out:
    /// `docs/sharing.md`, "What is trusted".
    Ends(Rc<[Site]>),
    /// A call that hands over what the names hold, in the order of the
    /// parameters.
    Call {
        /// The function called.
        function: Function,
        /// One name for each parameter, filled by a site of its own.
        args: Vec<Name>,
    },
}

impl Step {
    /// The name this step gives a value.
    pub(crate) const fn fills(&self) -> Option<Name> {
        match self {
            Self::Fresh { name, .. }
            | Self::Site { to: name, .. }
            | Self::Part { to: name, .. } => Some(*name),
            Self::Change(..)
            | Self::Store(..)
            | Self::Look(..)
            | Self::Ends(_)
            | Self::Call { .. } => None,
        }
    }

    /// The name that this step gives another value, and where in it.
    fn replaces(&self) -> Option<(Name, &Path)> {
        if let Self::Store(name, path) = self {
            Some((*name, path))
        } else {
            self.fills().map(|name| (name, WHOLE))
        }
    }

    /// The site this step is, with the name it fills and the one it reads.
    pub(crate) const fn hands(&self) -> Option<Handing> {
        match self {
            Self::Site { site, to, from, .. } | Self::Part { site, to, from, .. } => {
                Some((*site, *to, *from))
            }
            Self::Fresh { .. }
            | Self::Change(..)
            | Self::Store(..)
            | Self::Look(..)
            | Self::Ends(_)
            | Self::Call { .. } => None,
        }
    }

    /// Gives `each` the parts of the values of names that this step uses.
    fn for_each_use(&self, mut each: impl FnMut(Name, Region)) {
        match self {
            Self::Fresh { .. } | Self::Ends(_) => {}
            Self::Change(name, path)
            | Self::Look(name, path)
            | Self::Site {
                from: name, path, ..
            }
            | Self::Part {
                from: name, path, ..
            } => each(*name, Region::at(path.clone())),
            Self::Store(name, path) => {
                Region::around(path).for_each(|around| each(*name, around));
            }
            Self::Call { args, .. } => {
                for name in args {
                    each(*name, Region::whole());
                }
            }
        }
    }

    /// Whether this step uses a part of the value of `name`.
    fn is_use_of(&self, name: Name) -> bool {
        let mut is_used = false;
        self.for_each_use(|used, _| is_used |= used == name);
        is_used
    }
}

/// A run of steps, and the blocks that may come after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Block {
    /// The steps, in order.
    pub steps: Vec<Step>,
    /// The blocks that may run next.
    pub next: Vec<usize>,
}

/// The body of a function. It starts at block 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Body {
    /// Its blocks.
    pub blocks: Vec<Block>,
}

/// What is decided for a program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    /// Whether a name owns its value, by function and name.
    pub owns: Vec<Vec<bool>>,
    /// Whether a site copies.
    pub copies: Vec<bool>,
}

impl Answer {
    /// Whether the name owns its value.
    pub(crate) fn owns(&self, function: Function, name: Name) -> bool {
        self.owns
            .get(function)
            .and_then(|names| names.get(name))
            .is_some_and(|owns| *owns)
    }

    /// Whether the site copies.
    pub(crate) fn copies(&self, site: Site) -> bool {
        self.copies.get(site).is_some_and(|copies| *copies)
    }
}
