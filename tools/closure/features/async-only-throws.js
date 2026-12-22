const fail = async () => {
  throw "x";
};
fail().catch((e) => console.log("caught", e));
