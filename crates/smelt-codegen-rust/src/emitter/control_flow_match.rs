//! Control Flow Match emission helpers.

use super::*;
use crate::rust::RustExpr;
use control_flow::RegionExit;

impl FunctionEmitter<'_> {
    /// Emits a match expression.
    ///
    /// Three strategies handle the arm bodies:
    ///
    /// * When every arm target's *direct* terminator is either a `Goto` to one
    ///   shared block or a diverging terminator (`Return`/`Throw`),
    ///   the arms are straight-line and truly converge on a single continuation.
    ///   That continuation (the "join") is emitted once after the `match`, and
    ///   each arm drops its trailing `Goto` to it (see [`Self::emit_block_as_match_arm`]).
    ///
    /// * Otherwise, when `match_block` is given and its arms rejoin at its
    ///   immediate post-dominator `J` inside the region being emitted (see
    ///   [`Self::branch_region_join`]), each arm is emitted up to `J` and `J`
    ///   once after the `match`: a `case` that calls a function, branches or
    ///   loops before its `break` reaches `J` only transitively. Without this
    ///   rule each arm re-emitted the whole continuation, so `n` sequential
    ///   `switch` statements rendered the code after them `cases^n` times.
    ///
    /// * Otherwise each arm is emitted as a self-contained region via
    ///   [`Self::emit_region_flow`], following its control-flow tail to its
    ///   own continuation. `match_block` is `None` where the caller bounds the
    ///   region by a stop this function cannot see.
    pub(super) fn emit_match(
        &self,
        match_block: Option<smelt_mir::BlockId>,
        scrutinee: &Operand,
        arms: &[smelt_mir::MatchArm],
        default: Option<smelt_mir::BlockId>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let join = match self.match_join(arms, default)? {
            Some(join) => Some(MatchJoin::Hoisted(join)),
            None => match_block
                .and_then(|block| self.branch_region_join(block, &match_targets(arms, default)))
                .map(MatchJoin::Region),
        };
        let labels = self.open_match(scrutinee, arms, out)?;
        let match_declared = self.declared_scope();
        // Without a join each arm renders its own tail, so the match diverges
        // only when every arm *and* the catch-all diverge. Track it across
        // arms rather than trusting the last arm emitted, so a fall-through
        // arm before a diverging one is not mistaken for total divergence.
        // With a join control always resumes at the join emitted below, which
        // sets the flag on its own.
        let mut arms_diverge = true;
        for (label, target) in self.shared_arms(arms, default, labels)? {
            out.push_str(&format!("        {label} => {{\n"));
            let arm_flow = self.emit_match_arm(self.block(target)?, join, out)?;
            arms_diverge = arms_diverge && arm_flow.diverges();
            out.push_str("        }\n");
            match_declared.reset();
        }
        if let Some(default_block) = default {
            out.push_str("        _ => {\n");
            let arm_flow = self.emit_match_arm(self.block(default_block)?, join, out)?;
            arms_diverge = arms_diverge && arm_flow.diverges();
            out.push_str("        }\n");
        } else if !labels.name_all {
            // A synthesized empty catch-all arm falls through, so the match as
            // a whole never diverges.
            out.push_str("        _ => {}\n");
            arms_diverge = false;
        }
        // Every arm ended with the set reset to the snapshot; close the
        // scope HERE so a join emitted below keeps its declarations.
        match_declared.close();
        out.push_str("    }\n");
        if let Some(MatchJoin::Hoisted(rejoin) | MatchJoin::Region(rejoin)) = join {
            // Control resumes at the shared join; its tail decides divergence.
            self.emit_block(self.block(rejoin)?, out)?;
        } else {
            self.flow
                .record(flow_state::Flow::from_diverges(arms_diverge));
        }
        Ok(())
    }

    /// The block where the arms of the branch at `match_block` (a `match`
    /// whose arm and catch-all targets are `targets`, or a two-way switch
    /// whose targets they are) rejoin, when each arm can be emitted up to it
    /// and it once after the branch.
    ///
    /// The join is the block's immediate post-dominator over the paths that
    /// do not `throw`, nor `return` from inside one arm
    /// ([`Self::branch_rejoin_post_dominator`]): such an arm leaves through
    /// its own `return` and constrains nothing, as for a `try`. `None`
    /// keeps the per-arm emission when there is no such block, or when it is
    /// not inside the region being emitted:
    /// * it is an open loop's header, continue target, exit or exit join, or a
    ///   pending loop-body join (the walkers render an edge there as a jump);
    /// * an arm reaches one of those, or the `match` block itself, without
    ///   passing the join (a loop edge or region exit the per-arm emission
    ///   owns);
    /// * the code from the join on reads a call result bound inside an arm
    ///   (it would be out of scope after the `match`).
    pub(super) fn branch_region_join(
        &self,
        match_block: smelt_mir::BlockId,
        targets: &[smelt_mir::BlockId],
    ) -> Option<smelt_mir::BlockId> {
        let mut boundaries = self.flow.open_loop_boundaries();
        boundaries.extend(self.flow.pending_joins());
        let join = self.branch_rejoin_post_dominator(match_block, targets, &boundaries)?;
        if boundaries.contains(&join) || join == match_block {
            return None;
        }
        boundaries.push(match_block);
        for arm in targets {
            if *arm != join
                && boundaries.iter().any(|boundary| {
                    self.block_reaches_target_avoiding(
                        *arm,
                        *boundary,
                        &[join],
                        &mut BlockIdSet::default(),
                    )
                })
            {
                return None;
            }
        }
        (!self.region_result_read_after(targets, join, &boundaries)).then_some(join)
    }

    /// Emits a `match` that appears inside a loop body, routing each arm's tail
    /// through the loop's back-edge/exit machinery.
    ///
    /// When the arms rejoin inside the loop body (the `match` block's
    /// immediate post-dominator within the loop region, `loop_branch_join`),
    /// each arm ends at that join and the join is emitted once after the
    /// `match`, exactly as [`Self::emit_loop_branch_at_join`] does for a
    /// two-way branch: a run of sequential `switch` statements in a loop body
    /// otherwise multiplied the rest of the body by the case count at each
    /// step. Without a join (an arm reaches the join from a nested loop or
    /// forward region, or there is none) each arm renders its own tail via
    /// [`Self::emit_loop_branch_inner`], where a `Goto` to `continue_target`
    /// becomes `continue` and a `Goto` to `break_target` becomes `break`.
    /// This lets a loop whose body is a `switch` (`for (...) { switch (...)
    /// { ... } }`) emit as a real loop instead of a run-once straight-line
    /// block. Each arm gets its own clone of `visited` because sibling arms
    /// legitimately converge on the same latch block.
    #[expect(
        clippy::too_many_arguments,
        reason = "the match operands plus the loop's continue/break context and recursion guard"
    )]
    pub(super) fn emit_loop_match(
        &self,
        match_block: smelt_mir::BlockId,
        scrutinee: &Operand,
        arms: &[smelt_mir::MatchArm],
        default: Option<smelt_mir::BlockId>,
        continue_target: smelt_mir::BlockId,
        break_target: Option<smelt_mir::BlockId>,
        out: &mut String,
        visited: &mut BlockIdSet,
    ) -> Result<(), EmitError> {
        if let Some(join) = self.loop_branch_join(match_block, continue_target, break_target) {
            let join_scope = self.flow.push_loop_join_stop(join, continue_target);
            let mut arms_text = String::new();
            let emitted = self.emit_loop_match_arms(
                scrutinee,
                arms,
                default,
                continue_target,
                break_target,
                &mut arms_text,
                visited,
            );
            let violated = join_scope.finish();
            emitted?;
            if !violated {
                out.push_str(&arms_text);
                return self.emit_loop_branch_inner(
                    self.block(join)?,
                    continue_target,
                    break_target,
                    out,
                    visited,
                );
            }
        }
        self.emit_loop_match_arms(
            scrutinee,
            arms,
            default,
            continue_target,
            break_target,
            out,
            visited,
        )
    }

    /// The `match` of [`Self::emit_loop_match`], each arm emitted through
    /// the loop walker (ending at a pending join, if one is registered).
    #[expect(
        clippy::too_many_arguments,
        reason = "the match operands plus the loop's continue/break context and recursion guard"
    )]
    fn emit_loop_match_arms(
        &self,
        scrutinee: &Operand,
        arms: &[smelt_mir::MatchArm],
        default: Option<smelt_mir::BlockId>,
        continue_target: smelt_mir::BlockId,
        break_target: Option<smelt_mir::BlockId>,
        out: &mut String,
        visited: &BlockIdSet,
    ) -> Result<(), EmitError> {
        let labels = self.open_match(scrutinee, arms, out)?;
        let match_declared = self.declared_scope();
        for (label, target) in self.shared_arms(arms, default, labels)? {
            out.push_str(&format!("        {label} => {{\n"));
            self.emit_loop_branch_inner(
                self.block(target)?,
                continue_target,
                break_target,
                out,
                &mut visited.clone(),
            )?;
            out.push_str("        }\n");
            match_declared.reset();
        }
        if let Some(default_block) = default {
            out.push_str("        _ => {\n");
            self.emit_loop_branch_inner(
                self.block(default_block)?,
                continue_target,
                break_target,
                out,
                &mut visited.clone(),
            )?;
            out.push_str("        }\n");
        } else if !labels.name_all {
            out.push_str("        _ => {}\n");
        }
        // Every arm ended with the set reset to the snapshot; close the
        // scope HERE so a join emitted below keeps its declarations.
        match_declared.close();
        out.push_str("    }\n");
        Ok(())
    }

    /// Emits a single arm body for the `match`'s `join` strategy.
    ///
    /// With a hoisted join the arm drops its trailing `Goto` to it; with a
    /// region join it runs up to the join; without one the arm emits its full
    /// control-flow tail inline.
    fn emit_match_arm(
        &self,
        block: &BasicBlock,
        join: Option<MatchJoin>,
        out: &mut String,
    ) -> Result<flow_state::Flow, EmitError> {
        match join {
            Some(MatchJoin::Hoisted(_)) => {
                self.emit_block_as_match_arm(block, out)?;
                Ok(self.flow.last_flow())
            }
            Some(MatchJoin::Region(rejoin)) => {
                if block.id != rejoin {
                    self.emit_block_until_goto(block, rejoin, RegionExit::Join, out)?;
                }
                Ok(self.flow.last_flow())
            }
            None => self.emit_region_flow(block, out),
        }
    }

    /// Emits a match arm body whose trailing `Goto` to the shared join is dropped.
    ///
    /// Only used on the hoisted-join path, where the join block is emitted once
    /// after the whole `match` and every arm falls straight through to it.
    pub(super) fn emit_block_as_match_arm(
        &self,
        block: &BasicBlock,
        out: &mut String,
    ) -> Result<(), EmitError> {
        for statement in &block.statements {
            self.emit_statement_for_block(block, statement, out)?;
        }
        match &block.terminator {
            Some(Terminator::Goto(target)) => self.give_back_before(target, out),
            Some(terminator) => self.emit_terminator(block.id, terminator, out),
            None => Err(EmitError::new("basic block has no terminator")),
        }
    }

    /// Finds a single join block that every arm falls straight through to.
    ///
    /// Returns `Some(join)` only when every arm target's direct terminator is a
    /// `Goto` to the same block or a diverging terminator; the shared block can
    /// then be hoisted out of the `match`. Returns `None` when the arms have
    /// heterogeneous successors (an arm ends in a `Switch`/`Call`/`Await`/`Match`,
    /// or two arms `Goto` different blocks), because in that case there is no
    /// single block to hoist and each arm must carry its own control-flow tail.
    pub(super) fn match_join(
        &self,
        arms: &[smelt_mir::MatchArm],
        default: Option<smelt_mir::BlockId>,
    ) -> Result<Option<smelt_mir::BlockId>, EmitError> {
        let mut join = None;
        for target in arms.iter().map(|arm| arm.target).chain(default) {
            let block = self.block(target)?;
            match &block.terminator {
                Some(Terminator::Goto(join_target)) => {
                    if join
                        .replace(*join_target)
                        .is_some_and(|seen| seen != *join_target)
                    {
                        return Ok(None);
                    }
                }
                // A diverging arm imposes no join constraint.
                Some(Terminator::Return(_) | Terminator::Throw(_)) => {}
                // An arm ending in a branch/loop/call reaches its continuation
                // only transitively, so no single block can be hoisted.
                _ => return Ok(None),
            }
        }
        Ok(join)
    }

    /// Whether a match over a JavaScript string compares code units: a label
    /// has a lone surrogate, which Rust text cannot spell, or a U+FFFD, which is
    /// also how the text of a lone surrogate reads.
    fn match_reads_units(
        &self,
        scrutinee: &Operand,
        arms: &[smelt_mir::MatchArm],
    ) -> Result<bool, EmitError> {
        if let Some(Place::Local(local)) = scrutinee.place()
            && self.local_is_static_typeof_str(*local)
        {
            return Ok(false);
        }
        let types = &self.mir.types;
        let text_ty = match types.get(self.operand_ty(scrutinee)?) {
            Some(Type::Optional(inner, _)) => types.get(*inner),
            whole => whole,
        };
        Ok(text_ty == Some(&Type::String)
            && arms.iter().any(|arm| {
                matches!(&arm.label, Constant::StringUnits(_))
                    || matches!(&arm.label, Constant::String(text) if text.contains(char::REPLACEMENT_CHARACTER))
            }))
    }

    /// Writes the head of a match over `scrutinee`, up to its first arm.
    ///
    /// Rust keeps what the head borrows until the last arm ends, and an arm may
    /// write the very field the head read (`switch (box.text) { case "a":
    /// box.text = "b" }`), or the list or dictionary (`switch (rows[0])`). A value
    /// read through a cell is therefore bound in a statement of its own, which
    /// ends that borrow. So is an element, whose read builds an owned value.
    pub(super) fn open_match(
        &self,
        scrutinee: &Operand,
        arms: &[smelt_mir::MatchArm],
        out: &mut String,
    ) -> Result<MatchLabels, EmitError> {
        let scrutinee_ty = self.operand_ty(scrutinee)?;
        let labels = MatchLabels {
            scrutinee_ty,
            by_units: self.match_reads_units(scrutinee, arms)?,
            name_all: self.mir.arms_name_all(scrutinee_ty, arms),
        };
        let reads_element = scrutinee
            .place()
            .is_some_and(|place| self.index_place_read_is_owned(place));
        let held = if reads_element || self.operand_reads_through_ref_cell(scrutinee) {
            out.push_str(&format!(
                "    let smelt_matched = {};\n",
                self.operand_expr(scrutinee)?.delimited()
            ));
            Some(RustExpr::path("smelt_matched"))
        } else {
            None
        };
        let matched = if self.mir.types.get(scrutinee_ty) == Some(&Type::Unknown) {
            held.map_or_else(|| self.operand_borrow_expr(scrutinee), Ok)?
                .looked_at()
        } else {
            self.match_scrutinee_expr(scrutinee, held.as_ref(), labels.by_units)?
        };
        out.push_str(&format!("    match {} {{\n", matched.delimited()));
        Ok(labels)
    }

    /// Converts a match scrutinee operand to its Rust text representation, or to
    /// its code units where the match [reads them](Self::match_reads_units).
    /// `held` is the binding that holds its value, where one does.
    fn match_scrutinee_expr(
        &self,
        operand: &Operand,
        held: Option<&RustExpr>,
        by_units: bool,
    ) -> Result<RustExpr, EmitError> {
        let operand_ty = self.operand_ty(operand)?;
        let owned = || held.cloned().map_or_else(|| self.operand_expr(operand), Ok);
        let borrowed = || {
            held.cloned()
                .map_or_else(|| self.operand_borrow_expr(operand), Ok)
        };
        let read = |place: &Place| held.cloned().map_or_else(|| self.place_expr(place), Ok);
        if by_units {
            return Ok(borrowed()?.postfix(
                if matches!(self.mir.types.get(operand_ty), Some(Type::Optional(..))) {
                    ".as_ref().map(|smelt_text| smelt_text.units())"
                } else {
                    ".units()"
                },
            ));
        }
        // Compare the resolved type directly rather than interning `Type::String | Type::PyStr`
        // and comparing ids: a program that never uses a string (e.g. a switch
        // over a purely numeric enum) may not have `Type::String | Type::PyStr` in the type
        // table at all, and requiring it there would spuriously error.
        if self.mir.types.get(operand_ty).is_some_and(Type::is_text) {
            match operand {
                // A local narrowed to `&'static str` (see
                // `emitter::typeof_str_locals`) is already the `&str` the string
                // arms match against, and has no `.as_str()` to call.
                Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
                    if self.local_is_static_typeof_str(*local) =>
                {
                    self.place_expr(&Place::Local(*local))
                }
                // A JavaScript string is matched by its text against the
                // `&str` case labels.
                Operand::Copy(place) | Operand::Move(place)
                    if self.mir.types.get(operand_ty) == Some(&Type::String) =>
                {
                    Ok(read(place)?.postfix(".to_string_lossy().as_str()"))
                }
                Operand::Copy(place) | Operand::Move(place) => {
                    Ok(read(place)?.postfix(".as_str()"))
                }
                Operand::Const(Constant::String(value)) => {
                    Ok(RustExpr::chain(format!("{value:?}")))
                }
                Operand::Const(_) => self.operand_expr(operand),
            }
        } else if matches!(
            self.mir.types.get(operand_ty),
            Some(Type::Optional(inner, _)) if self.mir.types.get(*inner).is_some_and(Type::is_text)
        ) {
            let receiver = owned()?;
            if matches!(self.mir.types.get(operand_ty), Some(Type::Optional(inner, _)) if self.mir.types.get(*inner) == Some(&Type::String))
            {
                return Ok(
                    receiver.postfix(".map(|smelt_text| smelt_text.to_string_lossy()).as_deref()")
                );
            }
            Ok(receiver.postfix(".as_deref()"))
        } else if self.mir.types.get(operand_ty) == Some(&Type::PyInt) {
            // By its number, which a `bool` and a member of an `Enum` have too.
            Ok(borrowed()?.postfix(".as_small()"))
        } else {
            owned()
        }
    }

    /// Converts a constant to its match label text.
    fn match_label_expr(&self, constant: &Constant) -> Result<RustExpr, EmitError> {
        if let Constant::String(value) = constant {
            Ok(RustExpr::chain(format!("{value:?}")))
        } else {
            constant_expr(constant, self.indexes_utf16(), self.context)
        }
    }

    /// Converts a constant to a Rust match label for the scrutinee type.
    fn match_label_for_scrutinee(
        &self,
        constant: &Constant,
        MatchLabels {
            scrutinee_ty,
            by_units,
            ..
        }: MatchLabels,
    ) -> Result<MatchLabel, EmitError> {
        if self.mir.types.get(scrutinee_ty) == Some(&Type::Unknown) {
            return self.untyped_label(constant);
        }
        if by_units {
            let spelled = if let Constant::String(text) = constant {
                Some(text.encode_utf16().collect::<Vec<_>>())
            } else if let Constant::StringUnits(units) = constant {
                Some(units.clone())
            } else {
                None
            };
            if let Some(label_units) = spelled {
                let label = format!("{label_units:?}");
                return Ok(MatchLabel::plain(
                    self.label_in_optional(scrutinee_ty, label),
                ));
            }
        }
        if matches!(
            self.mir.types.get(scrutinee_ty),
            Some(Type::Optional(inner, _)) if self.mir.types.get(*inner).is_some_and(Type::is_text)
        ) && let Constant::String(value) = constant
        {
            return Ok(MatchLabel::plain(format!("Some({value:?})")));
        }
        if self.mir.types.get(scrutinee_ty) == Some(&Type::PyInt)
            && let Constant::PyInt(digits) = constant
        {
            return Ok(MatchLabel::plain(format!("Some({digits})")));
        }
        let label = self.match_label_expr(constant)?.into_string();
        Ok(MatchLabel::plain(
            if matches!(constant, Constant::Variant(..)) {
                self.label_in_optional(scrutinee_ty, label)
            } else {
                label
            },
        ))
    }

    /// The pattern of the values without a type that are `===` to `constant`.
    fn untyped_label(&self, constant: &Constant) -> Result<MatchLabel, EmitError> {
        if let Constant::Bool(value) = constant {
            return Ok(MatchLabel::plain(format!("SmeltUnknown::Bool({value})")));
        }
        let spelled = self.match_label_expr(constant)?;
        let label = spelled.delimited();
        let (pattern, value) = match constant {
            Constant::String(_) => ("SmeltUnknown::String(smelt_label)", label.to_owned()),
            Constant::Variant(_, own) => ("SmeltUnknown::String(smelt_label)", format!("{own:?}")),
            Constant::Int(value) => ("SmeltUnknown::Number(smelt_label)", format!("{value}_f64")),
            Constant::Float(_) => ("SmeltUnknown::Number(smelt_label)", label.to_owned()),
            Constant::Undefined => return Ok(MatchLabel::plain("SmeltUnknown::Undefined".into())),
            Constant::None | Constant::Declined => {
                return Ok(MatchLabel::plain("SmeltUnknown::Null".into()));
            }
            Constant::Bool(_)
            | Constant::BigInt(_)
            | Constant::PyInt(_)
            | Constant::StringUnits(_)
            | Constant::Symbol(_) => (
                "smelt_label",
                format!("IntoSmeltUnknown::into_smelt_unknown({label})"),
            ),
        };
        Ok(MatchLabel {
            pattern: pattern.to_owned(),
            guard: Some(format!("*smelt_label == {value}")),
        })
    }

    /// The arms of a `match` as Rust writes them: `case` labels that share a body
    /// are one arm, and labels that share the body of `default` are left to it.
    pub(super) fn shared_arms(
        &self,
        arms: &[smelt_mir::MatchArm],
        default: Option<smelt_mir::BlockId>,
        labels: MatchLabels,
    ) -> Result<Vec<(String, smelt_mir::BlockId)>, EmitError> {
        arms.chunk_by(|one, next| one.target == next.target)
            .filter(|shared| {
                // The first label equal to the value decides, so one that comes
                // again with another body keeps its arm.
                shared.iter().any(|arm| {
                    Some(arm.target) != default
                        || arms
                            .iter()
                            .any(|other| other.label == arm.label && other.target != arm.target)
                })
            })
            .map(|shared| {
                let written = shared
                    .iter()
                    .map(|arm| self.match_label_for_scrutinee(&arm.label, labels))
                    .collect::<Result<Vec<_>, _>>()?;
                let target = shared
                    .first()
                    .ok_or_else(|| EmitError::new("a match arm has no label"))?
                    .target;
                Ok((MatchLabel::any_of(&written), target))
            })
            .collect()
    }

    /// `label`, of what a scrutinee of type `ty` holds, as a label of the scrutinee.
    fn label_in_optional(&self, ty: TypeId, label: String) -> String {
        if matches!(self.mir.types.get(ty), Some(Type::Optional(..))) {
            format!("Some({label})")
        } else {
            label
        }
    }
}

