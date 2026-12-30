var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
var __esDecorate = (this && this.__esDecorate) || function (ctor, descriptorIn, decorators, contextIn, initializers, extraInitializers) {
    function accept(f) { if (f !== void 0 && typeof f !== "function") throw new TypeError("Function expected"); return f; }
    var kind = contextIn.kind, key = kind === "getter" ? "get" : kind === "setter" ? "set" : "value";
    var target = !descriptorIn && ctor ? contextIn["static"] ? ctor : ctor.prototype : null;
    var descriptor = descriptorIn || (target ? Object.getOwnPropertyDescriptor(target, contextIn.name) : {});
    var _, done = false;
    for (var i = decorators.length - 1; i >= 0; i--) {
        var context = {};
        for (var p in contextIn) context[p] = p === "access" ? {} : contextIn[p];
        for (var p in contextIn.access) context.access[p] = contextIn.access[p];
        context.addInitializer = function (f) { if (done) throw new TypeError("Cannot add initializers after decoration has completed"); extraInitializers.push(accept(f || null)); };
        var result = (0, decorators[i])(kind === "accessor" ? { get: descriptor.get, set: descriptor.set } : descriptor[key], context);
        if (kind === "accessor") {
            if (result === void 0) continue;
            if (result === null || typeof result !== "object") throw new TypeError("Object expected");
            if (_ = accept(result.get)) descriptor.get = _;
            if (_ = accept(result.set)) descriptor.set = _;
            if (_ = accept(result.init)) initializers.unshift(_);
        }
        else if (_ = accept(result)) {
            if (kind === "field") initializers.unshift(_);
            else descriptor[key] = _;
        }
    }
    if (target) Object.defineProperty(target, contextIn.name, descriptor);
    done = true;
};
// A decorated method runs on the instance its call names: another one, and one of a subclass.
const seen = [];
function logged(value, c) {
    return function (...args) { seen.push(String(c.name)); return value.call(this, ...args); };
}
function bumped(value, _c) {
    return function (by) { this.n += 1; return value.call(this, by); };
}
let Counter = (() => {
    let _instanceExtraInitializers = [];
    let _add_decorators;
    let _sum_decorators;
    let _self_decorators;
    return class Counter {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _add_decorators = [logged];
            _sum_decorators = [bumped];
            _self_decorators = [logged];
            __esDecorate(this, null, _add_decorators, { kind: "method", name: "add", static: false, private: false, access: { has: obj => "add" in obj, get: obj => obj.add }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _sum_decorators, { kind: "method", name: "sum", static: false, private: false, access: { has: obj => "sum" in obj, get: obj => obj.sum }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _self_decorators, { kind: "method", name: "self", static: false, private: false, access: { has: obj => "self" in obj, get: obj => obj.self }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        n = __runInitializers(this, _instanceExtraInitializers);
        constructor(n) {
            this.n = n;
        }
        add(by) { this.n += by; return this.n; }
        sum(by) { this.n += by; return this.n; }
        self() { return this; }
    };
})();
class Double extends Counter {
    factor = 2;
    add(by) { return super.add(by * this.factor); }
}
class Plain extends Counter {
    tag = "p";
}
const c = new Counter(1);
const d = new Counter(100);
const s = new Double(10);
const p = new Plain(5);
console.log(c.add(2), c.n, c.sum(3), c.n);
console.log(c.add.call(d, 5), c.n, d.n, c.sum.call(d, 1), c.n, d.n);
console.log(s.add(3), s.n, s.sum(1), s.n, c.sum.call(p, 1), p.n, p.tag);
console.log(c.self() === c, p.self() === p, c.self.call(d) === d);
console.log(seen.join());
export {};
