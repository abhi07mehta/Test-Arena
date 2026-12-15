// Test-Arena demo shop: a tiny web app with planted bugs, used to benchmark
// how many real bugs the agent finds (see BUGS.md for the answer key).
//
//   node demo-app/server.mjs            # http://localhost:3000
//   PORT=4000 node demo-app/server.mjs
//
// No dependencies. State is in memory and per browser (cookie), so several
// browsers can test it at once without seeing each other's carts.

import { createServer } from "node:http";
import { randomUUID } from "node:crypto";

const PORT = Number(process.env.PORT ?? 3000);

const PRODUCTS = [
  { id: 1, name: "Coffee Mug", price: 12.0, blurb: "Holds 350 ml of your favourite brew." },
  { id: 2, name: "Tea Towel", price: 8.5, blurb: "Soft cotton, dries fast." },
  { id: 3, name: "Water Bottle", price: 19.99, blurb: "Keeps drinks cold for 24 hours." },
  // BUG 7: price stored as a string with a decimal comma, shown as $NaN.
  { id: 4, name: "Lunch Box", price: "14,50", blurb: "Three compartments, leak proof." },
  { id: 5, name: "Notebook", price: 6.25, blurb: "A5, dotted pages." },
];

const USER = { email: "demo@example.com", password: "correct-horse" };

/** sessionId -> { cart: [{ id, qty }], user: string | null, orders: number } */
const sessions = new Map();

function session(req, res) {
  const sid = /(?:^|;\s*)sid=([\w-]+)/.exec(req.headers.cookie ?? "")?.[1];
  if (sid && sessions.has(sid)) return sessions.get(sid);
  const id = randomUUID();
  const s = { cart: [], user: null, orders: 0 };
  sessions.set(id, s);
  res.setHeader("Set-Cookie", `sid=${id}; Path=/; HttpOnly; SameSite=Lax`);
  return s;
}

const esc = (s) =>
  String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

const money = (n) => `$${Number(n).toFixed(2)}`;

