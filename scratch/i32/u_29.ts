import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { z: int32; constructor(z: int32) { this.z = z; } }
class D extends C { constructor() { super(1.5); } }
