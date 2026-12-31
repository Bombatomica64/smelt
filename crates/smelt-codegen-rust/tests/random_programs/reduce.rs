//! Smaller variants of a program.
//!
//! proptest shrinks one step at a time, each depending on the last verdict, and
//! a verdict here costs a rustc run. These variants are independent of each
//! other, so a whole batch of them is judged by one compilation.

use crate::program::{
    Cond, Field, Head, Index, Item, List, Many, Maybe, Num, One, Program, Shape, Stmt, Text, Value,
};

/// Every variant of `program` one step smaller, the biggest cuts first.
pub(crate) fn variants(program: &Program) -> Vec<Program> {
    let mut out = Vec::new();
    for index in 0..program.helpers.len() {
        let mut variant = program.clone();
        variant.helpers.remove(index);
        out.push(variant);
    }
    if program.tail != 0 {
        out.push(Program {
            tail: 0,
            ..program.clone()
        });
    }
    simplify_union(program, &mut out);
    cut_statements(program, &mut out);
    simplify_expressions(program, &mut out);
    for bit in (0_u32..32).filter(|bit| program.tail >> bit & 1_u32 == 1) {
        out.push(Program {
            tail: program.tail & !(1_u32 << bit),
            ..program.clone()
        });
    }
    out
}

/// Variants with an arm less in the union type, or a field less in an arm.
fn simplify_union(program: &Program, out: &mut Vec<Program>) {
    let mut push = |union: Vec<Vec<u8>>| {
        out.push(Program {
            union,
            ..program.clone()
        });
    };
    for (index, arm) in program.union.iter().enumerate() {
        if program.union.len() > 2 {
            let mut fewer = program.union.clone();
            fewer.remove(index);
            push(fewer);
        }
        if !arm.is_empty() {
            let mut shorter = program.union.clone();
            if let Some(arm) = shorter.get_mut(index) {
                arm.pop();
            }
            push(shorter);
        }
    }
}

/// Variants with a run of statements gone, halves before single ones, or with
/// a compound statement replaced by its blocks.
fn cut_statements(program: &Program, out: &mut Vec<Program>) {
    let mut lengths = Vec::new();
    each_block(&mut program.clone(), &mut |block| lengths.push(block.len()));
    let mut sizes: Vec<usize> = vec![16, 8, 4, 2, 1];
    sizes.retain(|size| lengths.iter().any(|length| length >= size));
    for size in sizes {
        for (target, length) in lengths.iter().enumerate() {
            for start in (0..*length).step_by(size).filter(|_| *length >= size) {
                out.push(with_block(program, target, |block| {
                    let end = start.saturating_add(size).min(block.len());
                    drop(block.drain(start..end));
                }));
            }
        }
    }
    for (target, length) in lengths.iter().enumerate() {
        for at in 0..*length {
            let mut inner = Vec::new();
            let mut nested = false;
            let variant = with_block(program, target, |block| {
                let mut statement = block.remove(at);
                inner_blocks(&mut statement, &mut |body| {
                    nested = true;
                    inner.append(body);
                });
                drop(block.splice(at..at, std::mem::take(&mut inner)));
            });
            if nested {
                out.push(variant);
            }
            let mut had = false;
            let variant = with_block(program, target, |block| {
                had = match block.get_mut(at) {
                    Some(Stmt::Hold(held, _)) => held.written.take().is_some(),
                    Some(Stmt::Look(looked, _)) => looked.written.take().is_some(),
                    _ => false,
                };
            });
            if had {
                out.push(variant);
            }
        }
    }
}

/// `program` with `change` applied to its block number `target`.
fn with_block(program: &Program, target: usize, change: impl FnOnce(&mut Vec<Stmt>)) -> Program {
    let mut variant = program.clone();
    let mut change = Some(change);
    let mut index = 0_usize;
    each_block(&mut variant, &mut |block| {
        if index == target
            && let Some(change) = change.take()
        {
            change(block);
        }
        index = index.saturating_add(1);
    });
    variant
}

/// Visits every block, outer before inner.
fn each_block(program: &mut Program, visit: &mut dyn FnMut(&mut Vec<Stmt>)) {
    /// Visits `block` and the blocks inside it.
    fn within(block: &mut Vec<Stmt>, visit: &mut dyn FnMut(&mut Vec<Stmt>)) {
        visit(block);
        for statement in block {
            inner_blocks(statement, &mut |inner| within(inner, visit));
        }
    }
    within(&mut program.body, visit);
    for helper in &mut program.helpers {
        within(&mut helper.body, visit);
    }
}

