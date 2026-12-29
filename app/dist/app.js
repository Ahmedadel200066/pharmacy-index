// Temporary test UI for Index. No framework, no build step.
const invoke = window.__TAURI__?.core?.invoke ?? (async () => { throw new Error("Tauri API missing"); });

const el = (id) => document.getElementById(id);
const q = el("q"), results = el("results"), detail = el("detail"), status = el("status");
const cartList = el("cart"), totalEl = el("total");

let current = null;
let cart = JSON.parse(localStorage.getItem("index.cart") || "[]");

// ---------------------------------------------------------------- theme
function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("index.theme", theme);
}
applyTheme(localStorage.getItem("index.theme") ||
  (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light"));
el("theme").onclick = () => applyTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");

// ---------------------------------------------------------------- money
const egp = (v) => (v == null ? "—" : `${Number(v).toFixed(2)} ج.م`);

// ---------------------------------------------------------------- boot
(async function boot() {
  try {
    const info = await invoke("info");
    const s = info.stats || {};
    status.textContent = `أوفلاين · ${s.drugs ?? "?"} صنف · نسخة ${info.built_at}`;
    status.title = `${info.source} · ${info.db_path}`;
  } catch (e) {
    status.textContent = "القاعدة مش موجودة";
    status.title = String(e);
  }
})();

// ---------------------------------------------------------------- search
let timer = null;
q.addEventListener("input", () => {
  clearTimeout(timer);
  timer = setTimeout(run, 160);
});
q.addEventListener("keydown", (e) => { if (e.key === "Enter") run(); });
el("go").onclick = run;

async function run() {
  const text = q.value.trim();
  if (text.length < 2) {
    results.innerHTML = "";
    el("hint").textContent = "اكتب حرفين على الأقل.";
    return;
  }
  try {
    const t0 = performance.now();
    const rows = await invoke("search", { query: text, limit: 40 });
    const ms = Math.round(performance.now() - t0);
    el("hint").textContent = rows.length
      ? `${rows.length} نتيجة · ${ms} مللي`
      : `مفيش نتيجة لـ «${text}»`;
    results.innerHTML = "";
    rows.forEach((d) => {
      const li = document.createElement("li");
      li.innerHTML = `<div><div class="name">${esc(d.trade_ar || d.trade_en)}</div>
        <div class="en">${esc(d.trade_en)}</div></div>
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
  detail.classList.remove("empty");
  detail.innerHTML = `
    <h1>${esc(drug.trade_ar || drug.trade_en)}</h1>
    <div class="sub">${esc(drug.trade_en)}</div>
    <div class="price-block">
      <div class="big">${egp(drug.price)}</div>
      <div class="meta">${drug.old_price != null ? `السعر القديم ${egp(drug.old_price)} · ` : ""}استرشادي · المصدر ${esc(drug.price_source || "—")}</div>
    </div>
    <dl class="facts">
      <dt>المادة الفعالة</dt><dd>${esc(drug.active || "—")}</dd>
      <dt>التركيز</dt><dd>${esc(drug.strength || "—")}</dd>
      <dt>العلبة</dt><dd>${drug.pack_count ? drug.pack_count + " وحدة" : "—"}</dd>
      <dt>الشركة</dt><dd>${esc(drug.company || "—")}</dd>
      <dt>التصنيف</dt><dd>${esc(drug.class || "—")}</dd>
      <dt>الباركود</dt><dd dir="ltr">${esc(drug.barcode || "—")}</dd>
    </dl>
    <button id="add">ضيف لسلة الروشتة</button>
    <h3>المثائل (نفس المادة الفعالة)</h3>
    <div id="sims">…</div>`;
  el("add").onclick = () => addToCart(drug);

  try {
    const sims = await invoke("similars", { id: drug.id, limit: 12 });
    const box = el("sims");
    if (!sims.length) {
      box.innerHTML = `<p class="note">مفيش مثائل مسجلة.</p>`;
      return;
    }
    box.innerHTML = `<table class="sims">${sims
      .map(
        (s) => `<tr><td>${esc(s.trade_ar || s.trade_en)}<div class="en">${esc(s.trade_en)}</div></td>
          <td>${esc(s.strength || "")}</td><td class="p">${egp(s.price)}</td></tr>`
      )
      .join("")}</table>`;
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
    li.innerHTML = `<span>${esc(l.name)} × ${l.qty}</span>
      <span>${egp((l.price || 0) * l.qty)} <button data-i="${i}">حذف</button></span>`;
    li.querySelector("button").onclick = () => { cart.splice(i, 1); saveCart(); };
    cartList.appendChild(li);
  });
  totalEl.textContent = egp(total);
}

el("clear").onclick = () => { cart = []; saveCart(); };
el("copy").onclick = async () => {
  const text = cart.map((l) => `${l.name} × ${l.qty} — ${egp((l.price || 0) * l.qty)}`).join("\n")
    + `\nالإجمالي: ${totalEl.textContent}`;
  try {
    await navigator.clipboard.writeText(text);
    el("copy").textContent = "اتنسخ";
    setTimeout(() => (el("copy").textContent = "نسخ كنص"), 1200);
  } catch {
    alert(text);
  }
};

renderCart();

function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}
