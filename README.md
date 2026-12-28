# اندكس (Index) — دليل الأدوية المصري

كور Rust لتطبيق دليل أدوية مصري (ويندوز + أندرويد): بحث عربي في 27 ألف صنف، أسعار، مثائل وبدائل.

## الحالة

مبني: الكور (الموديل، قاعدة SQLite، البحث العربي، المثائل) + أداة سطر أوامر + بناء snapshot من بيانات حقيقية.
الواجهة (Tauri 2) لسه — مستنية المرجع البصري.

## التشغيل

```bash
cargo build --release

# 1) نزّل البيانات (مش متخزنة في الريبو)
curl -L -o data/eg_drugs.sqlite https://raw.githubusercontent.com/mahmoudfalous/eg-drugs/main/data/eg_drugs.sqlite
curl -L -o data/karem.csv      https://raw.githubusercontent.com/karem505/egyptian-drug-database/main/data/egyptian-drugs.csv

# 2) ابني الـ snapshot
./target/release/index build --source data/eg_drugs.sqlite --karem data/karem.csv --out data/snapshot.db

# 3) اسأل
./target/release/index search "اوجمنتين"
./target/release/index search "concor 10mg" --json
./target/release/index similars 2973 --limit 5
./target/release/index stats
```

## اللي شغال

- **تطبيع عربي للبحث:** همزات (أ/إ/آ/ٱ/ا)، ة/ه، ى/ي، ؤ/و، ئ/ي، تشكيل وتطويل، أرقام عربية-هندية، و«ال» التعريف.
- **FTS5** ببادئة لكل كلمة (`كونكور*`)، مع fallback بحث جزئي.
- **استخراج التركيز والعلبة** من الاسم (`concor 10mg 30 f.c. tablets` → 10 mg، 30).
- **المثائل:** نفس المادة الفعالة، نفس التركيز الأول، والأرخص أولًا.
- **كل الأسعار في جدول منفصل** فيه المصدر وتاريخ التغيير.

## الأرقام (28 ديسمبر 2026)

27,617 صنف · 27,616 بسعر · 21,777 بتركيز مستخرج · 26,561 بتصنيف · 10,900 بباركود · البحث ~10ms.

## البيانات والإسناد

- **eg-drugs** (mahmoudfalous) — داتا CC BY 4.0، كود MIT.
- **karem505/egyptian-drug-database** — CC0 (بيضيف التصنيف وطريقة الاستخدام).

الأسعار استرشادية، ومصدرها مذكور مع كل سطر.

## الترخيص

MIT للكود.
