//! Reading a member off a MODELED HOST class from rendered text.
//!
//! `emitter::place` answers `x.member` from a [`smelt_mir::Place`], whose base
//! is a MIR local. A coercion seam has no local: it holds a rendered expression
//! and the type that expression has. Structural assignability needs exactly
//! that — "a value whose type exposes every member of a target record type
//! converts by reading each target field off it" — so the member read has to be
//! spellable from text.
//!
//! It also has to be spellable at all for a host class. A `Response`'s `status`
//! is not a struct field: `SmeltResponse` stores its data privately and exposes
//! `status()`, and the frontend lowers the source read to a
//! [`smelt_hir::ResponseOp`] rather than to a field place. The table below is
//! that same member model, asked by NAME, so the conversion and the ordinary
//! `response.status` read cannot disagree about what a member means.

use crate::rust::RustExpr;
use smelt_hir::{ResponseOp, Type, TypeId};

use super::{EmitError, FunctionEmitter};

/// A member a modeled host class exposes for reading.
struct HostMember {
    /// The source-level member name (`status`, `statusText`, ...).
    name: &'static str,
    /// How the member is read.
    read: HostMemberRead,
}

/// How one host member's value is produced from a rendered receiver.
#[derive(Debug, Clone, Copy)]
pub(super) enum HostMemberRead {
    /// A `Response` member operation, emitted by `response_op_on_expr`.
    Response(ResponseOp),
}

/// The readable members of `Response`.
///
/// Only the DATA members belong here: the ones whose value a structural
/// conversion can copy into a record field. `text()`/`json()`/`clone()` are
/// operations a caller invokes, not properties a record type can declare, so
/// they are deliberately absent — a target field named after one of them finds
/// no member and the conversion declines rather than fabricating a value.
const RESPONSE_MEMBERS: &[HostMember] = &[
    HostMember {
        name: "status",
        read: HostMemberRead::Response(ResponseOp::Status),
    },
    HostMember {
        name: "statusText",
        read: HostMemberRead::Response(ResponseOp::StatusText),
    },
    HostMember {
        name: "headers",
        read: HostMemberRead::Response(ResponseOp::Headers),
    },
    HostMember {
        name: "ok",
        read: HostMemberRead::Response(ResponseOp::Ok),
    },
    HostMember {
        name: "bodyUsed",
        read: HostMemberRead::Response(ResponseOp::BodyUsed),
    },
    HostMember {
        name: "url",
        read: HostMemberRead::Response(ResponseOp::Url),
    },
    HostMember {
        name: "type",
        read: HostMemberRead::Response(ResponseOp::Type),
    },
    HostMember {
        name: "redirected",
        read: HostMemberRead::Response(ResponseOp::Redirected),
    },
];

impl FunctionEmitter<'_> {
    /// How `member` is read off a modeled host value of type `base_ty`, and the
    /// member's own type.
    ///
    /// `None` when `base_ty` is not a modeled host class with a member table,
    /// when it declares no such member, or when the member's type is not
    /// interned in this crate's type table — a crate that never mentions
    /// `Headers` has no `Type::Class { name: Headers }` to name, and declining
    /// is then the right answer because the conversion could not have been well
    /// typed anyway.
    pub(super) fn host_class_member(
        &self,
        base_ty: TypeId,
        member: &str,
    ) -> Result<Option<(HostMemberRead, TypeId)>, EmitError> {
        let Some(members) = self.host_class_members(base_ty)? else {
            return Ok(None);
        };
        let Some(entry) = members.iter().find(|entry| entry.name == member) else {
            return Ok(None);
        };
        let HostMemberRead::Response(op) = entry.read;
        Ok(self
            .response_op_result_ty(op)
            .map(|member_ty| (entry.read, member_ty)))
    }

    /// The read `read` ([`Self::host_class_member`]) of the host value `base`.
    pub(super) fn write_host_member(
        &self,
        read: HostMemberRead,
        base: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let HostMemberRead::Response(op) = read;
        let host_read = self.response_op_on_expr(op, base)?;
        // The host answers text as UTF-8; the member is a JavaScript string.
        Ok(
            if matches!(
                op,
                ResponseOp::StatusText | ResponseOp::Url | ResponseOp::Type
            ) {
                RustExpr::chain(format!(
                    "JsString::from({host_read})",
                    host_read = host_read.delimited()
                ))
            } else {
                host_read
            },
        )
    }

    /// Whether this type is a modeled host class with a member table.
    ///
    /// The gate every structural conversion FROM a host value asks first:
    /// without it a source with no table at all (a dictionary, a tuple) would
    /// report "no member exposed" for each target field and an all-optional
    /// target would be built entirely out of absent fields — a conversion that
    /// compiles and silently drops the value.
    pub(super) fn exposes_host_members(&self, ty: TypeId) -> Result<bool, EmitError> {
        Ok(self.host_class_members(ty)?.is_some())
    }

    /// The member table for a modeled host class, if it has one.
    ///
    /// The class identity comes from the shared stdlib registry, never from a
    /// name comparison spelled here: a crate that declares its own
    /// `class Response` shadows the host one, and the registry is what already
    /// knows that (it answers `None` for any name the crate declares).
    fn host_class_members(&self, ty: TypeId) -> Result<Option<&'static [HostMember]>, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        Ok(match self.stdlib_class_of_symbol(*name)? {
            Some(smelt_stdlib::StdlibClass::Response) => Some(RESPONSE_MEMBERS),
            _ => None,
        })
    }

    /// The interned type a `Response` member read produces.
    ///
    /// Mirrors the frontend's `response_op_result_type`; `None` when this crate
    /// never interned that type, which makes the whole read unavailable rather
    /// than wrongly typed.
    fn response_op_result_ty(&self, op: ResponseOp) -> Option<TypeId> {
        match op {
            ResponseOp::Status => self.find_type_id(&Type::Float),
            ResponseOp::StatusText | ResponseOp::Url | ResponseOp::Type => {
                self.find_type_id(&Type::String)
            }
            ResponseOp::Ok | ResponseOp::BodyUsed | ResponseOp::Redirected => {
                self.find_type_id(&Type::Bool)
            }
            ResponseOp::Headers => self.stdlib_class_ty(smelt_stdlib::StdlibClass::Headers),
            // Not in `RESPONSE_MEMBERS`: this path never reads them off a
            // value (the body is a stream, the rest are method calls).
            ResponseOp::Body
            | ResponseOp::Text
            | ResponseOp::Json
            | ResponseOp::FormData
            | ResponseOp::ArrayBuffer
            | ResponseOp::Bytes
            | ResponseOp::Clone => None,
        }
    }

    /// The interned `Type::Class` for a stdlib class, if this crate has one.
    ///
    /// Resolved through the registry rather than by name, for the same reason
    /// `host_class_members` is; `None` when the crate never mentions the class,
    /// which makes the member read that needs it unavailable instead of
    /// wrongly typed.
    pub(super) fn stdlib_class_ty(&self, class: smelt_stdlib::StdlibClass) -> Option<TypeId> {
        self.mir
            .types
            .all()
            .iter()
            .position(|ty| {
                matches!(ty, Type::Class { name, args }
                    if args.is_empty()
                        && self.stdlib_class_of_symbol(*name).ok().flatten() == Some(class))
            })
            .and_then(|index| u32::try_from(index).ok())
            .map(TypeId)
    }
}
