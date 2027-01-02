//! A loop marked `@parallel`, whose turns run in pieces on several threads.
//!
//! The loop itself stays as it is. Before it stands a step that runs its turns in pieces
//! (`smelt_split`) where there are many, and leaves the variables as the loop would after them:
//!
//! ```text
//! if let Some(smelt_turns) = smelt_many_turns(i, xs.len(), 8000) {
//!     let smelt_end = smelt_turns.end;
//!     let (smelt_sums, smelt_next, smelt_parts) = {
//!         let smelt_list_xs = xs.borrow();
//!         let xs: &[f64] = &smelt_list_xs;
//!         smelt_split(smelt_turns, 8000, (), (sum,), |smelt_turns, (), smelt_sums| {
//!             let smelt_apart = smelt_sums.is_none();
//!             let (mut sum,) = smelt_sums.unwrap_or((-0.0,));
//!             let mut smelt_size_sum = 0.0_f64;
//!             for i in smelt_turns { sum += xs[i]; if smelt_apart { smelt_size_sum += xs[i].abs(); } }
//!             ((sum,), (smelt_size_sum,))
//!         })
//!     };
//!     (sum,) = smelt_sums;
//!     i = smelt_next;
//!     if let (Some(smelt_sum_0),) = (smelt_whole_sum(sum, ..),) { sum = smelt_sum_0; i = smelt_end; }
//! }
//! while i < xs.len() { .. }
//! ```
//!
//! A piece has the turn of the source with variables of its own by the same names. What it
//! reads is a slice or a copy, and the elements that it writes are its own part of the list.
//! On the main thread it goes on from the sums of the loop, and so gives what the loop gives.
//! On another one it starts from nothing, and adds the sizes of the terms: they say whether the
//! sum is the same in any order.
//! [`smelt_mir::split_loops`] decides which loops may be written so.

use super::control_flow::RegionExit;
use super::*;
use crate::runtime_demand::Need;
use smelt_hir::{BinOp, PyNumericOp};
use smelt_mir::BodyOwner;
use smelt_mir::split_loops::{Fold, Piece, SplitLoop, Turns};

/// What the emitter knows while it writes a piece, or the second body of a function that the
/// turns give lists to, which gets them as slices.
#[derive(Debug, Default)]
pub(super) struct Written {
    /// The number of the turn, which the piece counts itself. A function has none.
    counter: Option<LocalId>,
    /// The lists that are slices here.
    slices: HashSet<LocalId>,
    /// The sums, and how each is added up.
    sums: HashMap<LocalId, Adds>,
    /// The lists that the turn writes an element of.
    stores: HashSet<LocalId>,
}

/// How a piece adds up a sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Adds {
    /// An integer.
    Whole,
    /// A float, where the source adds.
    Here,
    /// A float with one term, under a condition. The turn sets the term, and the next turn
    /// adds it: a choice between two sums would make each turn wait for the one before.
    Later,
}

