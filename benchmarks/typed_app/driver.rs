use super::{Inputs, JsString, harness, prepare, run_stage, show_stage};

/// `prepare` is fallible only where a stage it runs is.
trait Prepared {
    fn done(self) -> Inputs;
}

impl Prepared for Inputs {
    fn done(self) -> Inputs {
        self
    }
}

impl<E: std::fmt::Debug> Prepared for Result<Inputs, E> {
    fn done(self) -> Inputs {
        self.unwrap()
    }
}

pub(super) fn run() {
    let mut args = std::env::args().skip(1);
    let name = args.next().expect("usage: typed_app <half>/<stage> [show]");
    let stage = JsString::from(name.split_once('/').unwrap().1);
    let input = prepare().done();
    if args.next().is_some() {
        println!("{}", show_stage(stage, input).unwrap());
        return;
    }
    let m = harness::measure(
        || run_stage(stage.clone(), input.clone()).unwrap(),
        |_| 0,
    );
    println!(
        r#"{{"cpu_ns_per_op":{},"ns_per_op_median":{},"iterations":{},"samples":{}}}"#,
        m.cpu_ns_per_op.unwrap(),
        m.ns_per_op_median,
        m.iterations,
        m.samples
    );
}
