// Index — temporary test UI. No framework, no build step.
const invoke = window.__TAURI__?.core?.invoke ?? (async () => { throw new Error("Tauri API missing"); });

const el = (id) => document.getElementById(id);
const q = el("q"), results = el("results"), detail = el("detail"), status = el("status");
const cartList = el("cart"), totalEl = el("total"), cartCount = el("cartCount");

let current = null;
let cart = JSON.parse(localStorage.getItem("index.cart") || "[]");

// ---------------------------------------------------------------- theme
function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("index.theme", theme);
  el("theme").textContent = theme === "dark" ? "فاتح" : "داكن";
}
applyTheme(localStorage.getItem("index.theme") ||
  (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light"));
el("theme").onclick = () => applyTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");

const egp = (v) => (v == null ? "—" : `${Number(v).toFixed(2)} ج.م`);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

// ---------------------------------------------------------------- boot
(async function boot() {
  try {
    const info = await invoke("info");
    const s = info.stats || {};
    status.innerHTML = `أوفلاين · <b>${(s.drugs ?? 0).toLocaleString("en-US")}</b> صنف`;
    status.title = `${info.source} · ${info.db_path} · نسخة ${info.built_at}`;
  } catch (e) {
    status.textContent = "القاعدة مش موجودة";
    status.title = String(e);
  }
})();

// ---------------------------------------------------------------- search
let timer = null;
q.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(run, 150); });
q.addEventListener("keydown", (e) => { if (e.key === "Enter") run(); });

async function run() {
  const text = q.value.trim();
  if (text.length < 2) {
    results.innerHTML = "";
    el("hint").textContent = "اكتب حرفين على الأقل";
    el("timing").textContent = "";
    return;
  }
  try {
    const t0 = performance.now();
    const rows = await invoke("search", { query: text, limit: 60 });
    const ms = Math.round(performance.now() - t0);
    el("hint").textContent = rows.length ? `${rows.length} نتيجة` : `مفيش نتيجة لـ «${text}»`;
    el("timing").textContent = `${ms} مللي`;
    results.innerHTML = "";
    if (!rows.length) {
      results.innerHTML = `<div class="empty-state"><strong>مفيش نتائج</strong>جرّب اسم تاني أو جزء من الاسم.</div>`;
      return;
    }
    rows.forEach((d) => {
      const li = document.createElement("li");
      li.innerHTML = `<div class="name">${esc(d.trade_ar || d.trade_en)}</div>
        <div class="en">${esc(d.trade_en)}</div>
        <div class="price">${egp(d.price)}</div>`;
      li.onclick = () => select(d, li);
      results.appendChild(li);
    });
  } catch (e) {
    el("hint").textContent = `خطأ: ${e}`;
  }
}

