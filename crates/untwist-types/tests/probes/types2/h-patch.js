(function () {
  Array.prototype.join = function () {
    return 9;
  };
  Object.defineProperty(Object.prototype, "0", {
    set(value) {
      this.indexOf = function () {
        return "set";
      };
    },
    configurable: true,
  });
  const words = [];
  words.push(1);
  const joined = words.join("-");
  const at = words.indexOf(1);
  console.log(typeof joined, typeof at);
})();
