# The RUSTC_WRAPPER of generated crates; action.yml sets $sccache and $kept.

# rustc's allocator in large pages: a tenth less CPU time, the same output.
export MALLOC_CONF=thp:always,metadata_thp:always

build_dir=${CARGO_BUILD_BUILD_DIR:-}
unset CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR
if [ -n "${SMELT_KEPT_PROGRAMS:-}" ]; then
  if [ -n "${CARGO_PRIMARY_PACKAGE:-}" ] && [[ " $* " == *" --crate-type bin "* && " $* " != *" --crate-name build_script_"* ]]; then
    exec python3 -I "$kept" rustc "$@"
  fi
  # serde includes a file its build script wrote, and the library then holds that
  # file's path, which names the build slot: programs that link it would differ
  # from slot to slot. Every slot gets the same name.
  if [ -n "${OUT_DIR:-}" ] && [ -n "$build_dir" ]; then
    set -- "$@" "--remap-path-prefix=$build_dir=/generated-build"
  fi
fi
exec "$sccache" "$@"
