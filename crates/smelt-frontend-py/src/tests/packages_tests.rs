//! Package-namespace, class-member and unsupported-library diagnostic tests.
use super::*;

#[test]
fn httpx_like_status_code_classmethod_lowers_through_package_namespace() -> TestResult {
    let mut ctx = HirCtx::new();
    lower_path_module(
        py!(r#"
from enum import IntEnum

class codes(IntEnum):
    OK = 200, "OK"
    NOT_FOUND = 404, "Not Found"

    @classmethod
    def get_reason_phrase(cls, value: int) -> str:
        return "OK" if value == codes.OK else "Not Found"
"#),
        "src/httpx/_status_codes.py",
        &mut ctx,
    )?;
    lower_path_module(
        py!(r"
from ._status_codes import codes
"),
        "src/httpx/__init__.py",
        &mut ctx,
    )?;
    let module_id = lower_path_module(
        py!(r#"
import httpx

def test_status_code_reason():
    assert httpx.codes.OK == 200
    assert httpx.codes.get_reason_phrase(200) == "OK"
"#),
        "tests/test_status_codes.py",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let test = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Function(function) if function.is_test => Some(function),
            _ => None,
        })
        .ok_or("expected lowered pytest test")?;
    let test_body = body(&ctx, test.body.ok_or("expected test body")?)?;
    ensure(
        test_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Int(200)))),
        "expected httpx.codes.OK to lower as integer literal",
    )?;
    ensure(
        test_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. })),
        "expected httpx.codes.get_reason_phrase(...) call",
    )?;
    Ok(())
}

#[test]
fn class_constructor_call_lowers() -> TestResult {
    let source = py!(r#"
class Dog:
    name: str
    def __init__(self, name: str) -> None:
        self.name = name

d: Dog = Dog("Rex")
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "Dog", "Dog { name: PyStr }")?;
    ensure(has_module_binding(&ctx, "d"), "`d` is a module global")?;
    Ok(())
}

