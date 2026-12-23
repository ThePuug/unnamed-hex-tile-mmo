const assert = require("node:assert/strict");
const test = require("node:test");

const { join, read } = require("./join");

/// As much of a database reference as `join` uses, over one shared map.
function database(held = new Map(), path = "", heard = new Map()) {
  const at = () => ({ exists: () => held.has(path), val: () => held.get(path) ?? null });
  return {
    held,
    child: (name) => database(held, path ? `${path}/${name}` : name, heard),
    get: async () => at(),
    set: async (value) => { held.set(path, value); heard.get(path)?.(at()); held.onSet?.(path, value); },
    remove: async () => { held.delete(path); },
    on: (_, hears) => { heard.set(path, hears); hears(at()); return hears; },
    off: () => { heard.delete(path); },
  };
}

const ASK = { provider: "key", name: "ab12", address: "83.1.2.3:61059", protocol: 8 };
const up = (world, at = 1_000, protocol = 8) => world.child("up").set({ at, protocol });

test("one who asks is given what the server answers, and nothing is left behind", async () => {
  const world = database();
  await up(world);
  world.held.onSet = (path, value) => {
    if (!path.startsWith("joins/")) return;
    assert.deepEqual(value, ASK);
    setImmediate(() => world.child(path.replace("joins/", "answers/")).set({ token: "AQID" }));
  };
  assert.deepEqual(await join(world, { ...ASK, more: "not passed on" }, 2_000), [200, { token: "AQID" }]);
  assert.deepEqual([...world.held.keys()], ["up"]);
});

test("a world that is down, silent or of another protocol lets no one in", async () => {
  const world = database();
  assert.deepEqual(await join(world, ASK, 2_000), [503, { refused: "down" }], "never up");
  await up(world);
  assert.deepEqual(await join(world, ASK, 200_000), [503, { refused: "down" }], "not heard from");
  assert.deepEqual(await join(world, { ...ASK, protocol: 7 }, 2_000), [409, { refused: "protocol" }]);
  assert.deepEqual(await join(world, ASK, 2_000, 5), [503, { refused: "down" }], "no answer");
  assert.deepEqual([...world.held.keys()], ["up"]);
});

test("the server is sent to no address on its own network, nor to a service's port", () => {
  assert.deepEqual(read(ASK), ASK);
  for (const address of ["192.168.1.8:5000", "10.0.0.1:5000", "127.0.0.1:5000", "172.20.0.1:5000", "100.70.0.1:5000", "169.254.1.1:5000", "224.0.0.1:5000", "83.1.2.300:5000", "83.1.2.3:53", "83.1.2.3", "example.com:5000"]) {
    assert.equal(read({ ...ASK, address }), null, address);
  }
  for (const wrong of [undefined, {}, { ...ASK, name: "a/b" }, { ...ASK, name: "" }, { ...ASK, protocol: "8" }]) assert.equal(read(wrong), null);
});
