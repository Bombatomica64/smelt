#!/usr/bin/env python3
"""Patch a generated hono_crud crate for the request-lifetime measurements of
docs/design/region-allocation.md. Measurement only: the patched crate is never committed.

Usage: patch_crate.py <generated-crate-dir> probe|region

probe   installs alloc_probe.rs as the global allocator (it wraps mimalloc), marks the
        request boundary in smelt_http_dispatch, flags frees made inside the cycle
        collector and the side-table sweeps, and answers GET /__probe/reset and
        GET /__probe/report before the app sees them.
region  installs region_alloc.rs (the allocator-level request region prototype) and
        brackets smelt_http_dispatch with its RegionGuard; GET /__probe/report prints
        its chunk statistics.
"""
import pathlib
import shutil
import sys

here = pathlib.Path(__file__).resolve().parent
crate = pathlib.Path(sys.argv[1])
mode = sys.argv[2]
main = crate / "src" / "main.rs"
s = main.read_text()


def replace_once(old: str, new: str) -> None:
    global s
    assert s.count(old) == 1, f"expected exactly one occurrence of: {old[:80]}"
    s = s.replace(old, new)


ALLOC = "static SMELT_GLOBAL_ALLOCATOR: ::mimalloc::MiMalloc = ::mimalloc::MiMalloc;"
HEAD = (
    "async fn smelt_http_dispatch(request: hyper::Request<hyper::body::Incoming>, handler: SmeltHttpHandler)"
    " -> Result<hyper::Response<http_body_util::Full<bytes::Bytes>>, ::std::convert::Infallible> {\n"
)
TAIL = """    match builder.body(http_body_util::Full::new(bytes::Bytes::from(body))) {
        Ok(response) => Ok(response),
        Err(error) => smelt_http_handler_failed(&error),
    }
"""


def respond(text_expr: str) -> str:
    return f"return Ok(hyper::Response::new(http_body_util::Full::new(bytes::Bytes::from({text_expr}))));"


if mode == "probe":
    shutil.copy(here / "alloc_probe.rs", crate / "src" / "alloc_probe.rs")
    replace_once(ALLOC, "static SMELT_GLOBAL_ALLOCATOR: crate::alloc_probe::Probe = crate::alloc_probe::Probe;\nmod alloc_probe;")
    replace_once(HEAD, HEAD + f"""    match request.uri().path() {{
        "/__probe/reset" => {{ crate::alloc_probe::smelt_probe_reset(); {respond('"reset\\n"')} }}
        "/__probe/report" => {{ {respond('crate::alloc_probe::smelt_probe_report() + "\\n"')} }}
        _ => crate::alloc_probe::smelt_probe_begin(),
    }}
""")
    start = s.index(HEAD)
    end = s.index(TAIL, start)
    s = s[:end] + """    let built = match builder.body(http_body_util::Full::new(bytes::Bytes::from(body))) {
        Ok(response) => Ok(response),
        Err(error) => smelt_http_handler_failed(&error),
    };
    crate::alloc_probe::smelt_probe_dispatch_end();
    built
""" + s[end + len(TAIL):]
    replace_once(
        "fn smelt_cc_collect() -> usize {",
        "fn smelt_cc_collect() -> usize { crate::alloc_probe::cc_enter(); let n = smelt_cc_collect_inner(); "
        "crate::alloc_probe::cc_exit(n); n }\nfn smelt_cc_collect_inner() -> usize {",
    )
    for name, params in [
        ("smelt_sweep_address_table", "<V: 'static>(table: &::std::cell::RefCell<SmeltAddressTable<V>>)"),
        ("smelt_sweep_object_prototypes", "(table: &::std::cell::RefCell<SmeltObjectPrototypeTable>)"),
        ("smelt_sweep_array_props", "(table: &::std::cell::RefCell<SmeltArrayPropsTable>)"),
    ]:
        replace_once(
            f"fn {name}{params} {{",
            f"fn {name}{params} {{ crate::alloc_probe::sweep_enter(); {name}_inner(table); crate::alloc_probe::sweep_exit(); }}\n"
            f"fn {name}_inner{params} {{",
        )
elif mode == "region":
    shutil.copy(here / "region_alloc.rs", crate / "src" / "region_alloc.rs")
    replace_once(ALLOC, "static SMELT_GLOBAL_ALLOCATOR: crate::region_alloc::Region = crate::region_alloc::Region;\nmod region_alloc;")
    replace_once(HEAD, HEAD + f"""    if request.uri().path() == "/__probe/report" {{ {respond('crate::region_alloc::region_report() + "\\n"')} }}
    let _region = crate::region_alloc::RegionGuard::enter();
""")
else:
    sys.exit(f"unknown mode {mode}")
main.write_text(s)
print(f"patched {main} ({mode})")
