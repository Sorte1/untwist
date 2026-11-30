<script module>
  let calls = 0;
  export function snapshot(value) { calls += 1; return Object.keys(value).length + calls; }
</script>
<script>
  let form = $state({ a: 1, b: 2 });
  let saved = $state(0);
  function save() { saved = snapshot(form); }
</script>
<button onclick={save}>{saved}</button>