// ---------------------------------------------------------------- detail
async function select(drug, li) {
  current = drug;
  [...results.children].forEach((n) => n.classList.remove("active"));
  li?.classList.add("active");
  el("detailTag").innerHTML = drug.strength ? `<span dir="ltr">${esc(drug.strength)}</span>` : "";

  detail.innerHTML = `
    <div class="detail-head">
      <h1>${esc(drug.trade_ar || drug.trade_en)}</h1>
      <div class="en">${esc(drug.trade_en)}</div>
    </div>
    <div class="price-block">
      <div>
        <div class="big">${egp(drug.price)}</div>
        <div class="meta">استرشادي · ${drug.price_source ? "المصدر " + esc(drug.price_source) : "مصدر غير معروف"}</div>
      </div>
      ${drug.old_price != null ? `<div class="old">${egp(drug.old_price)}</div>` : ""}
    </div>
    <dl class="facts">
      <dt>المادة الفعالة</dt><dd>${esc(drug.active || "—")}</dd>
      <dt>التركيز</dt><dd>${drug.strength ? `<span dir="ltr">${esc(drug.strength)}</span>` : "—"}</dd>
      <dt>العلبة</dt><dd>${drug.pack_count ? drug.pack_count + " وحدة" : "—"}</dd>
      <dt>الشركة</dt><dd>${drug.company ? `<span dir="ltr">${esc(drug.company)}</span>` : "—"}</dd>
      <dt>التصنيف</dt><dd>${drug.class ? `<span dir="ltr">${esc(drug.class)}</span>` : "—"}</dd>
      <dt>الباركود</dt><dd dir="ltr">${esc(drug.barcode || "—")}</dd>
    </dl>
    <div style="margin:0 16px 6px"><button id="add" class="primary">ضيف لسلة الروشتة</button></div>
    <div class="section-title">المثائل — نفس المادة الفعالة</div>
    <div id="sims"><div class="empty-state">…</div></div>`;

  el("add").onclick = () => addToCart(drug);

  try {
    const sims = await invoke("similars", { id: drug.id, limit: 15 });
    const box = el("sims");
    if (!sims.length) {
      box.innerHTML = `<div class="empty-state">مفيش مثائل مسجلة.</div>`;
      return;
    }
    box.innerHTML = `<table class="sims">
      <thead><tr><th>الصنف</th><th>التركيز</th><th style="text-align:left">السعر</th></tr></thead>
      <tbody>${sims.map((s) => `<tr>
        <td>${esc(s.trade_ar || s.trade_en)}<div class="en">${esc(s.trade_en)}</div></td>
        <td><span dir="ltr">${esc(s.strength || "")}</span></td>
        <td class="p">${egp(s.price)}</td></tr>`).join("")}</tbody></table>`;
  } catch (e) {
    el("sims").textContent = String(e);
  }
}

// ---------------------------------------------------------------- cart
function addToCart(drug) {
  const line = cart.find((l) => l.id === drug.id);
  if (line) line.qty += 1;
  else cart.push({ id: drug.id, name: drug.trade_ar || drug.trade_en, price: drug.price ?? 0, qty: 1 });
  saveCart();
}

function saveCart() {
  localStorage.setItem("index.cart", JSON.stringify(cart));
  renderCart();
}

function renderCart() {
  cartList.innerHTML = "";
  let total = 0;
  cart.forEach((l, i) => {
    total += (l.price || 0) * l.qty;
    const li = document.createElement("li");
    li.innerHTML = `
      <div>
        <div class="line-name">${esc(l.name)}</div>
        <div class="qty">
          <button data-a="minus" data-i="${i}">−</button>
          <span>${l.qty}</span>
          <button data-a="plus" data-i="${i}">+</button>
        </div>
      </div>
      <div class="line-price">${egp((l.price || 0) * l.qty)}
        <button data-a="del" data-i="${i}" title="حذف">✕</button>
      </div>`;
    cartList.appendChild(li);
  });
  cartList.querySelectorAll("button").forEach((b) => {
    b.onclick = () => {
      const i = Number(b.dataset.i);
      if (b.dataset.a === "plus") cart[i].qty += 1;
      if (b.dataset.a === "minus") cart[i].qty = Math.max(1, cart[i].qty - 1);
      if (b.dataset.a === "del") cart.splice(i, 1);
      saveCart();
    };
  });
  totalEl.textContent = egp(total);
  cartCount.textContent = cart.length ? `${cart.length} صنف` : "فاضية";
}

el("clear").onclick = () => { cart = []; saveCart(); };
el("copy").onclick = async () => {
  const text = cart.map((l) => `${l.name} × ${l.qty} — ${egp((l.price || 0) * l.qty)}`).join("\n")
    + `\nالإجمالي: ${totalEl.textContent}`;
  try {
    await navigator.clipboard.writeText(text);
    el("copy").textContent = "اتنسخ ✓";
    setTimeout(() => (el("copy").textContent = "نسخ كنص"), 1200);
  } catch {
    alert(text);
  }
};

renderCart();
