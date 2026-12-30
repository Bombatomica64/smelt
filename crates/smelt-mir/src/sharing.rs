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
mod runs;
mod search;
mod signatures;
mod table;
mod translate;
mod uses;
mod views;

pub use facts::Facts;
pub use measure::{Lender, Measured, Tried, measure};
pub use table::{
    Class, Handed, Least, Obstacle, Position, References, Row, Table, Witness, lent_parameters,
};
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

/// A name of one function: a local, a parameter, or the place that a store, a
/// `return` or an argument fills. Numbered in each function, parameters first.
pub(crate) type Name = usize;

/// A place that hands a value on. Numbered over the whole program.
pub(crate) type Site = usize;
/// A site, the name it fills and the one it reads.
pub(crate) type Handing = (Site, Name, Name);

/// A function of the program.
pub(crate) type Function = usize;

/// One step on the way from a name to a part of what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// Through a handle that others may hold too: the part is in no variable.
    Behind,
}

/// The way from a name to a part of what it holds. Empty for the whole value.
pub(crate) type Path = Vec<Key>;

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
    /// The value of the name changes where it is held.
    ///
    /// Only a value Rust holds in the variable itself changes this way. A write
    /// through a handle that several names share is a [`Step::Look`]: every
    /// holder has to see it.
    Change(Name, Path),
    /// The program looks at the value, or at a part of it.
    Look(Name, Path),
    /// `to = from`.
    Site {
        /// Its number.
        site: Site,
        /// The name filled.
        to: Name,
        /// The name read.
        from: Name,
    },
    /// `to = ` the part of `from` at `path`. Without a copy `to` is a guard: it
    /// refers to the part, and what it was reached through stays borrowed.
    Part {
        /// Its number, one of the same row as [`Step::Site`].
        site: Site,
        /// The name filled.
        to: Name,
        /// The name whose part is read.
        from: Name,
        /// The way to the part.
        path: Path,
    },
    /// The parts taken at these sites may be written here.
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
            Self::Change(..) | Self::Look(..) | Self::Ends(_) | Self::Call { .. } => None,
        }
    }

    /// The site this step is, with the name it fills and the one it reads.
    pub(crate) const fn hands(&self) -> Option<Handing> {
        match self {
            Self::Site { site, to, from } | Self::Part { site, to, from, .. } => {
                Some((*site, *to, *from))
            }
            Self::Fresh { .. }
            | Self::Change(..)
            | Self::Look(..)
            | Self::Ends(_)
            | Self::Call { .. } => None,
        }
    }

    /// The names whose value this step uses.
    pub(crate) fn uses(&self) -> &[Name] {
        match self {
            Self::Fresh { .. } | Self::Ends(_) => &[],
            Self::Change(name, _)
            | Self::Look(name, _)
            | Self::Site { from: name, .. }
            | Self::Part { from: name, .. } => std::slice::from_ref(name),
            Self::Call { args, .. } => args,
        }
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
