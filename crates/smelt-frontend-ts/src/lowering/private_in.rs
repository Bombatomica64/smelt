//! Private names: the class each belongs to, and what that says of the object
//! it is used on.
//!
//! A private name belongs to the class body that declares it, whatever the
//! object's own members are called. The class is the innermost one around the use
//! that declares the name ([`PrivateScope`]), and is known by its symbol: a
//! parameter of the same name hides nothing.
//!
//! `#x in value` asks for that class:
//!
//! - an instance member (`#x = 1`, `#run() {}`, `get #x()`) is on the instances
//!   of the class and of its subclasses, so the test is `value instanceof C`;
//! - a static one is on the class itself, so the test is `value === C`.
//!
//! A class evaluated many times is another class each time, known by its statics
//! frame (`decls::evaluation_statics`). A primitive throws, as for `key in value`.
//!
//! `value.#x` on an untyped value can only be a member of an instance of the
//! class: the value is converted to it, and any other object throws
//! ([`ModuleBuilder::private_receiver`]).

use std::collections::HashMap;

use oxc::ast::ast::PrivateInExpression;
use oxc::ast::ast::{
    BinaryExpression, Class, ClassElement, Expression, IdentifierReference, MethodDefinitionKind,
    PropertyKey,
};
use oxc::span::GetSpan;
use oxc::syntax::operator::BinaryOperator;
use smelt_hir::{
    Absence, AbsentMessage, BinOp, Body, ErasureReason, Expr, ExprKind, Literal, Stmt, Symbol,
    Type, UnaryOp,
};

use super::ModuleBuilder;
use super::body_arena::BodyArena;
use crate::SmeltError;
use crate::context::ObjectUse;

/// A class whose members are being lowered, for the private names it declares.
pub(in crate::lowering) struct PrivateScope {
    /// Its source name and its symbol, once they are known.
    class: Option<(String, Symbol)>,
    /// Its private names.
    names: HashMap<String, PrivateMember>,
}

/// How a class declares a private name.
#[derive(Clone, Copy)]
struct PrivateMember {
    /// Whether it is static.
    on_class: bool,
    /// Whether it is a method or an accessor.
    is_method: bool,
}

/// What a use of a private member does with it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::lowering) enum PrivateUse {
    /// Reads or calls it.
    Read,
    /// Writes it.
    Write,
}

/// The class a private name belongs to.
struct Declarer {
    /// Its source name.
    text: String,
    /// Its symbol.
    symbol: Symbol,
    /// How it declares the name.
    member: PrivateMember,
}

