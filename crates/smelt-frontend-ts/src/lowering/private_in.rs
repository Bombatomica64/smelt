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
//! `value.#x` on an untyped value can only be such a member. For an instance
//! member the value is converted to the class ([`ModuleBuilder::private_receiver`]);
//! for a static one it is tested to be the class, and names it from then on
//! ([`ModuleBuilder::on_private_class`]). Any other object throws.

use std::collections::HashMap;

use oxc::ast::ast::PrivateInExpression;
use oxc::ast::ast::{
    BinaryExpression, Class, ClassElement, Expression, IdentifierReference, MethodDefinitionKind,
    PropertyKey,
};
use oxc::span::GetSpan;
use oxc::syntax::operator::{AssignmentOperator, BinaryOperator};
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

impl PrivateUse {
    /// What an assignment by `operator` does first.
    pub(in crate::lowering) fn of_assignment(operator: AssignmentOperator) -> Self {
        if operator == AssignmentOperator::Assign {
            Self::Write
        } else {
            Self::Read
        }
    }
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

    /// Whether the private name `name` is a static's.
    pub(in crate::lowering) fn is_private_static(&self, name: &str) -> bool {
        self.private_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.names.get(name))
            .is_some_and(|member| member.on_class)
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
            Expression::BinaryExpression(binary) => named_instance_test(binary).or_else(|| {
                let (Expression::Identifier(tested), BinaryOperator::Instanceof) =
                    (&binary.left, binary.operator)
                else {
                    return None;
                };
                Some((&**tested, self.intl_class(&binary.right)?))
            }),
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
        let frame = self.tested_frame(name, span, body);
        let kind = match (declarer.member.on_class, frame) {
            (true, _) => ExprKind::BinOp {
                op: BinOp::JsStrictEq,
                lhs: value,
                rhs: self.private_class_value(&declarer, name, test.left.span(), body)?,
            },
            (false, Some(target)) => ExprKind::InstanceOfValue { value, target },
            (false, None) => ExprKind::InstanceOf {
                value,
                class: declarer.symbol,
                rebound: false,
            },
        };
        Ok(body.push_expr(Expr { kind, ty, span }))
    }

    /// The statics frame that a use of `#name` tests against
    /// ([`Self::tested_frame_name`]).
    fn tested_frame(
        &self,
        name: &str,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let frame = self.scope.lookup(&self.tested_frame_name(name)?)?;
        Some(body.push_expr(Expr {
            kind: ExprKind::Local(frame),
            ty: Self::local_ty(body, frame),
            span,
        }))
    }

    /// The class `declarer`, whose static `#name` is used at `at`, as the value a
    /// receiver is compared with.
    fn private_class_value(
        &mut self,
        declarer: &Declarer,
        name: &str,
        at: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.tested_frame(name, self.span(at.start, at.end), body)
            .map_or_else(
                || self.class_value_expression(&declarer.text, at.start, at.end, body),
                Ok,
            )
    }

    /// The class `object` was tested to be, where a private static is used on it
    /// ([`Self::on_private_class`]). A class made at each evaluation has no
    /// name to use: what it was tested to be is a frame
    /// ([`Self::tested_receiver`]).
    pub(in crate::lowering) fn tested_private_class(
        &self,
        object: &Expression<'_>,
    ) -> Option<String> {
        let (_, class) = self.tested_private(object)?;
        self.ctx
            .evaluation_statics
            .values()
            .all(|evaluation| evaluation.binding.as_ref() != Some(class))
            .then(|| class.clone())
    }

    /// The test `object` passed, where a private static is used on it.
    fn tested_private(&self, object: &Expression<'_>) -> Option<&(oxc::span::Span, String)> {
        self.tested_private_class
            .as_ref()
            .filter(|(span, _)| *span == object.span())
    }

    /// `object`, whose private `#name` is used: the frame it was tested to be,
    /// where it was.
    pub(in crate::lowering) fn tested_receiver(
        &mut self,
        object: &Expression<'_>,
        name: &str,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.expression_span(object);
        if self.tested_private(object).is_some()
            && let Some(frame) = self.tested_frame(name, span, body)
        {
            return Ok(frame);
        }
        self.expression(object, body)
    }

    /// The class whose private static `#name` is used on `object`, when only a
    /// test tells that `object` is that class: it neither names a class nor was
    /// tested already.
    fn private_class_to_test(&self, object: &Expression<'_>, name: &str) -> Option<Declarer> {
        let declarer = self
            .private_name_declarer(name)
            .filter(|declarer| declarer.member.on_class)?;
        let named = self.names_tested_frame(object, name)
            || self.static_method_receiver(object).is_some()
            || self
                .static_class_receiver(object)
                .is_some_and(|class| class == declarer.text || self.classes.item(&class).is_some());
        (!named && self.tested_private(object).is_none()).then_some(declarer)
    }

    /// Whether `object` is the name, in its own body, of a class evaluated each
    /// time it is reached: the variable that holds the frame `#name` is tested
    /// against ([`Self::tested_frame_name`]).
    fn names_tested_frame(&self, object: &Expression<'_>, name: &str) -> bool {
        let Expression::Identifier(object) = object else {
            return false;
        };
        self.tested_frame_name(name)
            .and_then(|frame| self.scope.lookup(&frame))
            .is_some_and(|frame| self.scope.lookup(object.name.as_str()) == Some(frame))
    }

    /// What `lower` makes of a use of the private static `#name` of `object`, an
    /// object that is no name of a class: a test that it is the class declaring
    /// `#name`, which throws for any other value, and then the use, for which
    /// `object` names that class. `None` when `object` needs no test.
    pub(in crate::lowering) fn on_private_class(
        &mut self,
        object: &Expression<'_>,
        (name, private_use): (&str, PrivateUse),
        body: &mut Body,
        lower: impl FnOnce(&mut Self, &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(declarer) = self.private_class_to_test(object, name) else {
            return Ok(None);
        };
        let span = self.expression_span(object);
        let block = body.push_block(span);
        let used = self.with_stmt_block(block, |this| {
            this.test_private_class(&declarer, object, (name, private_use), body)?;
            let outer = this
                .tested_private_class
                .replace((object.span(), declarer.text.clone()));
            let used = lower(this, body);
            this.tested_private_class = outer;
            used
        })?;
        Ok(used.map(|value| Self::block_value(block, value, span, body)))
    }

    /// Throw unless `object`, whose private static `#name` is used, is the class
    /// `declarer`.
    fn test_private_class(
        &mut self,
        declarer: &Declarer,
        object: &Expression<'_>,
        (name, private_use): (&str, PrivateUse),
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let span = self.expression_span(object);
        let mut receiver = self.expression(object, body)?;
        let refusal = PrivateRefusal::new(declarer, name, private_use);
        // A static method or accessor is looked for on any value.
        if !declarer.member.is_method {
            receiver = self.present_object(receiver, &refusal.absent, None, body);
        }
        let class = self.private_class_value(declarer, name, object.span(), body)?;
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let is_class = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::JsStrictEq,
                lhs: receiver,
                rhs: class,
            },
            ty: bool_ty,
            span,
        });
        self.throw_unless(is_class, refusal.foreign, span, body);
        Ok(())
    }

    /// Throw the `TypeError` with the text `message` unless `holds`.
    fn throw_unless(
        &mut self,
        holds: smelt_hir::ExprId,
        message: String,
        span: smelt_hir::Span,
        body: &mut Body,
    ) {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let cond = body.push_expr(Expr {
            kind: ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand: holds,
            },
            ty: bool_ty,
            span,
        });
        let text = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(message)),
            ty: string_ty,
            span,
        });
        let error = self.error_object_from_message(Some(text), "TypeError", span, body);
        let then_block = body.push_block(span);
        body.push_stmt_to_block(then_block, Stmt::Throw(error));
        self.push_stmt_to_sink(
            body,
            Stmt::If {
                cond,
                then_block,
                else_block: None,
            },
        );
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
        let refusal = PrivateRefusal::new(&declarer, name, private_use);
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
        let block = body.push_block(span);
        let instance = self.with_stmt_block(block, |this| {
            let present = this.present_object(receiver, &refusal.absent, None, body);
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
            this.throw_unless(is_instance, refusal.foreign, span, body);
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
        let converted = body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty: class_ty,
            span,
        });
        let is_this = matches!(
            body.expr_at(receiver).map(|expr| &expr.kind),
            Some(ExprKind::ThisRead)
        );
        if !is_this {
            return converted;
        }
        self.called_on_instance(class_ty, converted, span, body)
    }

    /// The instance of `class_ty` the call installed as `this`, or `otherwise`
    /// when it installed something else.
    pub(in crate::lowering) fn called_on_instance(
        &mut self,
        class_ty: smelt_hir::TypeId,
        otherwise: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let maybe_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Optional(class_ty, Absence::Undefined));
        let optional = body.push_expr(Expr {
            kind: ExprKind::ThisRead,
            ty: maybe_ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce {
                optional,
                fallback: otherwise,
            },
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
        // The source's spelling, whatever class above declares the name too.
        let key = format!("#{}", smelt_hir::declared_private_name(name));
        let searched = ObjectUse::Contains(Some(key.clone()));
        self.present_object(value, &searched, Some(key), body)
    }

    /// `value`, used as an object: an absent one throws the `TypeError` of
    /// `object_use` naming the one it is, an untyped one too. `searched` is the
    /// key of a `key in value`, which refuses a primitive as well.
    fn present_object(
        &self,
        value: smelt_hir::ExprId,
        object_use: &ObjectUse,
        searched: Option<String>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        if !matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown)) {
            return self.checked_present(value, object_use, body);
        }
        let span = Self::body_expr_span(body, value);
        body.push_expr(Expr {
            kind: ExprKind::PresentValue {
                value,
                message: AbsentMessage {
                    message: object_use.message(Absence::Undefined),
                    null: Some(object_use.message(Absence::Null)),
                    searched,
                },
            },
            ty,
            span,
        })
    }
}

