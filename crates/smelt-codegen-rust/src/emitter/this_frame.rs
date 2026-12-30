//! The receiver-channel prologue a generated frame starts with.
//!
//! JavaScript passes `this` to each call like a hidden argument: a member call,
//! `.call`/`.apply`/`.bind` supply a receiver and a plain call supplies
//! `undefined`. The runtime's channel holds a receiver only between the install
//! at a call and the callee's entry, so a function, method, closure or
//! generator body that reads `this` takes it as its first act. One that does not,
//! that such a call can enter and that can hand the receiver on to a plain call --
//! `f()`, a callback a helper invokes -- clears it, so that call observes
//! `undefined`. Any other body (`smelt_mir::this_channel`) has no prologue, as in a
//! hand port. An ARROW (`ClosureThis::Lexical`) has no `this` of its own: it never takes, and
//! its `this` is the enclosing frame's `smelt_frame_this`, cloned into it like a
//! capture. A program that never needs the channel (`Need::ThisChannel`) emits
//! no prologue at all.

use super::*;

impl FunctionEmitter<'_> {
    /// Whether this frame needs the receiver it took at entry: its own body
    /// reads `this`, or an ARROW it creates (at any depth of arrows) does.
    pub(super) fn body_reads_this(&self) -> bool {
        smelt_mir::this_channel::blocks_read_frame_this(self.mir, &self.function.blocks)
    }

    /// Whether an arrow closure reads its enclosing frame's `this` (directly
    /// or through a nested arrow); `false` for any other closure, whose `this`
    /// is its own.
    pub(super) fn closure_needs_frame_this(&self, id: smelt_mir::ClosureId) -> bool {
        smelt_mir::this_channel::arrow_reads_frame_this(self.mir, id)
    }

    /// The frame prologue statement (without indentation or newline), or
    /// `None` in a program without the receiver channel or for a frame that
    /// leaves it as it is.
    pub(super) fn this_frame_prologue(&self) -> Option<&'static str> {
        self.this_frame_prologue_for(false)
    }

    /// [`Self::this_frame_prologue`] for a closure body; an ARROW (`lexical`)
    /// never takes the channel's receiver -- its `this` is the enclosing
    /// frame's, captured as `smelt_frame_this` -- it only clears it, where the
    /// calls it makes could hand the receiver on.
    pub(super) fn this_frame_prologue_for(&self, lexical: bool) -> Option<&'static str> {
        if !self.context.demand().has(Need::ThisChannel) {
            return None;
        }
        if !lexical && self.body_reads_this() {
            return Some("let smelt_frame_this = smelt_take_this();");
        }
        let body = self
            .closure
            .map_or(BodyOwner::Function(self.function.id), BodyOwner::Closure);
        self.context
            .clearing_frames
            .get_or_init(|| smelt_mir::this_channel::ClearingFrames::of(self.mir))
            .contains(body)
            .then_some("smelt_reset_this();")
    }

    /// The class a `this` read of type `ty` asks for an instance of. Any other
    /// read answers the receiver as an erased value.
    pub(super) fn asked_instance(&self, ty: TypeId) -> Option<TypeId> {
        match self.mir.types.get(ty) {
            Some(&Type::Optional(held, _)) => {
                matches!(self.mir.types.get(held), Some(Type::Class { .. })).then_some(held)
            }
            _ => None,
        }
    }

    /// The text of a `this` read: the receiver this frame took at entry.
    pub(super) fn this_read_text(&self) -> &'static str {
        if self.context.demand().has(Need::ThisChannel) {
            "smelt_frame_this.erased()"
        } else {
            "smelt_this()"
        }
    }
}
