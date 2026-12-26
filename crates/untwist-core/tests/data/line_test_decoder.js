var D = function (n) {
  if (D.done === undefined) {
    const X = function (v) {
      before();
      this.a = v;
      this.b = [1, 0, 0];
      this.c = function () {return "newState";};
      this.d = "\\w+ *\\(\\) *{\\w+ *";
      this.e = "['|\"].+['|\"];? *}";
    };
    X.prototype.m = function () {
      const r = new RegExp(this.d + this.e);
      const s = r.test(this.c.toString()) ? --this.b[1] : --this.b[0];
      return this.n(s);
    };
    X.prototype.n = function (v) {
      if (!Boolean(~v)) {
        return v;
      }
      return this.o(this.a);
    };
    X.prototype.o = function (v) {
      for (let i = 0, l = this.b[k("0x1")]; i < l; i++) {
        this.b.push(Math.round(Math.random()));
        l = this.b[k("0x1")];
      }
      return v(this.b[0]);
    };
    if (("" + function () {return 0;}).indexOf("\n") === -1) {
      new X(D).m();
    }
    D.done = true;
  }
  return n;
};
