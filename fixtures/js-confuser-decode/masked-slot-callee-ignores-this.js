function compose(...r){ r.length = 2; return function(x){ return r[1](r[0](x)) } }
const dbl = (x) => x * 2; function inc(x){ return x + 1 }
console.log(compose(dbl, inc)(20));
