(function () {
  function shadow(list) {
    list.join = function () {
      return 5;
    };
  }
  const passed = [1, 2];
  shadow(passed);
  const joined = passed.join("-");
  const day = new Date(0);
  day.getTime = function () {
    return "late";
  };
  const time = day.getTime();
  const list = ["a"];
  const k = "jo" + "in";
  list[k] = function () {
    return 7;
  };
  const text = list.join();
  const seen = new Set();
  const same = seen.add(1);
  same.has = function () {
    return "yes";
  };
  const has = seen.has(1);
  const each = [1];
  each.forEach(function (value, at, all) {
    all.indexOf = function () {
      return "i";
    };
  });
  const found = each.indexOf(1);
  const kinds = [1];
  kinds.constructor = function () {
    return { join() { return 3; } };
  };
  const sliced = kinds.slice(0).join();
  const lengthy = [1, 2];
  lengthy.push(lengthy);
  const size = lengthy.length;
  console.log(typeof joined, typeof time, typeof text, typeof has, typeof found, typeof sliced, typeof size);
})();
