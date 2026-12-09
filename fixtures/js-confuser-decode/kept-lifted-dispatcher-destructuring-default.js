let payload;
let cache;
let dispatcher;
let setLength = function (...unused) {};
let {early = (function(){ try { return dispatcher("Kq1mVa", "iaL2LILP9A") } catch (e) { return "early " + (e instanceof TypeError) } })()} = 0;
dispatcher = function (...input) {
  let name;
  let flagArg;
  let returnTypeArg;
  let fnLengths;
  let spare;
  [name, flagArg, returnTypeArg, fnLengths = {}] = input;
  let output = undefined;
  let fns = {
    ["Q4ksOo"]: function () {
      var [who] = payload;
      return "hello, " + who;
    },
    ["Zr8Lw2"]: function () {
      let value;
      [value] = payload;
      return value * 2;
    },
    ["Kq1mVa"]: function () {
      return "none";
    }
  };
  if (flagArg === "iaL2LILP9A") {
    payload = [];
  }
  if (flagArg === "OAuBnppyp7") {
    let createFunction = function (...none) {
      let unused;
      let wrapped = function (...args) {
        payload = args;
        return fns[name].apply(this);
      };
      let fnLength = fnLengths[name];
      if (fnLength) {
        setLength(wrapped, fnLength);
      }
      return wrapped;
    };
    output = cache[name] || (cache[name] = createFunction());
  } else {
    output = fns[name]();
  }
  if (returnTypeArg === "nZbZakSDT4") {
    return { ["zYv92M9ZGh"]: output };
  } else {
    return output;
  }
};
cache = Object["create"](null);
payload = undefined;
let guests = ["ada", "grace"];
for (let i = 0; i < guests.length; i++) {
  console.log((payload = [guests[i]], new dispatcher("Q4ksOo", "GyJnHtzvrm", "nZbZakSDT4")["zYv92M9ZGh"]));
}
let twice = dispatcher("Zr8Lw2", "OAuBnppyp7");
console.log([1, 2, 3].map(twice).join(","), twice.name, twice.length, twice === dispatcher("Zr8Lw2", "OAuBnppyp7", "nZbZakSDT4")["zYv92M9ZGh"]);
console.log(dispatcher("Kq1mVa", "iaL2LILP9A"), early);
