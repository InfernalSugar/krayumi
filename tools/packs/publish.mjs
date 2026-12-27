#!/usr/bin/env node
// Publishes Krayumi's own content packs (S17-T04: palettes, gamut masks, paper textures,
// screentones, image hoses, poses, templates, fonts, guides, starter projects) to krayumi.com,
// where subscribers' apps get them. Each pack is a folder as crates/packs/FORMAT.md describes,
// with "tier": "subscription" (and "month": "YYYY-MM" for a monthly pack, S17-T19, which
// subscribers keep). Content packs are made in the private repo, never in this one.
//
//   KRAYUMI_SITE=https://krayumi.com OFFICIAL_PACKS_TOKEN=... node tools/packs/publish.mjs <pack folder>…
//   ... publish.mjs --position 3 <pack folder>     its place in the list (default: 0)
//   ... publish.mjs --remove <pack id>             take a pack down
//   ... publish.mjs --dry <pack folder>…           check what would go, send nothing
//
// The packs page on krayumi.com shows anyone what's in each pack; for papers, hoses and poses it
// shows small pictures, which go with the pack when they're there: thumbs/<pack id>/<n>.png
// (one per item, in order) beside the packs folder (`--thumbs <dir>` for another place), and
// each pack's cover: covers/<pack id>.jpg (or .png) beside it (`--covers <dir>`).
//
// The site checks the pack, stores its files privately and signs it.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { basename, dirname, join, relative, resolve } from "node:path";

const args = process.argv.slice(2);
const flag = (k) => {
  const i = args.indexOf(k);
  if (i < 0) return undefined;
  const v = args[i + 1];
  args.splice(i, 2);
  return v;
};
const dry = args.includes("--dry");
if (dry) args.splice(args.indexOf("--dry"), 1);
const remove = flag("--remove");
const position = Number(flag("--position") ?? 0);
const thumbsDir = flag("--thumbs");
const coversDir = flag("--covers");
const site = (process.env.KRAYUMI_SITE ?? "https://krayumi.com").replace(/\/+$/, "");
const token = process.env.OFFICIAL_PACKS_TOKEN ?? "";
if (!dry && !token) {
  console.error("Set OFFICIAL_PACKS_TOKEN (the site has the same one).");
  process.exit(1);
}

async function send(method, path, body) {
  const res = await fetch(site + path, {
    method,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  const text = await res.text();
  if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${text.slice(0, 300)}`);
  return JSON.parse(text);
}

if (remove) {
  const r = await send("DELETE", `/api/content-packs/${encodeURIComponent(remove)}`, {});
  console.log(r.ok ? `${remove}: taken down` : `${remove}: wasn't published`);
  process.exit(0);
}

/** Every file in a pack's folder (path inside it → bytes). */
function filesOf(dir) {
  const out = new Map();
  const walk = (d) => {
    for (const name of readdirSync(d)) {
      if (name.startsWith(".")) continue;
      const full = join(d, name);
      if (statSync(full).isDirectory()) walk(full);
      else out.set(relative(dir, full).split("\\").join("/"), readFileSync(full));
    }
  };
  walk(dir);
  return out;
}

if (!args.length) {
  console.error("Name one or more pack folders.");
  process.exit(1);
}
for (const dir of args) {
  const files = filesOf(dir);
  const pack = JSON.parse(files.get("pack.json")?.toString() ?? "null");
  if (!pack) throw new Error(`${dir}: no pack.json`);
  if (pack.id !== basename(dir)) throw new Error(`${dir}: the folder must be named ${pack.id}`);
  if (pack.tier !== "subscription") throw new Error(`${dir}: "tier" must be "subscription"`);
  const bytes = [...files.values()].reduce((n, b) => n + b.length, 0);
  const what = `${pack.id} (${pack.kind}${pack.month ? `, ${pack.month}` : ""}): ${pack.items?.length ?? 0} items, ${files.size} files, ${(bytes / 1e6).toFixed(2)} MB`;
  if (dry) {
    console.log(`${what} (not sent)`);
    continue;
  }
  // the page's small pictures, one per item, when they're there
  const tdir = join(thumbsDir ?? join(dirname(resolve(dir)), "..", "thumbs"), pack.id);
  const thumbs = [];
  for (let n = 0; existsSync(join(tdir, `${n}.png`)); n++)
    thumbs.push(readFileSync(join(tdir, `${n}.png`)).toString("base64"));
  const cover = coverOf(coversDir ?? join(dirname(resolve(dir)), "..", "covers"), pack.id);
  const done = await send("POST", "/api/content-packs", {
    position,
    files: Object.fromEntries([...files].map(([k, v]) => [k, v.toString("base64")])),
    thumbs,
    ...(cover ? { cover } : {}),
  });
  console.log(`${done.id} ${done.version}: ${what}`);
}

/** A pack's cover (base64), when there's one: <dir>/<id>.jpg or .png. */
function coverOf(dir, id) {
  for (const ext of ["jpg", "png"]) {
    const f = join(dir, `${id}.${ext}`);
    if (existsSync(f)) return readFileSync(f).toString("base64");
  }
  return undefined;
}
