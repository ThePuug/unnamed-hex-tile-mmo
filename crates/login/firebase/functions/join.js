// What becomes of one client's ask to join, given the world's part of the
// database (`crates/login/src/service.rs` is the other side of both).

const { randomBytes } = require("node:crypto");

/// The server says it is up every 30 s: three missed, and it is down.
const UP_FOR_MS = 90_000;
/// How long the server has to answer, short of the client's own wait.
const ANSWER_WITHIN_MS = 10_000;

/// Whether an address is one a router on the internet could have: the
/// server sends to it, and is sent to nothing on its own network.
function outside(address) {
  const at = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3}):(\d{1,5})$/.exec(address);
  if (!at) return false;
  const [a, b, c, d, port] = at.slice(1).map(Number);
  if ([a, b, c, d].some((byte) => byte > 255) || port < 1024 || port > 65535) return false;
  const inside = a === 0 || a === 10 || a === 127 || a >= 224
    || (a === 100 && b >= 64 && b < 128)
    || (a === 169 && b === 254)
    || (a === 172 && b >= 16 && b < 32)
    || (a === 192 && b === 168);
  return !inside;
}

/// The ask in a request's body, or null where it is none. Nothing else the
/// body holds goes further.
function read(body) {
  const { provider, name, address, protocol } = body ?? {};
  const word = (value, most) => typeof value === "string" && value.length <= most && /^[a-zA-Z0-9]+$/.test(value);
  if (!word(provider, 16) || !word(name, 128) || typeof address !== "string" || !outside(address) || !Number.isSafeInteger(protocol)) return null;
  return { provider, name, address, protocol };
}

/// The first value to stand at `ref`, or null where none has in time.
function first(ref, within) {
  return new Promise((resolve, reject) => {
    const done = (settle, value) => {
      clearTimeout(timer);
      ref.off("value", heard);
      settle(value);
    };
    const timer = setTimeout(() => done(resolve, null), within);
    const heard = ref.on("value", (at) => { if (at.exists()) done(resolve, at.val()); }, (e) => done(reject, e));
  });
}

/// The status and answer for `body`, from the world at `world` in the
/// database.
async function join(world, body, now = Date.now(), within = ANSWER_WITHIN_MS) {
  const ask = read(body);
  if (!ask) return [400, { refused: "malformed" }];
  const up = (await world.child("up").get()).val();
  if (!up || now - up.at > UP_FOR_MS) return [503, { refused: "down" }];
  if (up.protocol !== ask.protocol) return [409, { refused: "protocol" }];
  const id = randomBytes(16).toString("hex");
  const [asked, answered] = [world.child(`joins/${id}`), world.child(`answers/${id}`)];
  try {
    await asked.set(ask);
    const answer = await first(answered, within);
    return answer ? [200, { token: answer.token }] : [503, { refused: "down" }];
  } finally {
    await Promise.all([asked.remove(), answered.remove()]);
  }
}

module.exports = { join, read };