impl FunctionEmitter<'_> {
    /// Whether `local` is a slice in the piece that is being written.
    pub(super) fn piece_has_slice(&self, local: LocalId) -> bool {
        let piece = self.piece.borrow();
        piece
            .as_ref()
            .is_some_and(|own| own.slices.contains(&local))
    }

    /// Whether a piece is being written, or a function that takes slices.
    pub(super) fn is_in_piece(&self) -> bool {
        self.piece.borrow().is_some()
    }

    /// The second body of `function`, if the turns of some loop give it lists: a list is its
    /// thread's own, and a slice is not.
    pub(crate) fn emit_on_slices(
        mir: &Mir,
        context: &EmitContext,
        function: &MirFunction,
        visibility: FreeFunctionVisibility,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let mut pieces = context
            .splits
            .split
            .iter()
            .filter_map(|split| split.piece.as_ref());
        if !pieces.any(|piece| piece.on_slices.contains(&function.id)) {
            return Ok(());
        }
        let mut emitter = FunctionEmitter::new(mir, context, function)?;
        let lists = function.params.iter().copied();
        let slices = lists
            .filter(|param| emitter.list_item(*param).is_some())
            .collect();
        emitter.piece.replace(Some(Written {
            slices,
            ..Written::default()
        }));
        out.push('\n');
        emitter.emit(out, visibility)
    }

    /// The name of the second body of the function `name`.
    pub(super) fn name_on_slices(name: &str) -> String {
        format!("smelt_slice_{name}")
    }

    /// Writes the lists among `args` as slices in `rendered`, the arguments of a call in a
    /// piece. The answer is whether there are any: then the call is one of the second body.
    pub(super) fn give_slices(
        &self,
        args: &[Operand],
        rendered: &mut [RustExpr],
    ) -> Result<bool, EmitError> {
        let mut has_slice = false;
        for (arg, text) in args.iter().zip(rendered) {
            if let Some(list) = arg.local().filter(|local| self.piece_has_slice(*local)) {
                *text = RustExpr::path(self.local_name(list)?.into_owned());
                has_slice = true;
            }
        }
        Ok(has_slice)
    }

    /// The loops of this body that run in pieces.
    pub(super) fn split_pieces(&self) -> impl Iterator<Item = (&SplitLoop, &Piece)> {
        let is_function = matches!(self.list_body, Some(smelt_mir::BodyKey::Function(_)));
        let own = BodyOwner::Function(self.function.id);
        let all = self.context.splits.split.iter();
        all.filter(move |split| is_function && split.owner == own)
            .filter_map(|split| Some((split, split.piece.as_ref()?)))
    }

    /// Writes the step before the loop that `block` heads, if it is split.
    pub(super) fn emit_split_step(
        &self,
        block: &BasicBlock,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let found = self
            .split_pieces()
            .find(|(_, piece)| piece.head == block.id);
        let Some((split, piece)) = found.filter(|_| !self.is_in_piece()) else {
            return Ok(());
        };
        self.context.note_emitted_need(Need::SplitLoops);
        let (mut sums, mut stores) = (Vec::new(), Vec::new());
        for fold in &split.folds {
            match fold {
                Fold::Sum(local) => sums.push(*local),
                Fold::Store(local) => stores.push(*local),
                Fold::Flag(..) | Fold::Best(..) | Fold::Push(_) => {
                    return Err(EmitError::new("internal: a fold that no piece has yet"));
                }
            }
        }
        // The head works out the end, and would do so next in any case.
        for statement in &block.statements {
            self.emit_statement(statement, out)?;
        }
        // A first turn has to say how long one takes, where a loop in it can take any time.
        let few = 200_000_u32
            .checked_div(piece.nanoseconds)
            .unwrap_or(200_000)
            .max(2);
        let many = match &piece.turns {
            Turns::Below(end) => format!(
                "smelt_many_turns({}, {}, {few})",
                self.local_name(piece.counter)?,
                self.operand_expr(end)?.delimited()
            ),
            Turns::Range(range) => format!("{}.many_turns({few})", self.local_name(*range)?),
        };
        out.push_str(&format!(
            "    if let Some(smelt_turns) = {many}{} {{\n    let smelt_end = smelt_turns.end;\n",
            self.stores_apart(piece, &stores)?,
        ));
        out.push_str("    let (smelt_sums, smelt_next, smelt_parts) = {\n");
        let mut slices = HashSet::new();
        for list in piece
            .reads
            .iter()
            .filter(|local| self.list_item(**local).is_some())
        {
            self.emit_slice(*list, false, out)?;
            slices.insert(*list);
        }
        let (mut writes, mut parts) = ("()".to_owned(), "()".to_owned());
        for list in &stores {
            let name = self.local_name(*list)?;
            writes = format!("({writes}, smelt_out_{name})");
            parts = format!("({parts}, smelt_out_{name})");
        }
        for list in &stores {
            self.emit_slice(*list, true, out)?;
            let name = self.local_name(*list)?;
            out.push_str(&format!(
                "    let smelt_out_{name} = &mut {name}[smelt_turns.clone()];\n"
            ));
        }
        let mut names = String::new();
        for sum in &sums {
            names.push_str(&format!("{}, ", self.local_name(*sum)?));
        }
        out.push_str(&format!(
            "    smelt_split(smelt_turns, {few}, {writes}, ({names}), |smelt_turns, {parts}, smelt_sums| {{\n"
        ));
        self.emit_piece(piece, slices, &sums, &stores, out)?;
        out.push_str("    })\n    };\n");
        let (next, last) = (
            self.go_to(piece, "smelt_next")?,
            self.go_to(piece, "smelt_end")?,
        );
        if sums.is_empty() {
            out.push_str(&format!("    {last}\n    }}\n"));
            return Ok(());
        }
        let (mut wholes, mut given, mut sets) = (String::new(), String::new(), String::new());
        let mut sizes = 0_usize;
        for (position, sum) in sums.iter().enumerate() {
            let name = self.local_name(*sum)?;
            if self.is_float(*sum)? {
                wholes.push_str(&format!("smelt_whole_sum({name}, smelt_parts.iter().map(|(sums, sizes)| (sums.{position}, sizes.{sizes}))), "));
                sizes = sizes.saturating_add(1);
            } else if self.is_big(*sum)? {
                wholes.push_str(&format!("Some(smelt_parts.iter().fold({name}.clone(), |sum, part| &sum + &part.0.{position})), "));
            } else {
                wholes.push_str(&format!("Some(smelt_parts.iter().fold({name}, |sum, part| sum.wrapping_add(part.0.{position}))), "));
            }
            given.push_str(&format!("Some(smelt_sum_{position}), "));
            sets.push_str(&format!("{name} = smelt_sum_{position}; "));
        }
        out.push_str(&format!(
            "    ({names}) = smelt_sums;\n    {next}\n    if let ({given}) = ({wholes}) {{ {sets}{last} }}\n    }}\n"
        ));
        Ok(())
    }

    /// Goes on with the loop of `piece` from the turn `turn`.
    fn go_to(&self, piece: &Piece, turn: &str) -> Result<String, EmitError> {
        if let Turns::Range(range) = &piece.turns {
            return Ok(format!("{}.go_to({turn});", self.local_name(*range)?));
        }
        let counter = self.local_name(piece.counter)?;
        Ok(match self.counter_type(piece)?.as_str() {
            "usize" => format!("{counter} = {turn};"),
            other => format!("{counter} = {turn} as {other};"),
        })
    }

    /// What must hold of the lists: none has a view at another type, and each that is written,
    /// or that Python reads, has an element for every turn. One that is written is none of the
    /// others.
    fn stores_apart(&self, piece: &Piece, stores: &[LocalId]) -> Result<String, EmitError> {
        let mut asked = String::new();
        if self.context.demand().has(Need::LinkedLists) {
            for list in piece.reads.iter().chain(stores) {
                if self.list_item(*list).is_some() && !self.local_is_vec_list(*list) {
                    let name = self.local_name(*list)?;
                    asked.push_str(&format!(" && smelt_is_unlinked(&{name})"));
                }
            }
        }
        for list in &piece.long {
            asked.push_str(&format!(
                " && smelt_turns.end <= {}.len()",
                self.local_name(*list)?
            ));
        }
        for (position, list) in stores.iter().enumerate() {
            let name = self.local_name(*list)?;
            asked.push_str(&format!(" && smelt_turns.end <= {name}.len()"));
            let others = piece
                .reads
                .iter()
                .chain(stores.iter().skip(position.saturating_add(1)));
            for other in others {
                if !self.local_is_vec_list(*list)
                    && !self.local_is_vec_list(*other)
                    && self.list_item(*other) == self.list_item(*list)
                {
                    asked.push_str(&format!(
                        " && !::std::rc::Rc::ptr_eq(&{name}.storage(), &{}.storage())",
                        self.local_name(*other)?
                    ));
                }
            }
        }
        Ok(asked)
    }

    /// Names the elements of `list` by its own name.
    fn emit_slice(
        &self,
        list: LocalId,
        is_written: bool,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let name = self.local_name(list)?;
        let ty = self
            .list_item(list)
            .ok_or_else(|| EmitError::new("internal: a slice of no list"))?;
        let item = self.rendered_type(ty)?;
        let (borrow, by) = if is_written {
            ("borrow_mut", "&mut ")
        } else {
            ("borrow", "&")
        };
        if self.local_is_vec_list(list) {
            out.push_str(&format!("    let {name}: {by}[{item}] = {by}{name};\n"));
        } else {
            let guard = if is_written { "mut " } else { "" };
            out.push_str(&format!(
                "    let {guard}smelt_list_{name} = {name}.{borrow}();\n    let {name}: {by}[{item}] = {by}smelt_list_{name};\n"
            ));
        }
        Ok(())
    }

    /// Writes the piece: its own variables, its turns and what it gives.
    fn emit_piece(
        &self,
        piece: &Piece,
        slices: HashSet<LocalId>,
        sums: &[LocalId],
        stores: &[LocalId],
        out: &mut String,
    ) -> Result<(), EmitError> {
        let scope = self.declared_scope();
        for read in &piece.reads {
            // Every piece looks at the same slices and Python integers.
            if slices.contains(read) || self.is_big(*read)? {
                continue;
            }
            let name = self.local_name(*read)?;
            out.push_str(&format!("    let {name} = {name};\n"));
        }
        for own in &piece.own {
            let ty = self.local_declaration_type(*own, self.local_decl(*own)?.ty)?;
            out.push_str(&format!("    let mut {}: {ty};\n", self.local_name(*own)?));
            self.mark_local_declared(*own);
        }
        let mut adds = HashMap::new();
        let (mut names, mut given, mut starts, mut sizes, mut later) = (
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        );
        let mut given_sizes = String::new();
        for sum in sums {
            let name = self.local_name(*sum)?;
            names.push_str(&format!("mut {name}, "));
            given.push_str(&format!("{name}, "));
            if self.is_big(*sum)? {
                starts.push_str("SmeltPyInt::Small(0), ");
                continue;
            }
            starts.push_str(if self.is_float(*sum)? {
                "-0.0, "
            } else {
                "0, "
            });
            let how = match piece.later.get(sum) {
                _ if !self.is_float(*sum)? => Adds::Whole,
                None => Adds::Here,
                Some(is_less) => {
                    // Adding this changes no sum, not even -0.
                    let none = if *is_less { "0.0" } else { "-0.0" };
                    let sign = if *is_less { "-" } else { "+" };
                    sizes.push_str(&format!("    let mut smelt_term_{name} = {none}_f64;\n"));
                    later.push_str(&format!("    {name} {sign}= smelt_term_{name}; if smelt_apart {{ smelt_size_{name} += smelt_term_{name}.abs(); }}\n"));
                    Adds::Later
                }
            };
            if how != Adds::Whole {
                sizes.push_str(&format!("    let mut smelt_size_{name} = 0.0_f64;\n"));
                given_sizes.push_str(&format!("smelt_size_{name}, "));
            }
            adds.insert(*sum, how);
        }
        if !given_sizes.is_empty() {
            out.push_str("    let smelt_apart = smelt_sums.is_none();\n");
        }
        if !sums.is_empty() {
            out.push_str(&format!(
                "    let ({names}) = smelt_sums.unwrap_or(({starts}));\n{sizes}"
            ));
        }
        let counter = self.local_name(piece.counter)?;
        let mut turns = "smelt_turns".to_owned();
        let counter_type = self.counter_type(piece)?;
        let is_turn = counter_type == "usize";
        let mut turn = if is_turn {
            counter.to_string()
        } else {
            "smelt_turn".to_owned()
        };
        for list in stores {
            let name = self.local_name(*list)?;
            turns = format!("{turns}.zip(smelt_out_{name})");
            turn = format!("({turn}, smelt_at_{name})");
        }
        out.push_str(&format!("    for {turn} in {turns} {{\n"));
        if matches!(piece.turns, Turns::Range(_)) {
            out.push_str(&format!(
                "    let {counter} = {counter_type}::from(smelt_turn);\n"
            ));
        } else if !is_turn {
            out.push_str(&format!(
                "    let {counter} = smelt_turn as {counter_type};\n"
            ));
        }
        out.push_str(&later);
        for (sum, is_less) in &piece.later {
            let none = if *is_less { "0.0" } else { "-0.0" };
            out.push_str(&format!(
                "    smelt_term_{} = {none};\n",
                self.local_name(*sum)?
            ));
        }
        self.piece.replace(Some(Written {
            counter: Some(piece.counter),
            slices,
            sums: adds,
            stores: stores.iter().copied().collect(),
        }));
        let open = self
            .flow
            .open_loop(piece.head, None, Some(piece.after), None, out.len());
        let written = self.emit_block_until_goto(
            self.block(piece.turn)?,
            piece.head,
            RegionExit::LoopBody {
                break_block: Some(piece.after),
            },
            out,
        );
        let _ = open.close(out);
        self.piece.replace(None);
        written?;
        out.push_str(&format!(
            "    }}\n{later}    (({given}), ({given_sizes}))\n"
        ));
        scope.close();
        Ok(())
    }

    /// Writes `statement` where a piece has it other than the loop. The answer is whether it did.
    pub(super) fn emit_in_piece(
        &self,
        statement: &Statement,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let written = self.piece.borrow();
        let Some(piece) = written.as_ref() else {
            return Ok(false);
        };
        match statement {
            Statement::Assign { dest, .. }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                ..
            } if Some(*dest) == piece.counter => Ok(true),
            Statement::Assign {
                dest,
                value: Rvalue::Binary { op, lhs, rhs },
            }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value: Rvalue::Binary { op, lhs, rhs },
            } if piece.sums.contains_key(dest) => {
                let added = if lhs.local() == Some(*dest) { rhs } else { lhs };
                let name = self.local_name(*dest)?;
                let term = self.value_at_type(added, self.local_decl(*dest)?.ty)?;
                let is_less = *op == BinOp::Sub;
                out.push_str(&match piece.sums.get(dest) {
                    Some(Adds::Later) => format!("    smelt_term_{name} = {};\n", term.delimited()),
                    Some(Adds::Here) => format!(
                        "    {name} {}= {}; if smelt_apart {{ smelt_size_{name} += {}.abs(); }}\n",
                        if is_less { "-" } else { "+" },
                        term.delimited(),
                        term.tight()
                    ),
                    Some(Adds::Whole) | None => format!(
                        "    {name} = {name}.{}({});\n",
                        if is_less {
                            "wrapping_sub"
                        } else {
                            "wrapping_add"
                        },
                        term.delimited()
                    ),
                });
                Ok(true)
            }
            Statement::AssignPlace {
                place: Place::Index { base, .. },
                value,
            } if piece.stores.contains(base) => {
                let item = self
                    .list_item(*base)
                    .ok_or_else(|| EmitError::new("internal: a store in no list"))?;
                let text = self.rvalue_expr_for_dest(value, item)?;
                out.push_str(&format!(
                    "    *smelt_at_{} = {};\n",
                    self.local_name(*base)?,
                    text.delimited()
                ));
                Ok(true)
            }
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => Ok(false),
        }
    }

    /// Writes `callee`, which gives `dest`, where a piece has it other than the loop: what throws
    /// only for a turn that a list has no element for is a plain read there. The answer is
    /// whether it did.
    pub(super) fn emit_call_in_piece(
        &self,
        callee: &Callee,
        dest: LocalId,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let is_turn = self
            .piece
            .borrow()
            .as_ref()
            .is_some_and(|piece| piece.counter.is_some());
        let Callee::Op(op, _) = callee else {
            return Ok(false);
        };
        let value = if let Rvalue::PythonListRead { list: read, .. } = op.as_ref() {
            let list = read
                .local()
                .ok_or_else(|| EmitError::new("internal: a read of no list"))?;
            format!("{}[smelt_turn].clone()", self.local_name(list)?)
        } else if matches!(op.as_ref(), Rvalue::PyListStoreAt { .. }) {
            "smelt_turn".to_owned()
        } else if matches!(op.as_ref(), Rvalue::PyNumericCall { op, .. } if *op == PyNumericOp::ToIndex)
        {
            "smelt_turn as i64".to_owned()
        } else {
            return Ok(false);
        };
        if is_turn {
            out.push_str(&format!("    {} = {value};\n", self.local_name(dest)?));
        }
        Ok(is_turn)
    }

    /// The type of the elements of `local`, if it is a list.
    pub(super) fn list_item(&self, local: LocalId) -> Option<TypeId> {
        match self.mir.types.get(self.local_decl(local).ok()?.ty) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        }
    }

    /// The Rust type of the counter of `piece`.
    fn counter_type(&self, piece: &Piece) -> Result<String, EmitError> {
        let ty = self.local_decl(piece.counter)?.ty;
        Ok(self.rendered_type(ty)?.to_string())
    }

    /// Whether `local` is a Python integer, of any size.
    fn is_big(&self, local: LocalId) -> Result<bool, EmitError> {
        let ty = self.local_decl(local)?.ty;
        Ok(matches!(self.mir.types.get(ty), Some(Type::PyInt)))
    }

    /// Whether `local` is a float in Rust.
    fn is_float(&self, local: LocalId) -> Result<bool, EmitError> {
        let ty = self.local_decl(local)?.ty;
        Ok(matches!(self.mir.types.get(ty), Some(Type::Float)))
    }
}
