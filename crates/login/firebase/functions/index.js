// The login service: a client asks here to join the world, and is answered
// with what the world's server says.

const { initializeApp } = require("firebase-admin/app");
const { getDatabase } = require("firebase-admin/database");
const { onRequest } = require("firebase-functions/v2/https");

const { join } = require("./join");

initializeApp();

/// The one world's part of the database, by the secret it is known by.
let world;
async function theWorld() {
  const database = getDatabase();
  if (!world) {
    const known = (await database.ref("known").get()).val();
    const secret = known && Object.keys(known)[0];
    world = secret && database.ref(`worlds/${secret}`);
  }
  return world;
}

// Whether anyone may call it is the door's, `login::door`, which says so on
// the service: an `invoker` here would set it again with every deploy.
// Two instances at most bound what a flood of asks can cost
exports.join = onRequest({ region: "europe-west1", memory: "256MiB", maxInstances: 2, concurrency: 80, timeoutSeconds: 20 }, async (request, response) => {
  if (request.method !== "POST") return void response.status(405).json({ refused: "malformed" });
  const at = await theWorld();
  const [status, answer] = at ? await join(at, request.body) : [503, { refused: "down" }];
  response.status(status).json(answer);
});
