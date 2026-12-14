// Public GEN1 reference implementation for browsers and Node 20+.
// Pass data only. The game resolves every template against the active mod.
const limit = 65536;
function validate(sites) {
  const name = x => typeof x === "string" && x.trim() && !/\p{Cc}/u.test(x) && new TextEncoder().encode(x).length <= 128;
  if (!Array.isArray(sites) || !sites.length || sites.length > 64) throw Error("Expected 1–64 sites");
  for (const {building, position, jobs = []} of sites) {
    if (!name(building.template) || !Number.isFinite(building.facing) ||
        !Array.isArray(position) || position.length !== 3 ||
        !position.every(x => Number.isFinite(x) && Math.abs(x) <= 8192)) throw Error("Invalid site");
    if (!Array.isArray(jobs) || jobs.length > 16 || !jobs.every(job =>
        Object.keys(job).length === 1 && (name(job.unit) || name(job.upgrade)))) throw Error("Invalid job");
  }
  return sites;
}

async function transform(bytes, codec) {
  if (bytes.length > limit) throw Error("Blueprint too large");
  const stream = new Blob([bytes]).stream().pipeThrough(codec);
  const reader = stream.getReader();
  const buffer = new Uint8Array(limit);
  let length = 0;
  try {
    while (true) {
      const {done, value} = await reader.read();
      if (done) return buffer.subarray(0, length);
      if (length + value.length > limit) throw Error("Blueprint too large");
      buffer.set(value, length);
      length += value.length;
    }
  } finally {
    await reader.cancel();
  }
}

export async function encodeBlueprint(sites) {
  const bytes = new TextEncoder().encode(JSON.stringify(validate(sites)));
  const compressed = await transform(bytes, new CompressionStream("deflate"));
  let raw = "";
  for (const b of compressed) raw += String.fromCharCode(b);
  const code = "GEN1:" + btoa(raw).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  if (code.length > limit) throw Error("Blueprint too large");
  return code;
}

export async function decodeBlueprint(code) {
  code = code.trim();
  if (code.length > limit || !/^GEN1:[\w-]+$/.test(code)) throw Error("Invalid blueprint");
  const raw = atob(code.slice(5).replaceAll("-", "+").replaceAll("_", "/"));
  const bytes = await transform(Uint8Array.from(raw, c => c.charCodeAt(0)), new DecompressionStream("deflate"));
  return validate(JSON.parse(new TextDecoder("utf-8", {fatal: true}).decode(bytes)));
}
