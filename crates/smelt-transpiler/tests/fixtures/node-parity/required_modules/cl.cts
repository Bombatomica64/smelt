import log = require("./log.cts");
log.push("cl");
class Box { constructor(public n: number) {} twice(): number { return this.n * 2; } }
namespace Box { export interface Opts { k: string } }
export = Box;
