// Start a real Corrosion binary against the synthetic library, provider and identity provider.
const fs = require("node:fs");
const net = require("node:net");
const path = require("node:path");
const { spawn } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const fixtures = require("./fixtures.cjs");

const ROOT = path.resolve(__dirname, "../../..");

async function freePort() {
  const l = net.createServer();
  await new Promise((r) => l.listen(0, "127.0.0.1", r));
  const port = l.address().port;
  await new Promise((r) => l.close(r));
  return port;
}

async function start(browser, folder, artCache) {
  const binary = path.join(ROOT, "target/debug/corrosion");
  if (!fs.existsSync(binary)) throw Error("Build first: cargo build --locked (missing " + binary + ")");
  const port = await freePort();
  const origin = "http://localhost:" + port;
  const lib = await fixtures.library(browser, folder, artCache);
  const tuner = await fixtures.provider();
  const idp = await fixtures.identityProvider();
  const api_key = randomUUID() + randomUUID();
  fs.writeFileSync(
    path.join(folder, "config"),
    JSON.stringify({
      api_key,
      origin,
      listen: "127.0.0.1:" + port,
      state: path.join(folder, "state"),
      movies: [lib.movies],
      shows: [lib.shows],
      tuner: { playlists: tuner.playlists, guides: tuner.guides, slots: 2 },
      oidc: { issuer: idp.issuer, client_id: idp.client_id, subjects: { member: "admin" } },
    }),
    { mode: 0o600 },
  );
  const app = spawn(binary, [path.join(folder, "config")], { cwd: ROOT });
  let logs = "";
  app.stderr.on("data", (b) => (logs += b));
  for (let i = 0; i < 200; i++) {
    if (app.exitCode !== null) throw Error("server exited: " + logs.slice(-500));
    if (await fetch(origin + "/health").then((r) => r.ok).catch(() => false)) break;
    await new Promise((r) => setTimeout(r, 50));
  }
  // The guide loads in the background; wait until the provider has been read.
  return {
    origin,
    api_key,
    issuer: idp.issuer,
    provider: tuner.base,
    lib,
    logs: () => logs,
    close() {
      app.kill();
      tuner.close();
      idp.close();
    },
  };
}
module.exports = { start };
