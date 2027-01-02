//! Recover a counted traversal of a list as a Rust iterator. The existing
//! element-view proof establishes the hard part: from the read to the next
//! read (including the back edge) or exit, no callback or alias may change
//! the list. The header only reads the length, and the slot read is first.

use super::*;
use smelt_mir::BlockId;

/// The loop header and the four locals subsumed by the iterator.
pub(super) struct Enumeration {
    /// Block testing `i < list.length`.
    pub(super) header: BlockId,
    /// List whose slots are observed in order.
    pub(super) list: LocalId,
    /// Zero-based induction variable.
    pub(super) index: LocalId,
    /// Local bound to the current element.
    pub(super) item: LocalId,
    /// Header temporaries, used only to compute the loop test.
    test: [LocalId; 2],
}

impl Enumeration {
    /// Neither statements nor declarations are needed for these bindings.
    pub(super) fn replaces(&self, local: LocalId) -> bool {
        local == self.item || local == self.index || self.test.contains(&local)
    }
}

impl FunctionEmitter<'_> {
    /// A single entry loop with a dedicated increment and a terminal exit.
    /// The preheader initializes the counter immediately before entering.
    pub(super) fn enumeration(&self) -> Option<&Enumeration> {
        self.enumeration
            .get_or_init(|| self.find_enumeration())
            .as_ref()
    }

    /// Check the header, then prove that every back edge executes the step
    /// and that no outside use observes the index or any of the replaced locals.
    fn find_enumeration(&self) -> Option<Enumeration> {
        if !matches!(self.list_body, Some(smelt_mir::BodyKey::Function(_)))
            || self.split_pieces().next().is_some()
            || self.is_in_piece()
        {
            return None;
        }
        let entry = self.block(self.function.entry).ok()?;
        let Terminator::Goto(header) = entry.terminator.as_ref()? else {
            return None;
        };
        let test = self.block(*header).ok()?;
        let [
            Statement::Assign {
                dest: len,
                value: Rvalue::Len { operand },
            },
            Statement::Assign {
                dest: flag,
                value:
                    Rvalue::Binary {
                        op: smelt_hir::BinOp::Lt,
                        lhs,
                        rhs,
                    },
            },
        ] = test.statements.as_slice()
        else {
            return None;
        };
        let Terminator::Switch {
            cond,
            then_block,
            else_block,
        } = test.terminator.as_ref()?
        else {
            return None;
        };
        let list = operand.local()?;
        let index = lhs.local()?;
        let body = self.block(*then_block).ok()?;
        // The item's own storage may start just before it is read.
        let read = body
            .statements
            .iter()
            .find(|statement| !matches!(statement, Statement::StorageLive(_)))?;
        let Statement::Assign {
            dest: item,
            value:
                Rvalue::Use(
                    Operand::Copy(Place::Index {
                        base, index: at, ..
                    })
                    | Operand::Move(Place::Index {
                        base, index: at, ..
                    }),
                ),
        } = read
        else {
            return None;
        };
        if *base != list
            || at.local() != Some(index)
            || rhs.local() != Some(*len)
            || cond.local() != Some(*flag)
            || !matches!(
                self.mir.types.get(self.local_decl(index).ok()?.ty),
                Some(Type::FixedInt(smelt_hir::IntWidth::Usize))
            )
            || !matches!(entry.statements.last()?, Statement::Assign {dest,value: Rvalue::Use(Operand::Const(Constant::Int(0)))} if *dest == index)
            || self.local_uses_shared_capture_storage(index)
            || !self.is_element_view(*item)
            // The loop holds the list for as long as it runs.
            || self.is_given_back(*item)
        {
            return None;
        }
        let plan = Enumeration {
            header: *header,
            list,
            index,
            item: *item,
            test: [*len, *flag],
        };
        let exit = self.block(*else_block).ok()?;
        if !matches!(exit.terminator, Some(Terminator::Return(_))) {
            return None;
        }
        // Past the loop its borrow is over, and so is what refers through the item.
        let through = self.referring_through(*item);
        let mut step = None;
        for block in &self.function.blocks {
            if block.id == *header {
                continue;
            }
            let term = block.terminator.as_ref()?;
            let outside = block.id == entry.id || block.id == exit.id;
            let forbidden = |local| plan.test.contains(&local) || (outside && plan.replaces(local));
            if outside
                && through.iter().any(|&id| {
                    term.reads_local(id) || block.statements.iter().any(|it| it.reads_local(id))
                })
            {
                return None;
            }
            if term.defs().is_some_and(|id| plan.replaces(id))
                || [*len, *flag, index, *item]
                    .iter()
                    .any(|&id| forbidden(id) && term.reads_local(id))
            {
                return None;
            }
            for edge in term.edges() {
                if edge.target == entry.id || edge.target == body.id {
                    return None;
                }
                if edge.target == *header
                    && block.id != entry.id
                    && (step.replace(block.id).is_some() || !is_increment(block, index))
                {
                    return None;
                }
            }
            for statement in &block.statements {
                if [*len, *flag, index, *item]
                    .iter()
                    .any(|&id| forbidden(id) && statement.reads_local(id))
                {
                    return None;
                }
                if let Some(id) = statement.defs()
                    && plan.replaces(id)
                    && !(id == index
                        && (step == Some(block.id)
                            || (block.id == entry.id
                                && std::ptr::eq(statement, entry.statements.last()?))))
                    && !(id == *item && block.id == body.id && std::ptr::eq(statement, read))
                {
                    return None;
                }
            }
        }
        step.map(|_| plan)
    }
}

/// A dedicated back edge with exactly one operation, `i = i + 1`.
fn is_increment(block: &BasicBlock, index: LocalId) -> bool {
    let [step] = block.statements.as_slice() else {
        return false;
    };
    matches!(block.terminator, Some(Terminator::Goto(_)))
        && step.defs() == Some(index)
        && matches!(step.value(), Some(Rvalue::Binary {op: smelt_hir::BinOp::Add,lhs,rhs: Operand::Const(Constant::Int(1))}) if lhs.local() == Some(index))
}