/// Visits the blocks directly inside a statement.
fn inner_blocks(statement: &mut Stmt, visit: &mut dyn FnMut(&mut Vec<Stmt>)) {
    match statement {
        Stmt::If(_, then, other) | Stmt::Narrow(_, _, _, then, other) => {
            visit(then);
            visit(other);
        }
        Stmt::Try(body, handler, last) => {
            visit(body);
            visit(handler);
            if let Some(last) = last {
                visit(last);
            }
        }
        Stmt::IfPresent(_, body)
        | Stmt::Loop(_, _, body)
        | Stmt::Closure(_, body, _)
        | Stmt::Hold(_, body)
        | Stmt::Last(_, body)
        | Stmt::Look(_, body) => {
            visit(body);
        }
        _ => {}
    }
}

/// An expression, to be replaced by a simpler one.
enum Slot<'tree> {
    /// `number`.
    Num(&'tree mut Num),
    /// `boolean`.
    Cond(&'tree mut Cond),
    /// `string`.
    Text(&'tree mut Text),
    /// `number[]`.
    List(&'tree mut List),
    /// `Item`.
    Item(&'tree mut Item),
    /// `number | undefined`.
    Maybe(&'tree mut Maybe),
    /// A list of strings, items or unions.
    Many(&'tree mut Many),
}

impl Slot<'_> {
    /// Replaces the expression by its simpler form number `choice`; `false`
    /// when it has no such form.
    fn simplify(self, choice: usize) -> bool {
        /// Puts the form number `choice` in `slot`.
        fn put<T>(slot: &mut T, mut forms: Vec<T>, choice: usize) -> bool {
            let found = choice < forms.len();
            if found {
                *slot = forms.swap_remove(choice);
            }
            found
        }
        match self {
            Self::Num(slot) => {
                let forms = simpler_num(slot);
                put(slot, forms, choice)
            }
            Self::Cond(slot) => {
                let forms = match slot {
                    Cond::Not(inner) => vec![(**inner).clone()],
                    Cond::Both(_, left, right) => vec![(**left).clone(), (**right).clone()],
                    Cond::Compare(0, Num::Const(0), Num::Const(1)) => Vec::new(),
                    _ => vec![Cond::Compare(0, Num::Const(0), Num::Const(1))],
                };
                put(slot, forms, choice)
            }
            Self::Text(slot) => {
                let forms = match slot {
                    Text::Const(0) => Vec::new(),
                    Text::Append(inner, _) | Text::Template(inner, _) | Text::Slice(inner, ..) => {
                        vec![Text::Const(0), (**inner).clone()]
                    }
                    Text::Choose(_, then, other) => vec![(**then).clone(), (**other).clone()],
                    Text::Const(_) | Text::Var(_) => vec![Text::Const(0)],
                };
                put(slot, forms, choice)
            }
            Self::List(slot) => {
                let forms = match slot {
                    List::Literal(items) if items.is_empty() => Vec::new(),
                    List::Literal(items) => {
                        let mut shorter = items.clone();
                        shorter.pop();
                        vec![List::Literal(Vec::new()), List::Literal(shorter)]
                    }
                    _ => vec![List::Literal(Vec::new()), List::Var(0)],
                };
                put(slot, forms, choice)
            }
            Self::Item(slot) => {
                let forms = match slot {
                    Item::Literal(..) => Vec::new(),
                    _ => vec![Item::Literal(
                        Num::Const(0),
                        Text::Const(0),
                        List::Literal(Vec::new()),
                    )],
                };
                put(slot, forms, choice)
            }
            Self::Many(slot) => {
                let forms = match slot {
                    Many::Literal(kind, items) if !items.is_empty() => {
                        let mut shorter = items.clone();
                        shorter.pop();
                        vec![Many::Literal(*kind, shorter)]
                    }
                    Many::Copy(list) => vec![Many::Var(*list)],
                    Many::Literal(..) | Many::Var(_) => Vec::new(),
                };
                put(slot, forms, choice)
            }
            Self::Maybe(slot) => {
                let forms = match slot {
                    Maybe::Absent => Vec::new(),
                    Maybe::Of(_) => vec![Maybe::Absent],
                    _ => vec![Maybe::Absent, Maybe::Of(Box::new(Num::Const(0)))],
                };
                put(slot, forms, choice)
            }
        }
    }
}

/// The simpler forms of a `number` expression.
fn simpler_num(number: &Num) -> Vec<Num> {
    let zero = Num::Const(0);
    match number {
        Num::Const(0) => Vec::new(),
        Num::Const(1) => vec![zero],
        Num::Const(_) => vec![zero, Num::Const(1)],
        Num::Binary(_, left, right) => vec![zero, (**left).clone(), (**right).clone()],
        Num::Unary(_, inner) => vec![zero, (**inner).clone()],
        Num::Choose(_, then, other) => vec![zero, (**then).clone(), (**other).clone()],
        Num::Call(_, inner) | Num::Helper(_, inner, _) | Num::Or(_, inner) => {
            vec![zero, (**inner).clone()]
        }
        Num::Element(list, index, _) if !matches!(index, Index::Small(0)) => {
            vec![zero, Num::Element(*list, Index::Small(0), 0)]
        }
        _ => vec![zero],
    }
}

/// Variants with one expression simpler.
fn simplify_expressions(program: &Program, out: &mut Vec<Program>) {
    let mut count = 0_usize;
    each_expression(&mut program.clone(), &mut |_| {
        count = count.saturating_add(1);
        true
    });
    for target in 0..count {
        for choice in 0.. {
            let mut variant = program.clone();
            let mut index = 0_usize;
            let mut simplified = false;
            each_expression(&mut variant, &mut |slot| {
                let found = index == target;
                index = index.saturating_add(1);
                if found {
                    simplified = slot.simplify(choice);
                }
                // What replaced it is not this program's expression.
                !found
            });
            if !simplified {
                break;
            }
            out.push(variant);
        }
    }
}

/// What a visitor does with an expression; `true` to go inside it.
type Visit<'visit> = &'visit mut dyn FnMut(Slot<'_>) -> bool;

/// Visits every expression, outer before inner.
fn each_expression(program: &mut Program, visit: Visit<'_>) {
    for helper in &mut program.helpers {
        in_num(&mut helper.result, visit);
    }
    each_block(program, &mut |block| {
        for statement in block {
            in_statement(statement, visit);
        }
    });
}

/// Visits the expressions of a statement, not those of its blocks.
fn in_statement(statement: &mut Stmt, visit: Visit<'_>) {
    match statement {
        Stmt::Log(value) | Stmt::Let(_, value) | Stmt::Assign(_, value) => in_value(value, visit),
        Stmt::Push(_, _, number)
        | Stmt::SetElement(_, _, number)
        | Stmt::Count(_, _, number)
        | Stmt::Group(_, _, _, number)
        | Stmt::Return(number)
        | Stmt::Closure(_, _, number)
        | Stmt::Give(_, number)
        | Stmt::Run(_, number) => in_num(number, visit),
        Stmt::SetField(_, field) => match field {
            Field::Number(number) => in_num(number, visit),
            Field::Text(text) => in_text(text, visit),
            Field::List(list) => in_list(list, visit),
            Field::Optional(maybe) => in_maybe(maybe, visit),
        },
        Stmt::If(test, ..) | Stmt::Loop(_, Head::While(test, _) | Head::Do(test, _), _) => {
            in_cond(test, visit);
        }
        Stmt::Throw(text) => in_text(text, visit),
        Stmt::Hold(held, _) => {
            if let Some((_, test)) = &mut held.written {
                in_cond(test, visit);
            }
        }
        Stmt::Look(looked, _) => {
            for value in &mut looked.values {
                in_one(value, visit);
            }
            if let Some((_, _, test)) = &mut looked.written {
                in_cond(test, visit);
            }
        }
        Stmt::SetOne(_, _, one) | Stmt::AddOne(_, one) => in_one(one, visit),
        Stmt::Last(walked, _) => in_one(&mut walked.new, visit),
        Stmt::Step(..)
        | Stmt::Reverse(_)
        | Stmt::Cut(..)
        | Stmt::Narrow(..)
        | Stmt::IfPresent(..)
        | Stmt::Loop(..)
        | Stmt::Break(_)
        | Stmt::Continue(_)
        | Stmt::Try(..) => {}
    }
}

/// Visits a value and what it holds.
fn in_value(value: &mut Value, visit: Visit<'_>) {
    match value {
        Value::Num(number) => in_num(number, visit),
        Value::Cond(cond) => in_cond(cond, visit),
        Value::Text(text) => in_text(text, visit),
        Value::List(list) => in_list(list, visit),
        Value::Item(item) => in_item(item, visit),
        Value::Maybe(maybe) => in_maybe(maybe, visit),
        Value::Shape(shape) => in_shape(shape, visit),
        Value::Many(many) => {
            if visit(Slot::Many(many))
                && let Many::Literal(_, items) = many
            {
                for one in items {
                    in_one(one, visit);
                }
            }
        }
        Value::Field(_) | Value::Counts | Value::Groups => {}
    }
}

/// Visits an `Item` expression and what it holds.
fn in_item(item: &mut Item, visit: Visit<'_>) {
    if !visit(Slot::Item(item)) {
        return;
    }
    match item {
        Item::Literal(number, text, list) => {
            in_num(number, visit);
            in_text(text, visit);
            in_list(list, visit);
        }
        Item::Spread(_, number) => in_num(number, visit),
        Item::Var(_) => {}
    }
}

/// Visits what a union's record holds.
fn in_shape(shape: &mut Shape, visit: Visit<'_>) {
    match shape {
        Shape::Var(_) => {}
        Shape::Literal(_, fields) => {
            in_num(&mut fields.number, visit);
            in_text(&mut fields.text, visit);
            in_list(&mut fields.list, visit);
            in_maybe(&mut fields.maybe, visit);
        }
        Shape::Choose(test, then, other) => {
            in_cond(test, visit);
            in_shape(then, visit);
            in_shape(other, visit);
        }
    }
}

/// Visits an element at each of its types.
fn in_one(one: &mut One, visit: Visit<'_>) {
    in_text(&mut one.text, visit);
    in_item(&mut one.item, visit);
    in_shape(&mut one.shape, visit);
}

/// Visits a `number` expression and what it holds.
fn in_num(number: &mut Num, visit: Visit<'_>) {
    if !visit(Slot::Num(number)) {
        return;
    }
    match number {
        Num::Binary(_, left, right) => {
            in_num(left, visit);
            in_num(right, visit);
        }
        Num::Unary(_, inner) | Num::Call(_, inner) => in_num(inner, visit),
        Num::Choose(test, then, other) => {
            in_cond(test, visit);
            in_num(then, visit);
            in_num(other, visit);
        }
        Num::Helper(_, argument, list) => {
            in_num(argument, visit);
            in_list(list, visit);
        }
        Num::TextLength(text) => in_text(text, visit),
        Num::Or(maybe, fallback) => {
            in_maybe(maybe, visit);
            in_num(fallback, visit);
        }
        Num::Const(_) | Num::Var(_) | Num::Length(_) | Num::Element(..) | Num::Count(..) => {}
    }
}

/// Visits a `boolean` expression and what it holds.
fn in_cond(cond: &mut Cond, visit: Visit<'_>) {
    if !visit(Slot::Cond(cond)) {
        return;
    }
    match cond {
        Cond::Compare(_, left, right) => {
            in_num(left, visit);
            in_num(right, visit);
        }
        Cond::Not(inner) => in_cond(inner, visit),
        Cond::Both(_, left, right) => {
            in_cond(left, visit);
            in_cond(right, visit);
        }
        Cond::SameText(left, right) => {
            in_text(left, visit);
            in_text(right, visit);
        }
        Cond::Present(maybe) => in_maybe(maybe, visit),
        Cond::Var(_) | Cond::HasKey(..) => {}
    }
}

/// Visits a `string` expression and what it holds.
fn in_text(text: &mut Text, visit: Visit<'_>) {
    if !visit(Slot::Text(text)) {
        return;
    }
    match text {
        Text::Append(inner, _) | Text::Slice(inner, ..) => in_text(inner, visit),
        Text::Template(inner, number) => {
            in_text(inner, visit);
            in_num(number, visit);
        }
        Text::Choose(test, then, other) => {
            in_cond(test, visit);
            in_text(then, visit);
            in_text(other, visit);
        }
        Text::Const(_) | Text::Var(_) => {}
    }
}

/// Visits a `number[]` expression and what it holds.
fn in_list(list: &mut List, visit: Visit<'_>) {
    if !visit(Slot::List(list)) {
        return;
    }
    match list {
        List::Literal(items) => {
            for item in items {
                in_num(item, visit);
            }
        }
        List::Extend(_, number) | List::Map(_, _, number) | List::Filter(_, _, number) => {
            in_num(number, visit);
        }
        List::Var(_) | List::Slice(..) | List::Group(..) => {}
    }
}

/// Visits a `number | undefined` expression and what it holds.
fn in_maybe(maybe: &mut Maybe, visit: Visit<'_>) {
    if !visit(Slot::Maybe(maybe)) {
        return;
    }
    match maybe {
        Maybe::Of(number) | Maybe::Find(_, number) => in_num(number, visit),
        Maybe::Absent | Maybe::Var(_) | Maybe::Take(..) => {}
    }
}
