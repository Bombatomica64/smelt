//! `"readUInt8" in value` for a host object held erased.
//!
//! The erased object carries its class as a marker and its data as entries; the
//! methods of its class are no entry of it. A key written in the program names
//! the classes that have it, so the test asks for their markers.

use std::collections::BTreeSet;

use smelt_hir::Type;
use smelt_mir::{Callee, Mir, Rvalue, Terminator};

use super::FunctionEmitter;
use crate::{EmitError, rust::RustExpr};

/// The host classes a program can hold an instance of: named by a type, or built.
#[derive(Debug, Default)]
pub(crate) struct HostClasses(BTreeSet<&'static str>);

impl HostClasses {
    /// The host classes of `mir`.
    pub(crate) fn of(mir: &Mir) -> Self {
        let mut named: BTreeSet<&str> = mir
            .types
            .all()
            .iter()
            .filter_map(|ty| {
                if let Type::Class { name, .. } = ty {
                    mir.symbols.get(*name)
                } else {
                    None
                }
            })
            .collect();
        for block in mir.bodies().flat_map(|body| body.blocks) {
            let called = match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    ..
                }) => Some(&**value),
                _ => None,
            };
            let values = block.statements.iter().filter_map(|held| held.value());
            named.extend(values.chain(called).filter_map(|value| {
                if let Rvalue::HostConstruct { class_name, .. } = value {
                    Some(class_name.as_str())
                } else {
                    None
                }
            }));
        }
        let classes = smelt_stdlib::HOST_OBJECTS
            .iter()
            .map(|host| host.class_name)
            .filter(|class| named.contains(class))
            .collect();
        Self(classes)
    }

    /// The markers of the classes of which each instance has `member` beside what
    /// every object has.
    pub(super) fn markers_with(&self, member: &str) -> Vec<&'static str> {
        if smelt_stdlib::is_object_prototype_member(member) {
            return Vec::new();
        }
        self.0
            .iter()
            .filter(|class| smelt_stdlib::host_class_has_member(class, member))
            // An erased buffer holds its size itself.
            .filter(|class| {
                !matches!(member, "length" | "byteLength")
                    || smelt_stdlib::byte_buffer_role(class).is_none()
            })
            .filter_map(|class| smelt_stdlib::host_object_marker(class))
            .collect()
    }
}

impl FunctionEmitter<'_> {
    /// `present`, or that the erased `value` is an instance of a class with one of
    /// `markers`.
    pub(super) fn host_member_expr(
        &self,
        present: &RustExpr,
        value: &RustExpr,
        markers: &[&str],
    ) -> Result<RustExpr, EmitError> {
        let marked = markers
            .iter()
            .map(|marker| format!("smelt_host.contains_key(\"{marker}\")"))
            .collect::<Vec<_>>()
            .join(" || ");
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "({} || matches!(&({}), SmeltUnknown::Object(smelt_host) if {marked}))",
                present.delimited(),
                value.delimited()
            ),
        )))
    }
}
