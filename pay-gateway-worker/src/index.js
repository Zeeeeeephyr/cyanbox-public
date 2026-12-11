const CORS_HEADERS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, PUT, DELETE, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Authorization, X-Admin-Token, X-Gateway-Signature",
};

function json(data, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "Content-Type": "application/json; charset=utf-8", ...CORS_HEADERS },
  });
}

function html(body, status = 200) {
  return new Response(body, {
    status,
    headers: { "Content-Type": "text/html; charset=utf-8", ...CORS_HEADERS },
  });
}

async function getConfig(env) {
  const raw = await env.PAY_KV.get("cfg:settings", "json");
  return {
    RESEND_API_KEY: (raw && raw.RESEND_API_KEY) || env.RESEND_API_KEY || "",
    ADMIN_EMAIL: (raw && raw.ADMIN_EMAIL) || env.ADMIN_EMAIL || "admin@3417087.xyz",
    MAIL_FROM: (raw && raw.MAIL_FROM) || env.MAIL_FROM || "CyanBox <noreply@3417087.xyz>",
    CALLBACK_URL: (raw && raw.CALLBACK_URL) || env.DEFAULT_CALLBACK_URL || "",
    CALLBACK_SECRET: (raw && raw.CALLBACK_SECRET) || env.HMAC_SECRET || "",
  };
}

function checkAdminAuth(request, url, env) {
  const expected = env.ADMIN_TOKEN || "";
  if (!expected) return false;
  const qToken = url.searchParams.get("token") || "";
  const hToken = request.headers.get("X-Admin-Token") || "";
  const auth = request.headers.get("Authorization") || "";
  const bearer = auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";
  return qToken === expected || hToken === expected || bearer === expected;
}

async function hmacHex(secret, message) {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    enc.encode(secret || "cyanbox-default-hmac"),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"]
  );
  const sig = await crypto.subtle.sign("HMAC", key, enc.encode(message));
  return Array.from(new Uint8Array(sig))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