/// What a use of a private member says of an object that does not have it.
struct PrivateRefusal {
    /// The use, as the error of an absent object spells it.
    absent: ObjectUse,
    /// The error text for any other object.
    foreign: String,
}

impl PrivateRefusal {
    /// The refusal of `private_use` of the member `#name` of `declarer`.
    fn new(declarer: &Declarer, name: &str, private_use: PrivateUse) -> Self {
        let shown = format!("#{}", smelt_hir::declared_private_name(name));
        let PrivateMember {
            on_class,
            is_method,
        } = declarer.member;
        // Node looks for a method by its class, and says so.
        if is_method {
            let kind = if on_class {
                "class"
            } else {
                "an instance of class"
            };
            return Self {
                absent: ObjectUse::Read(Some(declarer.text.clone())),
                foreign: format!("Receiver must be {kind} {}", declarer.text),
            };
        }
        match private_use {
            PrivateUse::Read => Self {
                foreign: format!(
                    "Cannot read private member {shown} from an object whose class did not declare it"
                ),
                absent: ObjectUse::Read(Some(shown)),
            },
            PrivateUse::Write => Self {
                foreign: format!(
                    "Cannot write private member {shown} to an object whose class did not declare it"
                ),
                absent: ObjectUse::Write(Some(shown)),
            },
        }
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
