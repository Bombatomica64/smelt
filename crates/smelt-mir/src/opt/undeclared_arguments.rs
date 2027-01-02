//! Drop the arguments of a list callback that it does not declare.
//!
//! ```text
//! %1: fn(Float, Float, List<Float>) -> Bool = closure#0   // (x) => x > 2
//! %2 = list_filter %0, %1
//! ```
//!
//! An array method gives its callback the item, its index and the list, and the
//! type of the temporary says so although the closure takes the item alone. A
//! function that is given more than it declares never sees the rest, so the type
//! can stop where the closure does: `%1: fn(Float) -> Bool`. The method then hands
//! over the item and nothing else, as `xs.iter().filter(|x| ..)` does.
//!
//! Only a temporary that one list method reads and nothing else, which is given one
//! closure: no other code sees its type. A closure or a type with a rest parameter
//! is left as it is, for that one does see every argument.
//!
//! [`crate::list_chains`] depends on it: where methods become one loop there is no
//! list to hand over.

use smelt_hir::{Type, TypeId};

use super::Pass;
use crate::footprint::closure_in;
use crate::{LocalId, Mir, MirBody, Rvalue, Statement};

/// Variables and the types they get.
type Retyped<T> = Vec<(LocalId, T)>;

/// See the module docs.
#[derive(Debug, Default)]
pub struct UndeclaredArguments;

impl Pass for UndeclaredArguments {
    fn run(&self, mir: &mut Mir) -> bool {
        let fewer: Vec<Retyped<Type>> = mir
            .bodies()
            .map(|body| {
                let single = body.view().single_use_temps();
                let values = body.blocks.iter().flat_map(|block| &block.statements);
                values
                    .filter_map(Statement::value)
                    .filter_map(|value| {
                        if let Rvalue::ListCallback { callback, .. }
                        | Rvalue::ListReduce { callback, .. } = value
                        {
                            callback.local()
                        } else {
                            None
                        }
                    })
                    .filter(|callback| single.contains(callback))
                    .filter_map(|callback| Some((callback, declared(mir, body, callback)?)))
                    .collect()
            })
            .collect();
        let found: Vec<Retyped<TypeId>> = fewer
            .into_iter()
            .map(|of_body| {
                let interned = of_body
                    .into_iter()
                    .map(|(local, ty)| (local, mir.types.intern(ty)));
                interned.collect()
            })
            .collect();
        let changed = found.iter().any(|of_body| !of_body.is_empty());
        for (body, callbacks) in mir.bodies_mut().zip(found) {
            for (local, ty) in callbacks {
                let index = usize::try_from(local.0).unwrap_or(usize::MAX);
                if let Some(decl) = body.locals.get_mut(index) {
                    decl.ty = ty;
                }
            }
        }
        if changed {
            // A subclass of a generic class has the new types at its arguments.
            crate::lower::intern_inherited_member_types(mir);
        }
        changed
    }
}

/// The type of `callback` without the parameters its closure does not declare, if it
/// has any.
fn declared(mir: &Mir, body: MirBody<'_>, callback: LocalId) -> Option<Type> {
    let closure = mir.closure(closure_in(body, callback)?)?;
    let Some(Type::Function(given)) = mir.types.get(body.local_decl(callback)?.ty) else {
        return None;
    };
    let count = closure.params.len();
    if given.params.len() <= count || given.rest.is_some() || closure.rest.is_some() {
        return None;
    }
    let mut function = given.clone();
    function.params.truncate(count);
    function.mutable_params.retain(|index| *index < count);
    function.required_params = function.required_params.map(|required| required.min(count));
    Some(Type::Function(function))
}
