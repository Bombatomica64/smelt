//! Emission of a call of Python's standard library: the runtime's function that
//! the row of `smelt_stdlib::py_library` names, given each operand by
//! reference and a `bool` by value.

use smelt_hir::{PyLibraryFunction, Type};
use smelt_mir::Operand;
use smelt_stdlib::StdlibClass;

use super::{EmitError, FunctionEmitter, RustExpr};

impl FunctionEmitter<'_> {
    /// The call of `function` with `args`, whose result has the type the
    /// frontend gave the call.
    pub(super) fn py_library_call_expr(
        &self,
        function: PyLibraryFunction,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let row = function.row();
        let fixed = row.fixed_operands().unwrap_or(args.len()).min(args.len());
        let (single, packed) = args.split_at(fixed);
        let mut rendered = Vec::with_capacity(single.len().saturating_add(1));
        for arg in single {
            let is_kept_function = row.given_functions == smelt_stdlib::PyGivenFunctions::Kept
                && matches!(
                    self.mir.types.get(self.operand_ty(arg)?),
                    Some(Type::Function(_))
                );
            rendered.push(if is_kept_function {
                format!("&{}", self.operand_expr(arg)?.tight())
            } else {
                self.borrowed_operand(arg)?
            });
        }
        if row.fixed_operands().is_some() {
            // The runtime takes these as trait objects, which a `str` is only
            // behind a reference of its own.
            let items = packed
                .iter()
                .map(|arg| {
                    let item = self.borrowed_operand(arg)?;
                    let is_written = matches!(arg, Operand::Const(smelt_mir::Constant::String(_)));
                    Ok(if is_written { format!("&{item}") } else { item })
                })
                .collect::<Result<Vec<_>, EmitError>>()?;
            rendered.push(format!("&[{}]", items.join(", ")));
        }
        Ok(RustExpr::atom(format!(
            "{}({})",
            row.rust,
            rendered.join(", ")
        )))
    }

    /// `arg` by reference: a written text as it is, and `None` for the operand
    /// that is only `None`. A `bool` goes by value.
    fn borrowed_operand(&self, arg: &Operand) -> Result<String, EmitError> {
        if let Operand::Const(smelt_mir::Constant::String(text)) = arg {
            return Ok(format!("{text:?}"));
        }
        let ty = self.mir.types.get(self.operand_ty(arg)?);
        if matches!(ty, Some(Type::None(_))) {
            return Ok("&None".to_owned());
        }
        if matches!(ty, Some(Type::Bool)) {
            return Ok(self.operand_expr(arg)?.into_string());
        }
        if matches!(ty, Some(Type::Function(_))) {
            // The function itself, whether the operand shares or borrows it.
            return Ok(format!("&*{}", self.operand_borrow_expr(arg)?.tight()));
        }
        Ok(format!("&{}", self.operand_borrow_expr(arg)?.tight()))
    }

    /// Whether `ty` is a class of the library table whose instances have
    /// Python's order, which its Rust type's `Ord` is.
    pub(super) fn is_ordered_library_class(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return false;
        };
        self.mir
            .symbols
            .get(*name)
            .and_then(smelt_stdlib::py_library_class_of_symbol)
            .is_some_and(|class| class.is_ordered)
    }

    /// Whether `name` is a class of the library table.
    pub(super) fn is_py_library_symbol(&self, name: smelt_hir::Symbol) -> Result<bool, EmitError> {
        Ok(matches!(
            self.stdlib_class_of_symbol(name)?,
            Some(StdlibClass::PyLibrary(_))
        ))
    }

    /// Whether `ty` is a class of the library table.
    pub(super) fn is_py_library_class(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return false;
        };
        matches!(
            self.stdlib_class_of_symbol(*name),
            Ok(Some(StdlibClass::PyLibrary(_)))
        )
    }
}