function timingSafeEqual(a, b) {
  if (!a || !b || a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

async function signApproveToken(orderId, secret) {
  const sig = await hmacHex(secret, `approve:${orderId}`);
  return `${orderId}.${sig}`;
}

async function verifyApproveToken(token, secret) {
  const idx = token.lastIndexOf(".");
  if (idx <= 0) return null;
  const orderId = token.slice(0, idx);
  const sig = token.slice(idx + 1);
  const expected = await hmacHex(secret, `approve:${orderId}`);
  return timingSafeEqual(sig, expected) ? orderId : null;
}

function parseAmountYuan(payload) {
  if (payload == null) return 0;
  if (typeof payload.amountCents === "number" && payload.amountCents > 0) {
    return Math.round(payload.amountCents / 100);
  }
  if (typeof payload.amountCents === "string" && payload.amountCents.trim()) {
    const n = Number(payload.amountCents.trim());
    if (n > 0) return Math.round(n / 100);
  }
  if (typeof payload.amount === "number" && payload.amount > 0) {
    return Math.round(payload.amount);
  }
  if (typeof payload.amount === "string" && payload.amount.trim()) {
    const n = Number(payload.amount.replace(/[^\d.]/g, ""));
    if (n > 0) return Math.round(n);
  }
  for (const field of [payload.msg, payload.text, payload.content, payload.title, payload.body]) {
    const m = String(field || "").match(/(?:收款|到账|支付|付款|金额|¥|￥)\s*(\d+(?:\.\d+)?)/);
    if (m) return Math.round(parseFloat(m[1]));
  }
  return 0;
}

async function sendApprovalEmail(order, approveUrl, cfg) {
  if (!cfg.RESEND_API_KEY) {
    return { sent: false, error: "RESEND_API_KEY not configured" };
  }
  const app = order.applicant || {};
  const subject = `[CyanBox] 订单已支付待审批: ${order.orderId} (¥${order.amountYuan})`;
  const bodyHtml = `
    <div style="font-family:monospace;background:#0c0d11;color:#fff;padding:24px;border:1px solid #27272a;">
      <h2 style="margin:0 0 16px;">CyanBox 订单审批</h2>
      <p>订单号: <b>${order.orderId}</b></p>
      <p>金额: <b>¥${order.amountYuan}</b> (${order.channel})</p>
      <p>应用: ${order.appId || "cyanbox-idc"}</p>
      <p>子域名: ${app.prefix || "-"}</p>
      <p>组织/名称: ${app.name || "-"}</p>
      <p>邮箱: ${app.contact || "-"}</p>
      <p>用途: ${app.purpose || "-"}</p>
      <p>规格: ${app.cpu || "-"}C / ${app.ram || "-"}G / ${app.disk || "-"}G / ${app.bw || "-"}Mbps</p>
      <div style="margin-top:20px;">
        <a href="${approveUrl}" style="display:inline-block;background:#fff;color:#000;padding:12px 24px;text-decoration:none;font-weight:bold;">一键批准并开通</a>
      </div>
    </div>
  `;
  const resp = await fetch("https://api.resend.com/emails", {
    method: "POST",
    headers: {
      Authorization: `Bearer ${cfg.RESEND_API_KEY}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      from: cfg.MAIL_FROM,
      to: [cfg.ADMIN_EMAIL],
      subject,
      html: bodyHtml,
    }),
  });
  const text = await resp.text();
  return { sent: resp.ok, status: resp.status, body: text };
}

async function triggerApprovalCallback(order, cfg, env) {
  const target = order.callbackUrl || cfg.CALLBACK_URL;
  let delivery = null;
  if (target) {
    const payloadStr = JSON.stringify({
      orderId: order.orderId,
      appId: order.appId,
      channel: order.channel,
      amountYuan: order.amountYuan,
      applicant: order.applicant || {},
      approvedAt: new Date().toISOString(),
    });
    const sig = await hmacHex(cfg.CALLBACK_SECRET, payloadStr);
    const resp = await fetch(target, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Gateway-Signature": sig,
      },
      body: payloadStr,
    });
    const txt = await resp.text();
    try {
      delivery = JSON.parse(txt);
    } catch {
      delivery = { ok: resp.ok, status: resp.status, raw: txt };
    }
  }
  order.status = "APPROVED";
  order.approvedAt = new Date().toISOString();
  order.delivery = delivery;
  await env.PAY_KV.put(`order:${order.orderId}`, JSON.stringify(order), { expirationTtl: 60 * 60 * 24 * 30 });
  return delivery;
}

function renderAdminHtml(origin, token, cfg) {
  const webhookUrl = `${origin}/api/webhook/sms`;
  return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>CyanBox Pay Gateway</title>
<style>
  * { box-sizing: border-box; }
  body { margin: 0; padding: 24px; background: #0c0d11; color: #f4f4f5; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .wrap { max-width: 880px; margin: 0 auto; display: grid; gap: 20px; }
  .card { background: #000; border: 1px solid #27272a; padding: 18px; }
  h1, h2 { margin: 0 0 14px; font-size: 14px; letter-spacing: 0.08em; text-transform: uppercase; color: #fff; }
  .grid3 { display: grid; grid-template-columns: repeat(3, 1fr); gap: 14px; }
  .qr-box { border: 1px solid #27272a; padding: 12px; display: grid; gap: 10px; }
  .qr-box img { width: 100%; aspect-ratio: 1/1; object-fit: contain; background: #fff; }
  label { display: block; font-size: 12px; color: #a1a1aa; margin-bottom: 6px; }
  input { width: 100%; background: #0c0d11; border: 1px solid #27272a; color: #fff; padding: 8px 10px; font-family: inherit; font-size: 12px; }
  .row { display: grid; gap: 12px; margin-bottom: 12px; }
  button { background: #fff; color: #000; border: 0; padding: 9px 14px; font-family: inherit; font-size: 12px; font-weight: 700; cursor: pointer; }
  button.sec { background: #18181b; color: #fff; border: 1px solid #3f3f46; }
  .mono-bar { display: flex; gap: 8px; align-items: center; }
  #msg { font-size: 12px; color: #a1a1aa; min-height: 18px; }
  @media (max-width: 720px) { .grid3 { grid-template-columns: 1fr; } }
</style>
</head>
<body>
<div class="wrap">
  <div class="card">
    <h1>SMS FORWARD WEBHOOK</h1>
    <div class="mono-bar">
      <input id="wh" value="${webhookUrl}" readonly />
      <button class="sec" onclick="navigator.clipboard.writeText(document.getElementById('wh').value);flash('COPIED')">COPY</button>
    </div>
  </div>

  <div class="card">
    <h2>QR SLOTS (ALIPAY / WECHAT / UNIONPAY)</h2>
    <div class="grid3">
      ${["alipay", "wechat", "unionpay"]
        .map(
          (ch) => `<div class="qr-box">
        <div style="font-size:12px;text-transform:uppercase;">${ch}</div>
        <img id="img-${ch}" src="/qr/${ch}?t=${Date.now()}" onerror="this.style.opacity=0.15" />
        <input type="file" accept="image/*" onchange="uploadQr('${ch}', this.files[0])" />
      </div>`
        )
        .join("")}
    </div>
  </div>

  <div class="card">
    <h2>GATEWAY CONFIG</h2>
    <div class="row"><label>RESEND_API_KEY</label><input id="RESEND_API_KEY" value="${cfg.RESEND_API_KEY.replace(/"/g, "&quot;")}" /></div>
    <div class="row"><label>ADMIN_EMAIL</label><input id="ADMIN_EMAIL" value="${cfg.ADMIN_EMAIL.replace(/"/g, "&quot;")}" /></div>
    <div class="row"><label>MAIL_FROM</label><input id="MAIL_FROM" value="${cfg.MAIL_FROM.replace(/"/g, "&quot;")}" /></div>
    <div class="row"><label>CALLBACK_URL</label><input id="CALLBACK_URL" value="${cfg.CALLBACK_URL.replace(/"/g, "&quot;")}" /></div>
    <div class="row"><label>CALLBACK_SECRET</label><input id="CALLBACK_SECRET" value="${cfg.CALLBACK_SECRET.replace(/"/g, "&quot;")}" /></div>
    <button onclick="saveCfg()">SAVE CONFIG</button>
    <div id="msg"></div>
  </div>
</div>
<script>
const TOKEN = ${JSON.stringify(token)};
function flash(t) { document.getElementById('msg').textContent = t; }
async function uploadQr(ch, file) {
  if (!file) return;
  const buf = await file.arrayBuffer();
  const r = await fetch('/api/admin/qr/' + ch + '?token=' + encodeURIComponent(TOKEN), {
    method: 'PUT',
    headers: { 'Content-Type': file.type || 'image/jpeg' },
    body: buf
  });
  if (r.ok) {
    const img = document.getElementById('img-' + ch);
    img.style.opacity = 1;
    img.src = '/qr/' + ch + '?t=' + Date.now();
    flash('QR SAVED: ' + ch);
  } else {
    flash('QR ERROR: ' + r.status);
  }
}
async function saveCfg() {
  const body = {
    RESEND_API_KEY: document.getElementById('RESEND_API_KEY').value.trim(),
    ADMIN_EMAIL: document.getElementById('ADMIN_EMAIL').value.trim(),
    MAIL_FROM: document.getElementById('MAIL_FROM').value.trim(),
    CALLBACK_URL: document.getElementById('CALLBACK_URL').value.trim(),
    CALLBACK_SECRET: document.getElementById('CALLBACK_SECRET').value.trim(),
  };
  const r = await fetch('/api/admin/config?token=' + encodeURIComponent(TOKEN), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
  flash(r.ok ? 'CONFIG SAVED' : 'ERROR: ' + r.status);
}
</script>
</body>
</html>`;
}

export default {
  async fetch(request, env) {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    const url = new URL(request.url);
    const path = url.pathname;
    const origin = url.origin;

    // 1. Minimalist Admin Console
    if (request.method === "GET" && path === "/") {
      if (!checkAdminAuth(request, url, env)) {
        return html('<body style="background:#0c0d11;color:#fff;font-family:monospace;padding:24px;">401 UNAUTHORIZED</body>', 401);
      }
      const cfg = await getConfig(env);
      const token = url.searchParams.get("token") || request.headers.get("X-Admin-Token") || "";
      return html(renderAdminHtml(origin, token, cfg));
    }

    // 2. Public QR Slot Serving
    if (request.method === "GET" && path.startsWith("/qr/")) {
      const channel = path.slice(4).toLowerCase();
      if (!["alipay", "wechat", "unionpay"].includes(channel)) {
        return json({ ok: false, error: "Invalid channel" }, 400);
      }
      const { value, metadata } = await env.PAY_KV.getWithMetadata(`qr:${channel}`, "arrayBuffer");
      if (!value) return new Response("Not Found", { status: 404, headers: CORS_HEADERS });
      return new Response(value, {
        status: 200,
        headers: {
          "Content-Type": (metadata && metadata.contentType) || "image/jpeg",
          "Cache-Control": "public, max-age=60",
          ...CORS_HEADERS,
        },
      });
    }

    // 3. Admin QR Upload & Config Save
    if (request.method === "PUT" && path.startsWith("/api/admin/qr/")) {
      if (!checkAdminAuth(request, url, env)) return json({ ok: false, error: "Unauthorized" }, 401);
      const channel = path.slice("/api/admin/qr/".length).toLowerCase();
      if (!["alipay", "wechat", "unionpay"].includes(channel)) {
        return json({ ok: false, error: "Invalid channel" }, 400);
      }
      const bytes = await request.arrayBuffer();
      const ct = request.headers.get("Content-Type") || "image/jpeg";
      await env.PAY_KV.put(`qr:${channel}`, bytes, { metadata: { contentType: ct } });
      return json({ ok: true, channel });
    }

    if (request.method === "POST" && path === "/api/admin/config") {
      if (!checkAdminAuth(request, url, env)) return json({ ok: false, error: "Unauthorized" }, 401);
      const body = await request.json();
      await env.PAY_KV.put("cfg:settings", JSON.stringify(body));
      return json({ ok: true });
    }

    // 4. Create Order (Collision-Free Integer Yuan Allocation or Free Edge Application)
    if (request.method === "POST" && path === "/api/orders") {
      const body = await request.json().catch(() => ({}));
      const channel = (body.channel || "alipay").toLowerCase();
      const appId = body.appId || "cyanbox-idc";
      const now = Date.now();

      if (channel === "free" || Number(body.amountYuan) === 0) {
        const orderId = `ord-${crypto.randomUUID().slice(0, 12)}`;
        const order = {
          orderId,
          appId,
          channel: "free",
          amountYuan: 0,
          amountCents: 0,
          applicant: body.applicant || {},
          callbackUrl: body.callbackUrl || "",
          autoApprove: false,
          status: "REVIEW",
          createdAtMs: now,
          createdAt: new Date(now).toISOString(),
          delivery: null,
        };
        await env.PAY_KV.put(`order:${orderId}`, JSON.stringify(order), { expirationTtl: 60 * 60 * 24 * 30 });
        const cfg = await getConfig(env);
        const token = await signApproveToken(orderId, cfg.CALLBACK_SECRET);
        const approveUrl = `${origin}/api/approve?token=${encodeURIComponent(token)}`;
        const mailResult = await sendApprovalEmail(order, approveUrl, cfg);
        return json({ ok: true, orderId, channel: "free", amountYuan: 0, status: "REVIEW", mailResult });
      }

      const baseYuan = Math.max(1, Math.round(Number(body.amountYuan || 1)));

      const list = await env.PAY_KV.list({ prefix: "order:" });
      const activeAmounts = new Set();
      for (const k of list.keys) {
        const ord = await env.PAY_KV.get(k.name, "json");
        if (ord && ord.status === "PENDING_PAYMENT" && now - (ord.createdAtMs || 0) < 30 * 60 * 1000) {
          activeAmounts.add(ord.amountYuan);
        }
      }

      let amountYuan = baseYuan;
      while (activeAmounts.has(amountYuan) || (await env.PAY_KV.get(`pending_amount:${amountYuan}`))) {
        amountYuan += 1;
      }

      const orderId = `ord-${crypto.randomUUID().slice(0, 12)}`;
      const order = {
        orderId,
        appId,
        channel,
        amountYuan,
        amountCents: amountYuan * 100,
        applicant: body.applicant || {},
        callbackUrl: body.callbackUrl || "",
        autoApprove: Boolean(body.autoApprove),
        status: "PENDING_PAYMENT",
        createdAtMs: now,
        createdAt: new Date(now).toISOString(),
        delivery: null,
      };
      await env.PAY_KV.put(`order:${orderId}`, JSON.stringify(order), { expirationTtl: 60 * 60 * 24 * 30 });
      await env.PAY_KV.put(`pending_amount:${amountYuan}`, orderId, { expirationTtl: 60 * 60 * 24 });
      return json({
        ok: true,
        orderId,
        channel,
        amountYuan,
        qrUrl: `${origin}/qr/${channel}`,
      });
    }

    // 5. Update Order Applicant Config (Step 3 after payment)
    if (request.method === "POST" && path.startsWith("/api/orders/") && path.endsWith("/config")) {
      const orderId = path.slice("/api/orders/".length, -"/config".length);
      const order = await env.PAY_KV.get(`order:${orderId}`, "json");
      if (!order) return json({ ok: false, error: "Order not found" }, 404);
      const body = await request.json().catch(() => ({}));
      order.applicant = { ...(order.applicant || {}), ...(body.applicant || body) };
      await env.PAY_KV.put(`order:${orderId}`, JSON.stringify(order), { expirationTtl: 60 * 60 * 24 * 30 });

      let mailResult = null;
      if (order.status === "PAID") {
        const cfg = await getConfig(env);
        const token = await signApproveToken(orderId, cfg.CALLBACK_SECRET);
        const approveUrl = `${origin}/api/approve?token=${encodeURIComponent(token)}`;
        mailResult = await sendApprovalEmail(order, approveUrl, cfg);
      }
      return json({ ok: true, orderId, status: order.status, mailResult });
    }

    // 6. Query Order Status
    if (request.method === "GET" && path.startsWith("/api/orders/")) {
      const orderId = path.slice("/api/orders/".length);
      const order = await env.PAY_KV.get(`order:${orderId}`, "json");
      if (!order) return json({ ok: false, error: "Order not found" }, 404);
      return json({
        ok: true,
        orderId: order.orderId,
        appId: order.appId,
        channel: order.channel,
        amountYuan: order.amountYuan,
        status: order.status,
        delivery: order.delivery || null,
      });
    }

    // 7. SMS Forward Webhook
    if (request.method === "POST" && path === "/api/webhook/sms") {
      const rawText = await request.text();
      let payload = {};
      try {
        payload = JSON.parse(rawText);
      } catch {
        const params = new URLSearchParams(rawText);
        payload = Object.fromEntries(params.entries());
      }
      const yuan = parseAmountYuan(payload);
      if (!yuan) return json({ ok: false, error: "Unable to parse amount" }, 400);

      let matched = null;
      const indexedOrderId = await env.PAY_KV.get(`pending_amount:${yuan}`);
      if (indexedOrderId) {
        const ord = await env.PAY_KV.get(`order:${indexedOrderId}`, "json");
        if (ord && ord.status === "PENDING_PAYMENT") {
          matched = ord;
        }
      }
      if (!matched) {
        const list = await env.PAY_KV.list({ prefix: "order:" });
        for (const k of list.keys) {
          const ord = await env.PAY_KV.get(k.name, "json");
          if (ord && ord.status === "PENDING_PAYMENT" && ord.amountYuan === yuan) {
            if (!matched || (ord.createdAtMs || 0) > (matched.createdAtMs || 0)) {
              matched = ord;
            }
          }
        }
      }
      if (!matched) return json({ ok: false, error: "No matching pending order", amountYuan: yuan }, 404);

      matched.status = "PAID";
      matched.paidAt = new Date().toISOString();
      await env.PAY_KV.put(`order:${matched.orderId}`, JSON.stringify(matched), { expirationTtl: 60 * 60 * 24 * 30 });
      await env.PAY_KV.delete(`pending_amount:${yuan}`);

      const cfg = await getConfig(env);
      if (matched.autoApprove) {
        const delivery = await triggerApprovalCallback(matched, cfg, env);
        return json({ ok: true, orderId: matched.orderId, status: "APPROVED", delivery });
      }

      const token = await signApproveToken(matched.orderId, cfg.CALLBACK_SECRET);
      const approveUrl = `${origin}/api/approve?token=${encodeURIComponent(token)}`;
      const mailResult = await sendApprovalEmail(matched, approveUrl, cfg);
      return json({ ok: true, orderId: matched.orderId, status: "PAID", mailResult });
    }

    // 8. Email One-Click Approval
    if (request.method === "GET" && path === "/api/approve") {
      const token = url.searchParams.get("token") || "";
      const cfg = await getConfig(env);
      const orderId = await verifyApproveToken(token, cfg.CALLBACK_SECRET);
      if (!orderId) {
        return html('<body style="background:#0c0d11;color:#fff;font-family:monospace;padding:24px;">INVALID OR EXPIRED TOKEN</body>', 403);
      }
      const order = await env.PAY_KV.get(`order:${orderId}`, "json");
      if (!order) {
        return html('<body style="background:#0c0d11;color:#fff;font-family:monospace;padding:24px;">ORDER NOT FOUND</body>', 404);
      }
      if (order.status !== "APPROVED") {
        await triggerApprovalCallback(order, cfg, env);
      }
      return html(`<!DOCTYPE html><html><body style="background:#0c0d11;color:#fff;font-family:monospace;padding:32px;">
        <div style="max-width:560px;margin:0 auto;border:1px solid #27272a;background:#000;padding:24px;">
          <h2 style="margin:0 0 12px;">APPROVED: ${order.orderId}</h2>
          <p>STATUS: ${order.status}</p>
          <p>AMOUNT: ¥${order.amountYuan}</p>
          <pre style="white-space:pre-wrap;color:#a1a1aa;">${JSON.stringify(order.delivery || {}, null, 2)}</pre>
        </div>
      </body></html>`);
    }

    // 9. Safehouse Launch Proxy
    if (request.method === "POST" && path === "/api/safehouse/launch") {
      const hubUrl = (env.CYANBOX_HUB_URL || "https://8090-cyanbox-commons.3417087.xyz").replace(/\/+$/, "");
      const bodyText = await request.text();
      const cfg = await getConfig(env);
      const headers = { "Content-Type": "application/json" };
      if (env.HUB_AUTH_TOKEN || env.ADMIN_TOKEN) {
        headers["Authorization"] = `Bearer ${env.HUB_AUTH_TOKEN || env.ADMIN_TOKEN}`;
      }
      if (cfg.CALLBACK_SECRET) {
        headers["X-Gateway-Signature"] = await hmacHex(cfg.CALLBACK_SECRET, bodyText);
      }
      const resp = await fetch(`${hubUrl}/api/v1/safehouse/launch`, {
        method: "POST",
        headers,
        body: bodyText || "{}",
      });
      const respText = await resp.text();
      return new Response(respText, {
        status: resp.status,
        headers: {
          "Content-Type": resp.headers.get("Content-Type") || "application/json; charset=utf-8",
          ...CORS_HEADERS,
        },
      });
    }

    return json({ ok: false, error: "Not Found" }, 404);
  },
};