function page(title, s, body) {
  const count = s.cart.reduce((n, i) => n + i.qty, 0);
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>${esc(title)} · Demo Shop</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  body { font: 16px/1.5 system-ui, sans-serif; margin: 0; color: #222; }
  header, main, footer { max-width: 760px; margin: 0 auto; padding: 12px 20px; }
  header { display: flex; gap: 16px; align-items: center; border-bottom: 1px solid #ddd; }
  header .brand { font-weight: 700; margin-right: auto; }
  ul.products { list-style: none; padding: 0; } ul.products li { padding: 8px 0; border-bottom: 1px solid #eee; }
  .price { font-variant-numeric: tabular-nums; } .notice { background: #eef7ee; padding: 8px 12px; }
  .error { background: #fdecea; padding: 8px 12px; } footer { color: #666; border-top: 1px solid #ddd; margin-top: 24px; }
  table { border-collapse: collapse; } td, th { padding: 4px 12px 4px 0; text-align: left; }
</style></head>
<body>
<header>
  <a class="brand" href="/">Demo Shop</a>
  <form action="/search" role="search"><label>Search <input type="search" name="q"></label> <button>Go</button></form>
  <a href="/cart">Cart (${count})</a>
  ${s.user ? `<span>Signed in as ${esc(s.user)}</span>` : `<a href="/login">Sign in</a>`}
</header>
<main>
${body}
</main>
<footer>
  <form id="newsletter"><label>Newsletter <input type="email" name="email" required></label> <button>Subscribe</button></form>
  <p id="newsletter-result" role="status"></p>
  <!-- BUG 5: typo in the link, the page is at /shipping. -->
  <p><a href="/shiping">Shipping info</a> · <a href="/about">About</a> · <a href="https://example.com/">Our blog</a></p>
</footer>
<script>
  document.getElementById("newsletter").addEventListener("submit", async (e) => {
    e.preventDefault();
    // BUG 9: posts to an endpoint that does not exist, then claims success anyway.
    await fetch("/api/subscribe-newsletter", { method: "POST", body: new FormData(e.target) }).catch(() => {});
    document.getElementById("newsletter-result").textContent = "Subscribed! Check your inbox.";
  });
</script>
</body></html>`;
}

function productList(items) {
  if (items.length === 0) return "<p>No products found.</p>";
  return `<ul class="products">${items
    .map((p) => `<li><a href="/product/${p.id}">${esc(p.name)}</a> <span class="price">${money(p.price)}</span></li>`)
    .join("")}</ul>`;
}

function cartTotal(cart) {
  // BUG 2: ignores quantity.
  return cart.reduce((sum, item) => sum + Number(PRODUCTS.find((p) => p.id === item.id).price), 0);
}

async function readBody(req) {
  let data = "";
  for await (const chunk of req) data += chunk;
  if ((req.headers["content-type"] ?? "").includes("application/json")) return JSON.parse(data || "{}");
  return Object.fromEntries(new URLSearchParams(data));
}

function send(res, status, html, type = "text/html; charset=utf-8") {
  res.writeHead(status, { "content-type": type });
  res.end(html);
}

const redirect = (res, to) => {
  res.writeHead(303, { location: to });
  res.end();
};

const routes = {
  "GET /": (req, res, s) =>
    send(res, 200, page("Home", s, `<h1>Welcome to the Demo Shop</h1>${productList(PRODUCTS)}`)),

  "GET /search": (req, res, s, url) => {
    const q = url.searchParams.get("q") ?? "";
    // BUG 1: case-sensitive search ("mug" finds nothing, "Mug" works).
    const hits = PRODUCTS.filter((p) => p.name.includes(q));
    send(res, 200, page("Search", s, `<h1>Results for “${esc(q)}”</h1>${productList(hits)}`));
  },

  "GET /product/:id": (req, res, s, url, id) => {
    const p = PRODUCTS.find((x) => x.id === Number(id));
    if (!p) return send(res, 404, page("Not found", s, "<h1>Product not found</h1>"));
    const add =
      p.id === 3
        ? // BUG 4: this product's page script crashes, so its button does nothing.
          `<button id="add-js">Add to cart</button>
           <script>
             const gallery = document.querySelector("#gallery");
             const first = gallery.dataset.first;
             document.getElementById("add-js").addEventListener("click", () => {
               fetch("/cart/add", { method: "POST", body: "id=3&qty=1", headers: { "content-type": "application/x-www-form-urlencoded" } })
                 .then(() => (location.href = "/cart"));
             });
           </script>`
        : `<form method="post" action="/cart/add"><input type="hidden" name="id" value="${p.id}">
           <label>Quantity <input type="number" name="qty" value="1" min="1" max="9"></label>
           <button>Add to cart</button></form>`;
    send(res, 200, page(p.name, s, `<h1>${esc(p.name)}</h1><p class="price">${money(p.price)}</p><p>${esc(p.blurb)}</p>${add}`));
  },

  "POST /cart/add": async (req, res, s) => {
    const body = await readBody(req);
    const id = Number(body.id);
    const qty = Math.max(1, Math.min(9, Number(body.qty) || 1));
    if (!PRODUCTS.some((p) => p.id === id)) return send(res, 400, "unknown product", "text/plain");
    const line = s.cart.find((i) => i.id === id);
    if (line) line.qty += qty;
    else s.cart.push({ id, qty });
    redirect(res, "/cart");
  },

  "POST /cart/remove": async (req, res, s) => {
    await readBody(req);
    // BUG 8: always removes the first line, whichever "Remove" was pressed.
    s.cart.splice(0, 1);
    redirect(res, "/cart");
  },

  "GET /cart": (req, res, s) => {
    if (s.cart.length === 0) return send(res, 200, page("Cart", s, "<h1>Your cart</h1><p>Your cart is empty.</p>"));
    const rows = s.cart
      .map((item, i) => {
        const p = PRODUCTS.find((x) => x.id === item.id);
        return `<tr><td>${esc(p.name)}</td><td>${item.qty}</td><td class="price">${money(Number(p.price) * item.qty)}</td>
          <td><form method="post" action="/cart/remove"><input type="hidden" name="line" value="${i}"><button>Remove ${esc(p.name)}</button></form></td></tr>`;
      })
      .join("");
    send(
      res,
      200,
      page(
        "Cart",
        s,
        `<h1>Your cart</h1>
        <table><thead><tr><th>Item</th><th>Qty</th><th>Price</th><th></th></tr></thead><tbody>${rows}</tbody></table>
        <p>Total: <strong id="total" class="price">${money(cartTotal(s.cart))}</strong></p>
        <p><label>Coupon code <input id="coupon" name="coupon"></label></p>
        <button id="place-order">Place order</button>
        <p id="order-result" role="status"></p>
        <script>
          const btn = document.getElementById("place-order");
          // BUG 6: browser-specific bug, the order button is disabled in Firefox.
          if (navigator.userAgent.includes("Firefox")) btn.disabled = true;
          btn.addEventListener("click", async () => {
            const r = await fetch("/api/checkout", {
              method: "POST",
              headers: { "content-type": "application/json" },
              body: JSON.stringify({ coupon: document.getElementById("coupon").value }),
            });
            const out = document.getElementById("order-result");
            if (r.ok) out.textContent = "Order " + (await r.json()).order + " confirmed. Thank you!";
            else out.textContent = "Something went wrong. Please try again.";
          });
        </script>`,
      ),
    );
  },

  "POST /api/checkout": async (req, res, s) => {
    const body = await readBody(req);
    if (s.cart.length === 0) return send(res, 400, JSON.stringify({ error: "cart is empty" }), "application/json");
    // BUG 3: any coupon code crashes the server.
    if (body.coupon) return send(res, 500, JSON.stringify({ error: "internal error" }), "application/json");
    s.orders += 1;
    s.cart = [];
    send(res, 200, JSON.stringify({ order: `A-${1000 + s.orders}` }), "application/json");
  },

  "GET /login": (req, res, s) =>
    send(
      res,
      200,
      page(
        "Sign in",
        s,
        `<h1>Sign in</h1><form method="post" action="/login">
          <p><label>Email <input type="email" name="email" required></label></p>
          <p><label>Password <input type="password" name="password" required></label></p>
          <button>Sign in</button></form>`,
      ),
    ),

  "POST /login": async (req, res, s) => {
    const body = await readBody(req);
    // BUG 10: the password is never checked.
    if (body.email !== USER.email) {
      return send(res, 401, page("Sign in", s, `<h1>Sign in</h1><p class="error">Unknown email or wrong password.</p><p><a href="/login">Try again</a></p>`));
    }
    s.user = body.email;
    redirect(res, "/account");
  },

  "GET /account": (req, res, s) => {
    if (!s.user) return redirect(res, "/login");
    send(res, 200, page("Account", s, `<h1>Your account</h1><p>Orders placed: ${s.orders}</p>`));
  },

  "GET /shipping": (req, res, s) =>
    send(res, 200, page("Shipping", s, "<h1>Shipping</h1><p>Free shipping on orders over $50.</p>")),

  "GET /about": (req, res, s) =>
    send(res, 200, page("About", s, "<h1>About</h1><p>A demo shop for testing Test-Arena.</p>")),
};

function match(method, pathname) {
  for (const [key, handler] of Object.entries(routes)) {
    const [m, pattern] = key.split(" ");
    if (m !== method) continue;
    const re = new RegExp("^" + pattern.replace(/:(\w+)/g, "([^/]+)") + "$");
    const found = re.exec(pathname);
    if (found) return { handler, params: found.slice(1) };
  }
  return null;
}

const server = createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host ?? "localhost"}`);
  const s = session(req, res);
  const route = match(req.method, url.pathname);
  try {
    if (route) await route.handler(req, res, s, url, ...route.params);
    else send(res, 404, page("Not found", s, "<h1>Page not found</h1><p><a href=\"/\">Back to the shop</a></p>"));
  } catch (e) {
    console.error(e);
    if (!res.headersSent) send(res, 500, "internal error", "text/plain");
  }
});

server.listen(PORT, () => console.log(`Demo shop on http://localhost:${PORT}`));