/// A Django model is refused, found by what its base RESOLVES to.
///
/// Old requirement: any base spelled `X.Model` with `models` or `django`
/// anywhere in the chain was refused as `smelt::django-unsupported`, even with
/// no import (the fixture spelled an unbound `models.Model`), and a module's own
/// `models.Model` was refused too. New requirement: the base must resolve to a
/// framework class listed in `package_shims` (`django.db.models.Model`), so
/// the fixture imports it as a Django program does, and the code names the
/// general rule (`smelt::unsupported-framework-base`), not one library. The
/// guarantee holds because name resolution follows the module's bindings: an
/// unbound or locally defined `models` cannot resolve into `django`.
#[test]
fn django_model_rejected() -> TestResult {
    let source = py!(r"
from django.db import models

class MyModel(models.Model):
    name: str
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(
        &error.code,
        &"smelt::unsupported-framework-base",
        "error code",
    )?;
    ensure(
        error.message.contains("django.db.models.Model"),
        "the diagnostic names the resolved definition",
    )?;
    Ok(())
}

/// An aliased import reaches the same framework base: the spelling plays no part.
#[test]
fn aliased_django_model_base_rejected() -> TestResult {
    let source = py!(r"
from django.db.models import Model as Base

class MyModel(Base):
    name: str
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(
        &error.code,
        &"smelt::unsupported-framework-base",
        "error code",
    )?;
    Ok(())
}

/// A module's own `models.Model` is an ordinary base, whatever it is called.
///
/// The old spelling test refused this program as a Django model.
#[test]
fn a_local_models_namespace_is_not_a_framework_base() -> TestResult {
    let source = py!(r"
class models:
    class Model:
        pass

class MyModel(models.Model):
    pass
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    Ok(())
}

// A metaclass resolves through the module's imports; the source imports
// `ABCMeta` because an unbound name is not `abc.ABCMeta`.
#[test]
fn abcmeta_metaclass_lowers_as_abstract_metadata() -> TestResult {
    let source = py!(r"
from abc import ABCMeta

class Meta(metaclass=ABCMeta):
    pass
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Class(class) => Some(class),
            _ => None,
        })
        .ok_or("expected Meta class")?;
    ensure_eq(&class.kind, &smelt_hir::ClassKind::Abstract, "class kind")
}

#[test]
fn package_import_namespace_members_lower() -> TestResult {
    let mut ctx = HirCtx::new();
    lower_path_module(
        py!(r"
def add(a: int, b: int) -> int:
    return a + b
"),
        "src/httpx/__init__.py",
        &mut ctx,
    )?;
    ensure(
        ctx.module_namespaces
            .get("httpx")
            .is_some_and(|members| members.contains_key("add")),
        "expected httpx package namespace to export add",
    )?;
    let module_id = lower_path_module(
        py!(r"
import httpx

result: int = httpx.add(2, 3)
"),
        "tests/test_status_codes.py",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. })),
        "expected package namespace member call",
    )?;
    Ok(())
}

#[test]
fn function_item_references_keep_callable_type() -> TestResult {
    let source = py!(r"
def add(a: int, b: int) -> int:
    return a + b

alias = add
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let module_body = body(&ctx, module.body.ok_or("expected module body")?)?;
    let item_expr = module_body
        .exprs
        .iter()
        .find(|expr| matches!(expr.kind, ExprKind::Item(_, _)))
        .ok_or_else(|| "expected function item expression".to_owned())?;
    ensure(
        matches!(ctx.krate.types.get(item_expr.ty), Some(Type::Function(function)) if function.params.len() == 2),
        "expected bare function reference to carry a function type",
    )?;
    Ok(())
}

#[test]
fn callable_field_call_lowers_as_closure_call() -> TestResult {
    let source = py!(r"
from typing import Callable

class Box:
    callback: Callable[[int], int]

box: Box = Box()
value: int = box.callback(41)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "expected function-typed field call to lower as a closure call",
    )?;
    Ok(())
}

#[test]
fn callable_index_call_lowers_as_closure_call() -> TestResult {
    let source = py!(r#"
from typing import Callable

callbacks: dict[str, Callable[[int], int]] = {}
value: int = callbacks["next"](41)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "expected function-typed index call to lower as a closure call",
    )?;
    Ok(())
}

#[test]
fn constructed_module_constant_exports_class_instance() -> TestResult {
    let source = py!(r"
class NullFile:
    def __enter__(self) -> NullFile:
        return self

NULL_FILE = NullFile()
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    // Python runs a module assignment once, so the binding is a module global
    // initialized once by a synthesized initializer and exported through the
    // module namespace.
    ensure(
        module.items.iter().any(|item_id| {
            matches!(
                item(&ctx, *item_id),
                Ok(Item::MutableGlobal(global)) if symbol(&ctx, global.name) == Ok("NULL_FILE")
                    && matches!(global.init, smelt_hir::MutableGlobalInit::Initializer(_))
            )
        }),
        "expected constructed NULL_FILE module global",
    )?;
    ensure(
        ctx.module_namespaces
            .values()
            .any(|members| members.contains_key("NULL_FILE")),
        "expected constructed constant in module namespace",
    )?;
    Ok(())
}

#[test]
fn rich_package_import_aliases_export_null_file_members() -> TestResult {
    let mut ctx = HirCtx::new();
    lower_path_module(
        py!(r"
class NullFile:
    def __enter__(self) -> NullFile:
        return self
    def __exit__(self, *_args: object) -> None:
        pass

NULL_FILE = NullFile()
"),
        "src/rich/_null_file.py",
        &mut ctx,
    )?;
    lower_path_module(
        py!(r#"
from ._null_file import NULL_FILE, NullFile

__all__ = ["NULL_FILE", "NullFile"]
"#),
        "src/rich/__init__.py",
        &mut ctx,
    )?;
    lower_path_module(
        py!(r"
from rich import NULL_FILE, NullFile

value: NullFile = NULL_FILE
made: NullFile = NullFile()
"),
        "tests/test_rich_imports.py",
        &mut ctx,
    )?;
    let rich = ctx
        .module_namespaces
        .get("rich")
        .ok_or("expected rich package namespace")?;
    ensure(
        rich.contains_key("NULL_FILE") && rich.contains_key("NullFile"),
        "expected rich package to re-export NULL_FILE and NullFile",
    )?;
    Ok(())
}

#[test]
fn rich_null_file_protocol_methods_lower() -> TestResult {
    let source = py!(r#"
class NullFile:
    def write(self, text: str) -> int:
        return 0
    def __enter__(self) -> NullFile:
        return self
    def __exit__(self, *_args: object) -> None:
        pass
    def __iter__(self) -> NullFile:
        return self
    def __next__(self) -> str:
        raise StopIteration
    def __str__(self) -> str:
        return ""

NULL_FILE = NullFile()
text: str = ""
with NULL_FILE as handle:
    text = str(handle)
    count: int = handle.write("ignored")
for line in NULL_FILE:
    text = line
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let module_body = body(&ctx, module.body.ok_or("expected module body")?)?;
    ensure(
        module_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Method { .. })),
        "expected protocol/class method calls",
    )?;
    ensure(
        !module_body
            .stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::For { .. })),
        "expected NullFile direct iteration to lower as an empty loop",
    )?;
    Ok(())
}

#[test]
fn generic_base_class_lowers_as_base_metadata() -> TestResult {
    let source = py!(r"
class NullFile(IO[str]):
    def write(self, text: str) -> int:
        return 0
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Class(class) => Some(class),
            _ => None,
        })
        .ok_or("expected class item")?;
    let base = class.base.ok_or("expected base class metadata")?;
    ensure_eq(&symbol(&ctx, base)?, &"IO", "base class")?;
    Ok(())
}

/// Several bases that are not classes of the module are refused, naming the
/// first one. (Before multiple inheritance was supported, every class with
/// two bases was refused with this code; the requirement kept is that a base
/// Smelt cannot lay out is refused, not miscompiled.)
#[test]
fn multiple_inheritance_from_unknown_bases_rejected() -> TestResult {
    let source = py!(r"
class C(A, B):
    pass
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(&error.code, &"smelt::no-multiple-inheritance", "error code")?;
    ensure(
        error.message.contains("'A' is not"),
        format!("message names the base: {}", error.message),
    )?;
    Ok(())
}

/// Bases whose orders conflict have no C3 linearization (`CPython` raises
/// `TypeError` when the class statement runs): refused.
#[test]
fn multiple_inheritance_without_consistent_mro_rejected() -> TestResult {
    let source = py!(r"
class A:
    pass
class B:
    pass
class X(A, B):
    pass
class Y(B, A):
    pass
class Z(X, Y):
    pass
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(&error.code, &"smelt::no-multiple-inheritance", "error code")?;
    ensure(
        error.message.contains("consistent method resolution order"),
        format!("message names the MRO conflict: {}", error.message),
    )?;
    Ok(())
}

/// A class with several program bases keeps its first base in `base` and the
/// others in `extra_bases`, in declaration order.
#[test]
fn multiple_inheritance_records_every_base() -> TestResult {
    let source = py!(r"
class A:
    def a(self) -> int:
        return 1
class M:
    def m(self) -> int:
        return 2
class C(A, M):
    pass
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let class = class_named(&ctx, "C")?;
    ensure_eq(
        &symbol(&ctx, class.base.ok_or("expected a first base")?)?,
        &"A",
        "first base",
    )?;
    let extra = class
        .extra_bases
        .iter()
        .map(|base| symbol(&ctx, *base).map(ToOwned::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    ensure_eq(&extra, &vec!["M".to_owned()], "extra bases")?;
    Ok(())
}

#[test]
fn unknown_decorator_requires_specialization() -> TestResult {
    let source = py!(r"
@some_decorator
class Foo:
    x: int
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(&error.code, &"smelt::specialization-required", "error code")?;
    Ok(())
}

#[test]
fn deferred_native_and_io_apis_have_targeted_diagnostics() -> TestResult {
    let mut ctx = HirCtx::new();
    let numpy_errors = lower_errors(
        py!(r"
import numpy as np

def run() -> int:
    return np.array([1, 2, 3])
"),
        &mut ctx,
    )?;
    let error = first_error(&numpy_errors)?;
    ensure_eq(&error.code, &"smelt::unsupported-py", "error code")?;
    ensure(
        error.message.contains("NumPy is deferred from Phase 6"),
        "expected NumPy decision diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let pandas_errors = lower_errors(
        py!(r"
import pandas as pd

def run() -> int:
    return pd.DataFrame()
"),
        &mut ctx,
    )?;
    let error = first_error(&pandas_errors)?;
    ensure(
        error.message.contains("pandas is out of scope for Phase 6"),
        "expected pandas decision diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let module_id = lower_module(
        py!(r#"
def run() -> str:
    return open("input.txt").read()
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function_id = *module.items.first().ok_or("expected function item")?;
    let Item::Function(function) = item(&ctx, function_id)? else {
        return Err("expected function item".to_owned());
    };
    let function_body = body(&ctx, function.body.ok_or("expected function body")?)?;
    ensure(
        function_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::PyLibraryCall { function: called, .. } if called.row().name == "io.TextIOWrapper.read")),
        "expected Python open().read() to call the library",
    )?;
    Ok(())
}

/// A call that passes an argument of the library Smelt has no mapping for says
/// which one, also where the call is translated before it is lowered.
#[test]
fn a_refused_library_argument_is_named() -> TestResult {
    for (parser, options, named) in [
        (
            "prefix_chars='+'",
            "",
            "`prefix_chars` of `argparse.ArgumentParser`",
        ),
        (
            "exit_on_error=False",
            "",
            "`exit_on_error` of `argparse.ArgumentParser`",
        ),
        (
            "",
            ", deprecated=True",
            "`deprecated` of `argparse.ArgumentParser.add_argument`",
        ),
        (
            "",
            ", action=Given",
            "`action` of `argparse.ArgumentParser.add_argument`",
        ),
    ] {
        let source = format!(
            "import argparse\n\n\nclass Given(argparse.Action):\n    pass\n\n\ndef run() -> None:\n    parser = argparse.ArgumentParser({parser})\n    parser.add_argument('--x'{options})\n"
        );
        let mut ctx = HirCtx::new();
        let errors = lower_errors(&source, &mut ctx)?;
        ensure(
            errors.iter().any(|error| error.message.contains(named)),
            format!("expected {named} in {errors:?}"),
        )?;
    }
    Ok(())
}