impl ModuleBuilder<'_> {
    /// What `lower` makes of `class`, whose private names are in scope in it.
    pub(in crate::lowering) fn with_private_names<T>(
        &mut self,
        class: &Class<'_>,
        lower: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let names = class
            .body
            .body
            .iter()
            .filter_map(|element| match element.property_key()? {
                PropertyKey::PrivateIdentifier(name) => {
                    let member = PrivateMember {
                        on_class: element.r#static(),
                        is_method: matches!(element, ClassElement::MethodDefinition(method)
                            if method.kind != MethodDefinitionKind::Constructor),
                    };
                    Some((name.name.to_string(), member))
                }
                _ => None,
            })
            .collect();
        self.private_scopes
            .push(PrivateScope { class: None, names });
        let lowered = lower(self);
        self.private_scopes.pop();
        lowered
    }

    /// Say which class the innermost private names belong to.
    pub(in crate::lowering) fn name_private_scope(&mut self, text: &str, symbol: Symbol) {
        if let Some(scope) = self.private_scopes.last_mut() {
            scope.class = Some((text.to_owned(), symbol));
        }
    }

    /// The class that declares the private name `name` where it is read.
    fn private_name_declarer(&self, name: &str) -> Option<Declarer> {
        self.private_scopes.iter().rev().find_map(|scope| {
            let member = *scope.names.get(name)?;
            let (text, symbol) = scope.class.clone()?;
            Some(Declarer {
                text,
                symbol,
                member,
            })
        })
    }

    /// The class whose instances have the private member `name`.
    pub(in crate::lowering) fn private_owner(&self, name: &str) -> Option<Symbol> {
        self.private_name_declarer(name)
            .filter(|declarer| !declarer.member.on_class)
            .map(|declarer| declarer.symbol)
    }

    /// The name in scope of the statics frame that `#name in value` tests
    /// against, when the class that declares the name has one for each evaluation.
    pub(in crate::lowering) fn tested_frame_name(&self, name: &str) -> Option<String> {
        let declarer = self.private_name_declarer(name)?;
        let evaluation = self.ctx.evaluation_statics.get(&declarer.symbol)?;
        self.scope.lookup(&evaluation.frame_text)?;
        Some(evaluation.frame_text.clone())
    }

    /// The variable and the class name of a test that a variable is an instance
    /// of a class: `value instanceof C`, or `#x in value`.
    pub(in crate::lowering) fn instance_test<'e, 'a>(
        &self,
        expression: &'e Expression<'a>,
    ) -> Option<(&'e IdentifierReference<'a>, String)> {
        match expression {
            Expression::BinaryExpression(binary) => named_instance_test(binary),
            Expression::PrivateInExpression(test) => {
                let Expression::Identifier(tested) = &test.right else {
                    return None;
                };
                let declarer = self.private_name_declarer(test.left.name.as_str())?;
                (!declarer.member.on_class).then_some((tested, declarer.text))
            }
            _ => None,
        }
    }

    /// Lower `#x in value`.
    pub(in crate::lowering) fn private_in_expression(
        &mut self,
        test: &PrivateInExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let name = test.left.name.as_str();
        let span = self.span(test.span.start, test.span.end);
        let Some(declarer) = self.private_name_declarer(name) else {
            return Err(SmeltError::unsupported(
                span,
                format!("no class around this test declares `#{name}`"),
            ));
        };
        let value = self.expression(&test.right, body)?;
        let value = self.inspected_value(body, value);
        let value = self.searched_object(value, name, body);
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let frame = self
            .tested_frame_name(name)
            .and_then(|frame| self.scope.lookup(&frame))
            .map(|frame| {
                body.push_expr(Expr {
                    kind: ExprKind::Local(frame),
                    ty: Self::local_ty(body, frame),
                    span,
                })
            });
        let kind = match (declarer.member.on_class, frame) {
            (true, frame) => {
                let at = test.left.span();
                let class = match frame {
                    Some(frame) => frame,
                    None => self.class_value_expression(&declarer.text, at.start, at.end, body)?,
                };
                ExprKind::BinOp {
                    op: BinOp::Eq,
                    lhs: value,
                    rhs: class,
                }
            }
            (false, Some(target)) => ExprKind::InstanceOfValue { value, target },
            (false, None) => ExprKind::InstanceOf {
                value,
                class: declarer.symbol,
                rebound: false,
            },
        };
        Ok(body.push_expr(Expr { kind, ty, span }))
    }

    /// The object `receiver.#name` is used on. An untyped one is converted to the
    /// class that declares the name, which throws for any other object.
    pub(in crate::lowering) fn private_receiver(
        &mut self,
        receiver: smelt_hir::ExprId,
        name: &str,
        private_use: PrivateUse,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let unknown = Some(&Type::Unknown);
        if self.ctx.krate.types.get(Self::expr_ty(body, receiver)) != unknown {
            return receiver;
        }
        let Some(declarer) = self
            .private_name_declarer(name)
            .filter(|declarer| !declarer.member.on_class)
        else {
            return receiver;
        };
        let span = Self::body_expr_span(body, receiver);
        let shown = format!("#{}", smelt_hir::declared_private_name(name));
        let (absent, foreign) = match private_use {
            PrivateUse::Read => (
                ObjectUse::Read(Some(shown.clone())),
                format!(
                    "Cannot read private member {shown} from an object whose class did not declare it"
                ),
            ),
            PrivateUse::Write => (
                ObjectUse::Write(Some(shown.clone())),
                format!(
                    "Cannot write private member {shown} to an object whose class did not declare it"
                ),
            ),
        };
        let foreign = if declarer.member.is_method {
            format!("Receiver must be an instance of class {}", declarer.text)
        } else {
            foreign
        };
        let args = self
            .ctx
            .class_type_params
            .get(&declarer.symbol)
            .map_or(0, Vec::len);
        let args = (0..args)
            .map(|_| self.erase_with(ErasureReason::RuntimeNarrowing, "a private member"))
            .collect();
        let class_ty = self.ctx.krate.types.intern(Type::Class {
            name: declarer.symbol,
            args,
        });
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let block = body.push_block(span);
        let instance = self.with_stmt_block(block, |this| {
            let present = this.checked_present(receiver, &absent, body);
            let held = this.stored_in_local("__smelt_private_receiver", present, span, body);
            let ty = Self::local_ty(body, held);
            let mut push = |kind, of| body.push_expr(Expr { kind, ty: of, span });
            let tested = push(ExprKind::Local(held), ty);
            let is_instance = push(
                ExprKind::InstanceOf {
                    value: tested,
                    class: declarer.symbol,
                    rebound: false,
                },
                bool_ty,
            );
            let cond = push(
                ExprKind::UnaryOp {
                    op: UnaryOp::Not,
                    operand: is_instance,
                },
                bool_ty,
            );
            let message = push(ExprKind::Literal(Literal::String(foreign)), string_ty);
            let error = this.error_object_from_message(Some(message), "TypeError", span, body);
            let then_block = body.push_block(span);
            body.push_stmt_to_block(then_block, Stmt::Throw(error));
            let thrown = Stmt::If {
                cond,
                then_block,
                else_block: None,
            };
            this.push_stmt_to_sink(body, thrown);
            let value = body.push_expr(Expr {
                kind: ExprKind::Local(held),
                ty,
                span,
            });
            body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value,
                    target: class_ty,
                },
                ty: class_ty,
                span,
            })
        });
        if let Some(entry) = body.block_at_mut(block) {
            entry.tail = Some(instance);
        }
        body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty: class_ty,
            span,
        })
    }

    /// `value`, which `#name in value` looks at: a value that is no object throws.
    fn searched_object(
        &self,
        value: smelt_hir::ExprId,
        name: &str,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        // The source's spelling, whatever class above declares the name too.
        let key = format!("#{}", smelt_hir::declared_private_name(name));
        let searched = ObjectUse::Contains(Some(key.clone()));
        if !matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown)) {
            return self.checked_present(value, &searched, body);
        }
        let span = Self::body_expr_span(body, value);
        body.push_expr(Expr {
            kind: ExprKind::PresentValue {
                value,
                message: AbsentMessage {
                    message: searched.message(Absence::Undefined),
                    null: Some(searched.message(Absence::Null)),
                    searched: Some(key),
                },
            },
            ty,
            span,
        })
    }
}

/// The variable and the class name of `value instanceof C`.
fn named_instance_test<'e, 'a>(
    binary: &'e BinaryExpression<'a>,
) -> Option<(&'e IdentifierReference<'a>, String)> {
    if binary.operator != BinaryOperator::Instanceof {
        return None;
    }
    let (Expression::Identifier(tested), Expression::Identifier(class)) =
        (&binary.left, &binary.right)
    else {
        return None;
    };
    Some((tested, class.name.to_string()))
}
