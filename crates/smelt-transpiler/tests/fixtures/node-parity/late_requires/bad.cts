import log = require("./log.cts");
log("bad runs");
if (Math.abs(-1) === 1) throw new RangeError("bad module");
export = { x: 1 };