/// The pattern of one `case` label.
struct MatchLabel {
    /// The Rust pattern.
    pattern: String,
    /// What a value of that pattern has to pass besides, as `smelt_label`.
    guard: Option<String>,
}

impl MatchLabel {
    /// A label that its pattern says whole.
    const fn plain(pattern: String) -> Self {
        Self {
            pattern,
            guard: None,
        }
    }

    /// One arm head for the values of any of `labels`.
    fn any_of(labels: &[Self]) -> String {
        let patterns = labels.iter().map(|label| label.pattern.as_str());
        let guards = labels
            .iter()
            .filter_map(|label| label.guard.as_deref())
            .collect::<Vec<_>>();
        if guards.is_empty() {
            return patterns.collect::<Vec<_>>().join(" | ");
        }
        // A guard is of its whole arm, so labels of one pattern share theirs, and
        // others are tests of the value.
        if let Some(first) = labels.first()
            && guards.len() == labels.len()
            && labels.iter().all(|label| label.pattern == first.pattern)
        {
            return format!("{} if {}", first.pattern, guards.join(" || "));
        }
        let tests = labels.iter().map(|Self { pattern, guard }| {
            guard.as_ref().map_or_else(
                || format!("matches!(smelt_value, {pattern})"),
                |test| format!("matches!(smelt_value, {pattern} if {test})"),
            )
        });
        format!("smelt_value if {}", tests.collect::<Vec<_>>().join(" || "))
    }
}

/// How the labels of a `match` are written, for the scrutinee its head reads
/// (see [`FunctionEmitter::open_match`]).
#[derive(Clone, Copy)]
pub(super) struct MatchLabels {
    /// The scrutinee's type.
    scrutinee_ty: TypeId,
    /// Whether the head answers the code units of a string.
    by_units: bool,
    /// Whether the arms name every value there is, so that nothing is left for a `_`.
    pub(super) name_all: bool,
}

/// Where the arms of a function-level `match` rejoin (see
/// [`FunctionEmitter::emit_match`]).
#[derive(Clone, Copy)]
enum MatchJoin {
    /// Every arm `Goto`s this block directly (or diverges).
    Hoisted(smelt_mir::BlockId),
    /// The arms reach this block, the `match`'s immediate post-dominator,
    /// through their own control flow.
    Region(smelt_mir::BlockId),
}

/// The arm targets of a `match`, then its catch-all target.
pub(super) fn match_targets(
    arms: &[smelt_mir::MatchArm],
    default: Option<smelt_mir::BlockId>,
) -> Vec<smelt_mir::BlockId> {
    arms.iter().map(|arm| arm.target).chain(default).collect()
}
