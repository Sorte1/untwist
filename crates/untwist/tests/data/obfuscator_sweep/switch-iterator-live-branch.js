function a() {
  var s = ["a", "b"];
  a = function () {
    return s;
  };
  return a();
}
function b(i, k) {
  i = i - 0;
  var s = a();
  return s[i];
}
function f() {
  const D = "1|0".split("|");
  let V = 0;
  while (true) {
    switch (D[V++]) {
      case "0":
        if (b(0) === "a") {
          console.log(typeof V);
        }
        return;
      case "1":
        console.log(b(1));
        continue;
    }
    break;
  }
}
f();
