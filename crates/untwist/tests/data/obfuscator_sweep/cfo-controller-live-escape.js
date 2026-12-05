const obfw = function () {
  let s = true;
  return function (B, Q) {
    const M = s ? function () {if (Q) {const Z = Q.apply(B, arguments);Q = null;return Z;}} : function () {};
    s = false;
    return M;
  };
}();
const obfS = obfw(this, function () {
  const B = {
    KfQbZ: function (D, Z) {
      return D + Z;
    },
    UmmFl: "Fcbkp"
  };
  const seen = {};
  if (B.UmmFl === "Fcbkp") {
    seen[B] = B.KfQbZ("li", "ve");
  } else {
    seen.dead = B.KfQbZ("de", "ad");
  }
  console.log(Object.keys(seen).join(), Object.values(seen).join());
});
obfS();
console.log("after");
