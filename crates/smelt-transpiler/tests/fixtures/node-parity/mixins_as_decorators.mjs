"use strict";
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
var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
function timed(Base, _context) {
    class Mixed extends Base {
        createdAt = 5;
        age() { return 10 - this.createdAt; }
        label() { return this.name + "!"; }
        toString() { return "Timed(" + super.toString() + ")"; }
    }
    return Mixed;
}
let User = (() => {
    let _classDecorators = [timed];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var User = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            User = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        name;
        constructor(name) {
            this.name = name;
        }
        toString() { return "User " + this.name; }
        static create(name) { return new User(name); }
    };
    return User = _classThis;
})();
const user = User.create("ann");
console.log(String(user), user.age(), user instanceof User, user.constructor === User);
const list = [new User("b"), new User("c")];
console.log(list.map((one) => one.name).join(), JSON.stringify(list));
function once(Base, _context) {
    let instance;
    return class extends Base {
        constructor(...args) { super(...args); if (!instance)
            instance = this; return instance; }
    };
}
let Config = (() => {
    let _classDecorators = [once];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Config = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Config = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        values = [];
    };
    return Config = _classThis;
})();
new Config().values.push("a");
console.log(new Config().values.length, new Config() === new Config());
const log = [];
function sub(value, context) { log.push("dec " + context.name); return class extends value {
    extra = 1;
}; }
function plain(value, _context) { log.push("plain " + value.name); }
function frozen(value, _context) { Object.freeze(value); return value; }
let X = (() => {
    let _classDecorators = [sub];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var X = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            X = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        own = 2;
        me() { return "me"; }
    };
    return X = _classThis;
})();
let Y = (() => {
    let _classDecorators = [plain, frozen];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Y = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Y = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        y = 1;
    };
    return Y = _classThis;
})();
console.log(new X().extra, new X().own, new X().me(), new Y().y, log.join());
