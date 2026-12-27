#!/usr/bin/env node
// Publishes Krayumi's own brush packs (the private library, S17-T02) to krayumi.com, where
// subscribers' apps get them. Run after build.mjs, with tools/brush-pack/library/private cloned:
//
//   KRAYUMI_SITE=https://krayumi.com OFFICIAL_PACKS_TOKEN=... node tools/brush-pack/library/publish.mjs
//   ... publish.mjs --only watercolour-pro,ink-lab     just these packs
//   ... publish.mjs --remove ink-lab                   take a pack down
//   ... publish.mjs --dry                              build each pack's upload, send nothing
//   ... publish.mjs --only dec-2026 --month 2026-12    a monthly pack (S17-T19): subscribers
//                                                      keep it after their subscription ends
//   ... publish.mjs --thumbs <dir> --covers <dir>      the packs page's pictures: each brush's
//                                                      stroke, <dir>/<pack id>/<n>.png (n: its
//                                                      place in the pack; drawn by brush-look's
//                                                      pack_previews example), and each pack's
//                                                      cover, <dir>/<pack id>.jpg (or .png)
//
// Each pack goes up on its own: its pack.json (format 1: its category, its brushes' manifest
// entries, its pictures) with every brush's .myb and the pictures named after it. Its version
// is the date and time of the build, so an app knows it changed; the site and the apps only
// move the files that did. The site checks, stores privately and signs it.
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "../../..");
const OUT = join(ROOT, "assets/brushes/packs");
const args = process.argv.slice(2);
const opt = (k) => {
  const i = args.indexOf(k);
  return i >= 0 ? args[i + 1] : undefined;
};
const dry = args.includes("--dry");
const thumbsDir = opt("--thumbs");
const coversDir = opt("--covers");
const site = (process.env.KRAYUMI_SITE ?? "https://krayumi.com").replace(
  /\/+$/,
  "",
);
const token = process.env.OFFICIAL_PACKS_TOKEN ?? "";
if (!dry && !token) {
  console.error("Set OFFICIAL_PACKS_TOKEN (the site has the same one).");
  process.exit(1);
}

async function send(method, path, body) {
  const res = await fetch(site + path, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      "content-type": "application/json",
    },
    body: JSON.stringify(body),
  });
  const text = await res.text();
  if (!res.ok)
    throw new Error(`${method} ${path}: ${res.status} ${text.slice(0, 300)}`);
  return JSON.parse(text);
}

const month = opt("--month");
if (month && !/^\d{4}-(0[1-9]|1[0-2])$/.test(month)) {
  console.error("--month: YYYY-MM");
  process.exit(1);
}

const remove = opt("--remove");
if (remove) {
  const r = await send(
    "DELETE",
    `/api/official-packs/${encodeURIComponent(remove)}`,
    {},
  );
  console.log(r.ok ? `${remove}: taken down` : `${remove}: wasn't published`);
  process.exit(0);
}

let manifest, pictures;
try {
  manifest = JSON.parse(readFileSync(join(OUT, "manifest.json"), "utf8"));
  pictures = JSON.parse(readFileSync(join(OUT, "gen/manifest.json"), "utf8"));
} catch {
  console.error(
    `No built packs in ${OUT}: run build.mjs (with private/ cloned) first.`,
  );
  process.exit(1);
}

/** One pack's files (path → bytes), ready to send. */
export function packFiles(pack, version) {
  const brushes = manifest.brushes.filter((b) => b.pack === pack.id);
  const own = pictures.filter((p) => p.id.startsWith(`${pack.id}-`));
  const category = manifest.categories.find((c) => c.id === pack.id) ?? {
    id: pack.id,
    name: pack.name,
  };
  const files = new Map();
  files.set(
    "pack.json",
    Buffer.from(
      JSON.stringify({
        krayumiBrushPack: 1,
        id: pack.id,
        name: pack.name,
        description: pack.description ?? "",
        version,
        ...(month ? { month } : {}),
        category: { id: category.id, name: category.name },
        // (the manifest's entries as they are, less where the build kept the file)
        brushes: brushes.map(({ dir: _dir, ...b }) => b),
        pictures: own.map((p) => ({
          id: p.id,
          kind: p.kind,
          w: p.w,
          h: p.h,
          file: p.file,
        })),
      }),
    ),
  );
  for (const b of brushes)
    files.set(`${b.id}.myb`, readFileSync(join(OUT, `${b.id}.myb`)));
  for (const p of own)
    files.set(p.file, readFileSync(join(OUT, "gen", p.file)));
  return { files, brushes: brushes.length, pictures: own.length };
}

const only = opt("--only")?.split(",");
const now = new Date();
const two = (n) => String(n).padStart(2, "0");
const version = `${now.getUTCFullYear()}.${two(now.getUTCMonth() + 1)}${two(now.getUTCDate())}.${two(now.getUTCHours())}${two(now.getUTCMinutes())}`;
let sent = 0;
for (const [position, pack] of manifest.packs.entries()) {
  if (only && !only.includes(pack.id)) continue;
  const { files, brushes, pictures: pics } = packFiles(pack, version);
  const bytes = [...files.values()].reduce((n, b) => n + b.length, 0);
  if (dry) {
    console.log(
      `${pack.id}: ${brushes} brushes, ${pics} pictures, ${(bytes / 1e6).toFixed(2)} MB (not sent)`,
    );
    continue;
  }
  // the packs page's pictures, when they're there
  const thumbs = [];
  if (thumbsDir)
    for (let n = 0; existsSync(join(thumbsDir, pack.id, `${n}.png`)); n++)
      thumbs.push(
        readFileSync(join(thumbsDir, pack.id, `${n}.png`)).toString("base64"),
      );
  const cover = coversDir
    ? ["jpg", "png"]
        .map((e) => join(coversDir, `${pack.id}.${e}`))
        .find((f) => existsSync(f))
    : undefined;
  const done = await send("POST", "/api/official-packs", {
    position,
    files: Object.fromEntries(
      [...files].map(([k, v]) => [k, v.toString("base64")]),
    ),
    thumbs,
    ...(cover ? { cover: readFileSync(cover).toString("base64") } : {}),
  });
  console.log(
    `${done.id} ${done.version}: ${done.brushes} brushes, ${(done.bytes / 1e6).toFixed(2)} MB`,
  );
  sent++;
}
if (!dry) console.log(`Published ${sent} packs to ${site}.`);
