import { createHmac } from "node:crypto";
import { createIssue } from "./github.mjs";

const MAX_BYTES = 8192;
const HOUR = 3600000;
const DAY = HOUR * 24;
const IP_LIMIT = 3;
const GLOBAL_LIMIT = 40;

function json(data, status, headers = {}) {
  return Response.json(data, { status, headers: { "Cache-Control": "no-store", ...headers } });
}

async function readReport(body) {
  if (!body) return null;
  const reader = body.getReader();
  const bytes = new Uint8Array(MAX_BYTES);
  let length = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (length + value.byteLength > MAX_BYTES) {
        await reader.cancel();
        return null;
      }
      bytes.set(value, length);
      length += value.byteLength;
    }
    return validate(JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, length))));
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

export function validate(value) {
  const keys = ["kind", "title", "description", "version", "os", "public"];
  if (!value || typeof value !== "object" || Array.isArray(value) ||
      Object.keys(value).length !== keys.length || !keys.every(k => Object.hasOwn(value, k)) ||
      value.public !== true || !["bug", "suggestion"].includes(value.kind) ||
      !["macos", "linux", "windows"].includes(value.os) || typeof value.version !== "string" ||
      !/^\d+\.\d+\.\d+(?:-[a-z0-9.-]+)?$/i.test(value.version) || value.version.length > 48 ||
      typeof value.title !== "string" || typeof value.description !== "string") return null;
  const title = value.title.trim();
  const description = value.description.trim().replace(/\r\n?/g, "\n");
  if (!title || title.length > 100 || /[\u0000-\u001f\u007f]/.test(title) ||
      description.length < 10 || description.length > 3000 ||
      /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(description)) return null;
  return { kind: value.kind, title, description, version: value.version, os: value.os };
}

export class FeedbackLimiter {
  constructor(state) { this.storage = state.storage; }

  async fetch(request) {
    const key = await request.text();
    if (!/^[0-9a-f]{64}$/.test(key)) return new Response(null, { status: 400 });
    const now = Date.now();
    const epoch = Math.floor(now / DAY);
    const hour = Math.floor(now / HOUR);
    const allowed = await this.storage.transaction(async txn => {
      let bucket = await txn.get("quota");
      if (bucket?.epoch !== epoch) bucket = { epoch, count: 0, ips: {} };
      if (bucket.count >= GLOBAL_LIMIT) return false;
      const ip = bucket.ips[key];
      const count = ip?.hour === hour ? ip.count : 0;
      if (count >= IP_LIMIT) return false;
      bucket.count++;
      bucket.ips[key] = { hour, count: count + 1 };
      await txn.put("quota", bucket);
      return true;
    });
    await this.storage.setAlarm((epoch + 1) * DAY);
    return new Response(null, { status: allowed ? 204 : 429 });
  }

  async alarm() {
    const epoch = Math.floor(Date.now() / DAY);
    await this.storage.transaction(async txn => {
      const bucket = await txn.get("quota");
      if (bucket && bucket.epoch < epoch) await txn.delete("quota");
    });
  }
}

export async function handle(request, env, submit = createIssue) {
  if (new URL(request.url).pathname !== "/v1/report") return json({ error: "not_found" }, 404);
  if (request.method !== "POST") return json({ error: "method" }, 405, { Allow: "POST" });
  if (env.FEEDBACK_ENABLED !== "1") return json({ error: "unavailable" }, 503);
  if (!/^application\/json(?:\s*;|$)/i.test(request.headers.get("Content-Type") ?? ""))
    return json({ error: "content_type" }, 415);
  const report = await readReport(request.body);
  if (!report) return json({ error: "invalid_report" }, 400);
  // Cloudflare supplies this header. Store only a keyed digest, not the IP.
  const ip = request.headers.get("CF-Connecting-IP");
  if (!ip || !env.FEEDBACK_RATE_KEY || !env.LIMITER) return json({ error: "unavailable" }, 503);
  const key = createHmac("sha256", env.FEEDBACK_RATE_KEY).update(ip).digest("hex");
  try {
    const limiter = env.LIMITER.get(env.LIMITER.idFromName("v1"));
    const quota = await limiter.fetch("https://limit.internal/", { method: "POST", body: key });
    if (quota.status === 429) return json({ error: "rate_limit" }, 429, { "Retry-After": "3600" });
    if (quota.status !== 204) return json({ error: "unavailable" }, 503);
    return json({ url: await submit(env, report) }, 201);
  } catch {
    // Do not log report bodies, credentials or provider response data.
    return json({ error: "unavailable" }, 503);
  }
}

export default { fetch: handleRequest };
function handleRequest(request, env) { return handle(request, env); }
