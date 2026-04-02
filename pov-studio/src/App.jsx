import { useState, useEffect, useRef } from "react";

// --- CONFIG ---
const API_BASE = ""; // Empty = same origin when deployed

// --- IndexedDB wrapper ---
const IDB = {
  _db: null,
  open() {
    return new Promise((res, rej) => {
      if (this._db) return res(this._db);
      const r = indexedDB.open("pov_studio", 3);
      r.onupgradeneeded = (e) => {
        const db = e.target.result;
        if (!db.objectStoreNames.contains("articles")) {
          const s = db.createObjectStore("articles", { keyPath: "id" });
          s.createIndex("updated", "updatedAt");
        }
        if (!db.objectStoreNames.contains("settings")) {
          db.createObjectStore("settings", { keyPath: "key" });
        }
      };
      r.onsuccess = (e) => { this._db = e.target.result; res(this._db); };
      r.onerror = (e) => rej(e.target.error);
    });
  },
  async tx(store, mode = "readonly") {
    const db = await this.open();
    return db.transaction(store, mode).objectStore(store);
  },
  async get(store, key) {
    const s = await this.tx(store);
    return new Promise((res, rej) => {
      const r = s.get(key); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error);
    });
  },
  async getAll(store) {
    const s = await this.tx(store);
    return new Promise((res, rej) => {
      const r = s.getAll(); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error);
    });
  },
  async put(store, val) {
    const s = await this.tx(store, "readwrite");
    return new Promise((res, rej) => {
      const r = s.put(val); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error);
    });
  },
  async del(store, key) {
    const s = await this.tx(store, "readwrite");
    return new Promise((res, rej) => {
      const r = s.delete(key); r.onsuccess = () => res(); r.onerror = () => rej(r.error);
    });
  },
};

// --- Templates ---
const TEMPLATES = [
  { id: "howto", label: "Guide pratique", icon: "\u{1F6E0}", sk: "# [Titre accrocheur]\n\n**TL;DR** \u2014 R\u00e9sum\u00e9.\n\n\u2014\n\n## Pourquoi c'est important\n\n[Contexte]\n\n## \u00c9tape 1\n\n[D\u00e9tail]\n\n> \u{1F4A1} **Conseil** : [Astuce]\n\n## \u00c9tape 2\n\n[D\u00e9tail]\n\n## \u00c9tape 3\n\n[D\u00e9tail]\n\n## Erreurs \u00e0 \u00e9viter\n\n- **Erreur 1**\n- **Erreur 2**\n\n## Conclusion\n\n[CTA]\n\n\u2014\n\n*Votre exp\u00e9rience ? \u{1F447}*" },
  { id: "opinion", label: "Tribune", icon: "\u26A1", sk: "# [Affirmation forte]\n\n**On entend souvent que [id\u00e9e re\u00e7ue].**\n\n\u2014\n\n## Le constat\n\n[Donn\u00e9es]\n\n## Ce qu'on ne dit pas\n\n[Analyse]\n\n> \u00ab [Citation] \u00bb\n\n## Ce que je propose\n\n1. **[Prop 1]**\n2. **[Prop 2]**\n3. **[Prop 3]**\n\n\u2014\n\n*D'accord ? \u{1F447}*" },
  { id: "case", label: "\u00c9tude de cas", icon: "\u{1F52C}", sk: "# Comment [X] a [r\u00e9sultat]\n\n**Secteur** : [Y] | **R\u00e9sultat** : [Z]\n\n\u2014\n\n## Contexte\n\n[Situation]\n\n## Solution\n\n### Diagnostic\n### Strat\u00e9gie\n### Ex\u00e9cution\n\n## R\u00e9sultats\n\n| M\u00e9trique | Avant | Apr\u00e8s |\n|----------|-------|-------|\n| KPI | X | Y |\n\n\u2014\n\n*Transformation similaire ? \u{1F4AC}*" },
  { id: "list", label: "Listicle", icon: "\u{1F4CB}", sk: "# [N] le\u00e7ons sur [sujet]\n\nVoici les enseignements.\n\n\u2014\n\n## 1. [Point]\n\n[D\u00e9veloppement]\n\n> \u{1F4A1} **En pratique** : [Application]\n\n## 2. [Point]\n\n[D\u00e9veloppement]\n\n## 3. [Point]\n\n[D\u00e9veloppement]\n\n\u2014\n\n*\u267B\uFE0F Partagez.*" },
  { id: "story", label: "Storytelling", icon: "\u{1F4D6}", sk: "# [Titre \u00e9motionnel]\n\n*Quelque chose a chang\u00e9 ma vision.*\n\n\u2014\n\n## Le d\u00e9but\n\n[D\u00e9cor]\n\n## Le tournant\n\n> J'ai compris que [insight].\n\n## La transformation\n\n[R\u00e9solution]\n\n## Le\u00e7ons\n\n**1** : [Phrase forte]\n**2** : [Phrase forte]\n\n\u2014\n\n*Votre histoire ? \u{1F447}*" },
  { id: "itw", label: "Interview", icon: "\u{1F399}", sk: "# [Nom] : \u00ab [Citation] \u00bb\n\n\u2014\n\n## Sur [th\u00e8me]\n\n**Q : [Question]**\n\n[R\u00e9ponse]\n\n> \u00ab [Citation directe] \u00bb\n\n## Conseil final\n\n[P\u00e9pite]\n\n\u2014\n\n*Qui interviewer ? \u{1F4AC}*" },
];

// --- Utils ---
const wc = (t) => (t.trim() ? t.trim().split(/\s+/).length : 0);
const rt = (t) => { const m = Math.ceil(wc(t) / 200); return m < 1 ? "<1" : `${m}`; };
const hcnt = (t) => (t.match(/^#{1,3} /gm) || []).length;
const lcnt = (t) => (t.match(/\[.+?\]\(.+?\)/g) || []).length;
const uid = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 7);

const seoCalc = (c) => {
  let s = 0; const w = wc(c);
  if (w >= 800 && w <= 2500) s += 25; else if (w >= 500) s += 15; else if (w >= 200) s += 5;
  if (hcnt(c) >= 3) s += 20; else if (hcnt(c) >= 1) s += 10;
  if (c.includes("**")) s += 10; if (c.includes("> ")) s += 10;
  if (/^# .+/m.test(c)) s += 15; if (c.includes("![")) s += 10;
  if (lcnt(c) === 0 && w > 100) s += 10; else if (lcnt(c) <= 2) s += 5;
  return Math.min(s, 100);
};
const scCol = (s) => (s >= 70 ? "#5CB67A" : s >= 40 ? "#E0A526" : "#E8453C");

const md2html = (md) => {
  if (!md) return "";
  return md
    .replace(/^### (.+)$/gm, "<h3>$1</h3>")
    .replace(/^## (.+)$/gm, "<h2>$1</h2>")
    .replace(/^# (.+)$/gm, "<h1>$1</h1>")
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/\*(.+?)\*/g, "<em>$1</em>")
    .replace(/^> (.+)$/gm, "<blockquote>$1</blockquote>")
    .replace(/^---$/gm, "<hr/>")
    .replace(/^\u2014$/gm, "<hr/>")
    .replace(/^- (.+)$/gm, "<li>$1</li>")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '<div class="img-ph">\u{1F5BC} $1</div>')
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2">$1</a>')
    .replace(/((<li>.+<\/li>\n?)+)/g, "<ul>$1</ul>");
};

// --- BRAND ---
const B = {
  bg: "#0B0D12", s: "rgba(245,240,232,0.03)", s2: "rgba(245,240,232,0.06)",
  b: "rgba(245,240,232,0.07)", bh: "rgba(232,69,60,0.35)",
  p: "#E8453C", pg: "rgba(232,69,60,0.12)", g: "#C4A265",
  c: "#F5F0E8", t: "rgba(245,240,232,0.40)", d: "rgba(245,240,232,0.20)",
  ok: "#5CB67A", w: "#E0A526", li: "#0A66C2",
};

function PovLogo({ size = 26 }) {
  return (
    <svg width={size * 2.8} height={size} viewBox="0 0 112 40" fill="none">
      <rect width="40" height="40" rx="8" fill={B.p} />
      <text x="20" y="27" textAnchor="middle" fontFamily="Georgia,serif" fontWeight="700" fontSize="22" fill="#fff">P</text>
      <text x="52" y="30" fontFamily="Georgia,serif" fontWeight="700" fontSize="28" fill={B.c} letterSpacing="-1">OV</text>
    </svg>
  );
}

function LinkedInIcon() {
  return <svg width="18" height="18" viewBox="0 0 24 24" fill="#fff"><path d="M20.447 20.452h-3.554v-5.569c0-1.328-.027-3.037-1.852-3.037-1.853 0-2.136 1.445-2.136 2.939v5.667H9.351V9h3.414v1.561h.046c.477-.9 1.637-1.85 3.37-1.85 3.601 0 4.267 2.37 4.267 5.455v6.286zM5.337 7.433a2.062 2.062 0 01-2.063-2.065 2.064 2.064 0 112.063 2.065zm1.782 13.019H3.555V9h3.564v11.452zM22.225 0H1.771C.792 0 0 .774 0 1.729v20.542C0 23.227.792 24 1.771 24h20.451C23.2 24 24 23.227 24 22.271V1.729C24 .774 23.2 0 22.222 0h.003z" /></svg>;
}

// --- CSS ---
const css = `@import url('https://fonts.googleapis.com/css2?family=Cormorant+Garamond:ital,wght@0,400;0,600;0,700;1,400&family=Outfit:wght@300;400;500;600;700&family=JetBrains+Mono:wght@400;600&display=swap'); *{box-sizing:border-box;margin:0;padding:0} .grain{position:fixed;inset:0;pointer-events:none;z-index:999;opacity:.018;background-image:url("data:image/svg+xml,%3Csvg viewBox='0 0 256 256' xmlns='http://www.w3.org/2000/svg'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.8' numOctaves='4' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E")} .glow{position:absolute;top:-160px;left:50%;transform:translateX(-50%);width:500px;height:350px;background:radial-gradient(ellipse,${B.pg} 0%,transparent 70%);pointer-events:none} .pv{background:#FDFBF7;border-radius:12px;padding:36px 40px;color:#1a1a1a;font-family:'Cormorant Garamond',Georgia,serif;font-size:18px;line-height:1.85;max-height:520px;overflow-y:auto} .pv h1{font-family:'Cormorant Garamond',Georgia,serif;font-size:30px;font-weight:700;margin:0 0 8px;line-height:1.2;color:#0a0a0a} .pv h2{font-family:'Cormorant Garamond',Georgia,serif;font-size:22px;font-weight:600;margin:28px 0 10px;border-bottom:1px solid #eee;padding-bottom:6px} .pv h3{font-size:17px;font-weight:600;margin:20px 0 6px;color:#333} .pv strong{font-weight:700;color:#0a0a0a}.pv em{color:#444} .pv blockquote{border-left:3px solid ${B.p};margin:16px 0;padding:10px 18px;background:#FDF5F4;color:#5a1a17;font-style:italic;border-radius:0 8px 8px 0} .pv hr{border:none;border-top:1px solid #e8e0d4;margin:24px 0} .pv ul{margin:10px 0 10px 22px}.pv li{margin:5px 0}.pv a{color:${B.p}} .pv .img-ph{background:#F5F0E8;border:2px dashed #d4c9b8;border-radius:8px;padding:28px;text-align:center;color:#8a7a68;margin:16px 0;font-size:13px} @keyframes fadeUp{from{opacity:0;transform:translateY(8px)}to{opacity:1;transform:translateY(0)}}.fu{animation:fadeUp .25s ease-out}`;

// --- Styles ---
const st = {
  btn: { padding: "10px 22px", borderRadius: 10, border: "none", background: B.p, color: "#fff", fontWeight: 600, fontSize: 13, cursor: "pointer", fontFamily: "'Outfit',system-ui", display: "inline-flex", alignItems: "center", gap: 7, transition: "all .2s" },
  btnLi: { padding: "14px 28px", borderRadius: 12, border: "none", background: B.li, color: "#fff", fontWeight: 600, fontSize: 14, cursor: "pointer", fontFamily: "'Outfit',system-ui", display: "inline-flex", alignItems: "center", gap: 10, width: "100%", justifyContent: "center", transition: "all .2s" },
  btnG: { padding: "9px 16px", borderRadius: 10, border: `1px solid ${B.b}`, background: "transparent", color: B.t, fontWeight: 500, fontSize: 12, cursor: "pointer", fontFamily: "'Outfit',system-ui", transition: "all .15s" },
  btnS: { padding: "6px 12px", borderRadius: 7, border: `1px solid ${B.b}`, background: "transparent", color: B.d, fontSize: 11, cursor: "pointer", fontFamily: "'Outfit',system-ui" },
  tab: (active) => ({ padding: "10px 18px", border: "none", background: "transparent", color: active ? B.p : B.d, fontSize: 12, fontWeight: 600, cursor: "pointer", borderBottom: `2px solid ${active ? B.p : "transparent"}`, fontFamily: "'Outfit',system-ui", letterSpacing: .5, textTransform: "uppercase", whiteSpace: "nowrap", transition: "all .2s" }),
  card: { background: B.s, border: `1px solid ${B.b}`, borderRadius: 11, padding: 16, cursor: "pointer", transition: "all .2s" },
  metric: { background: B.s, border: `1px solid ${B.b}`, borderRadius: 11, padding: 16 },
  mono: { fontFamily: "'JetBrains Mono',monospace" },
  serif: { fontFamily: "'Cormorant Garamond',Georgia,serif" },
};

// --- MAIN APP ---
export default function App() {
  const [user, setUser] = useState(null);
  const [booting, setBooting] = useState(true);
  const [tab, setTab] = useState("write");
  const [content, setContent] = useState("");
  const [currentId, setCurrentId] = useState(null);
  const [saved, setSaved] = useState([]);
  const [showStructs, setShowStructs] = useState(false);
  const [showMenu, setShowMenu] = useState(false);
  const [copied, setCopied] = useState(false);
  const [toastMsg, setToastMsg] = useState(null);
  const [online, setOnline] = useState(true);
  const edRef = useRef(null);

  const toast = (msg) => { setToastMsg(msg); setTimeout(() => setToastMsg(null), 2000); };
  const score = seoCalc(content);
  const sc = scCol(score);

  // --- Boot: restore session ---
  useEffect(() => {
    (async () => {
      try {
        const hash = window.location.hash.slice(1);
        if (hash) {
          const params = new URLSearchParams(hash);
          const token = params.get("token");
          const profileStr = params.get("profile");
          if (token && profileStr) {
            const profile = JSON.parse(decodeURIComponent(profileStr));
            await IDB.put("settings", { key: "session", token, profile, loginAt: new Date().toISOString() });
            setUser({ token, profile });
            window.history.replaceState(null, "", window.location.pathname);
          }
          if (params.get("logged_out")) {
            try { await IDB.del("settings", "session"); } catch (_) {}
          }
        }

        if (!user) {
          const stored = await IDB.get("settings", "session").catch(() => null);
          if (stored) setUser(stored);
        }

        const articles = await IDB.getAll("articles").catch(() => []);
        setSaved(articles.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)));
      } catch (e) { console.error("Boot error:", e); }
      setBooting(false);
    })();
    const on = () => setOnline(true);
    const off = () => setOnline(false);
    window.addEventListener("online", on);
    window.addEventListener("offline", off);
    return () => { window.removeEventListener("online", on); window.removeEventListener("offline", off); };
  }, []);

  // --- Auto-save ---
  useEffect(() => {
    const interval = setInterval(() => {
      if (content.trim() && currentId) saveArticle(true);
    }, 30000);
    return () => clearInterval(interval);
  }, [content, currentId]);

  // --- Keyboard shortcuts ---
  useEffect(() => {
    const handler = (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "s") { e.preventDefault(); if (content.trim()) saveArticle(); }
      if ((e.metaKey || e.ctrlKey) && e.key === "e") { e.preventDefault(); setTab(t => t === "preview" ? "write" : "preview"); }
    };
    document.addEventListener("keydown", handler);
    return () => document.removeEventListener("keydown", handler);
  }, [content, currentId]);

  const refreshSaved = async () => {
    const all = await IDB.getAll("articles").catch(() => []);
    setSaved(all.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)));
  };

  const saveArticle = async (silent = false) => {
    const id = currentId || uid();
    const now = new Date().toISOString();
    const title = content.match(/^#\s+(.+)$/m)?.[1] || "Sans titre";
    const existing = currentId ? await IDB.get("articles", id).catch(() => null) : null;
    await IDB.put("articles", { id, title, content, seoScore: seoCalc(content), wordCount: wc(content), status: "draft", updatedAt: now, createdAt: existing?.createdAt || now, authorId: user?.profile?.id || "local" });
    setCurrentId(id);
    await refreshSaved();
    if (!silent) toast("\u2713 Sauvegard\u00e9");
  };

  const loadArticle = async (id) => {
    const a = await IDB.get("articles", id);
    if (a) { setContent(a.content); setCurrentId(a.id); setTab("write"); }
  };

  const deleteArticle = async (id) => {
    await IDB.del("articles", id);
    if (currentId === id) { setCurrentId(null); setContent(""); }
    await refreshSaved();
    toast("Supprim\u00e9");
  };

  const newArticle = () => { setContent(""); setCurrentId(null); setTab("write"); };

  const copyContent = async () => {
    try { await navigator.clipboard.writeText(content); } catch (_) {}
    setCopied(true); setTimeout(() => setCopied(false), 1500);
  };

  const exportAll = () => {
    const blob = new Blob([JSON.stringify(saved, null, 2)], { type: "application/json" });
    const a = document.createElement("a"); a.href = URL.createObjectURL(blob);
    a.download = `pov-${new Date().toISOString().slice(0, 10)}.json`; a.click();
    toast("Export\u00e9");
  };

  const importData = () => {
    const input = document.createElement("input"); input.type = "file"; input.accept = ".json";
    input.onchange = async (e) => {
      const file = e.target.files[0]; if (!file) return;
      const data = JSON.parse(await file.text());
      for (const a of data) await IDB.put("articles", a);
      await refreshSaved(); toast(`${data.length} import\u00e9s`);
    }; input.click();
  };

  const guestLogin = async () => {
    const profile = { id: "local", name: "Invit\u00e9", email: "", picture: "" };
    await IDB.put("settings", { key: "session", token: "local", profile, loginAt: new Date().toISOString() });
    setUser({ token: "local", profile });
  };

  const logout = async () => {
    try { await IDB.del("settings", "session"); } catch (_) {}
    setUser(null); setShowMenu(false);
  };

  const insertMd = (before, after = "") => {
    const el = edRef.current; if (!el) return;
    const start = el.selectionStart, end = el.selectionEnd;
    const sel = content.substring(start, end);
    const newContent = content.substring(0, start) + before + (sel || "texte") + after + content.substring(end);
    setContent(newContent);
    setTimeout(() => { el.focus(); el.selectionStart = start + before.length; el.selectionEnd = start + before.length + (sel || "texte").length; }, 10);
  };

  // --- LOADING ---
  if (booting) return (
    <div style={{ minHeight: "100vh", background: B.bg, display: "flex", alignItems: "center", justifyContent: "center" }}>
      <style>{css}</style>
      <div style={{ color: B.t, fontSize: 14, fontFamily: "'Outfit',system-ui" }}>Chargement…</div>
    </div>
  );

  // --- LOGIN ---
  if (!user) return (
    <div style={{ minHeight: "100vh", background: B.bg, display: "flex", alignItems: "center", justifyContent: "center", fontFamily: "'Outfit',system-ui", color: B.c }}>
      <style>{css}</style>
      <div className="grain" />
      <div style={{ width: "100%", maxWidth: 380, padding: "0 20px", textAlign: "center", position: "relative" }}>
        <div className="glow" />
        <div style={{ marginBottom: 28 }}><PovLogo size={32} /></div>
        <h1 style={{ ...st.serif, fontSize: 32, fontWeight: 700, marginBottom: 6, letterSpacing: -.5 }}>Article Studio</h1>
        <p style={{ color: B.t, fontSize: 13, marginBottom: 36, lineHeight: 1.6 }}>
          R&eacute;digez des articles LinkedIn percutants.<br />100% offline apr&egrave;s connexion.
        </p>

        <div style={{ background: B.s, border: `1px solid ${B.b}`, borderRadius: 16, padding: "32px 28px" }}>
          <button style={st.btnLi} onClick={() => window.location.href = API_BASE + "/auth/linkedin"}>
            <LinkedInIcon /> Se connecter avec LinkedIn
          </button>

          <div style={{ display: "flex", alignItems: "center", gap: 12, margin: "20px 0" }}>
            <div style={{ flex: 1, height: 1, background: B.b }} />
            <span style={{ fontSize: 11, color: B.d, textTransform: "uppercase", letterSpacing: 1, ...st.mono }}>ou</span>
            <div style={{ flex: 1, height: 1, background: B.b }} />
          </div>

          <button style={{ ...st.btnG, width: "100%", padding: 12, justifyContent: "center", display: "flex" }} onClick={guestLogin}>
            Continuer en invit&eacute;
          </button>

          <p style={{ fontSize: 11, color: B.d, marginTop: 16, lineHeight: 1.6 }}>
            LinkedIn personnalise l'aper&ccedil;u avec votre nom et photo. Invit&eacute; = 100% local.
          </p>
        </div>

        <p style={{ fontSize: 10, color: B.d, marginTop: 24, ...st.mono, letterSpacing: .5 }}>
          People of Verso &copy; {new Date().getFullYear()}
        </p>
      </div>
    </div>
  );

  // --- MAIN APP ---
  const u = user.profile || {};
  const words = wc(content); const reading = rt(content);
  const headings = hcnt(content); const links = lcnt(content);

  return (
    <div style={{ minHeight: "100vh", background: B.bg, fontFamily: "'Outfit',system-ui", color: B.c }}>
      <style>{css}</style>
      <div className="grain" />

      <div style={{ maxWidth: 860, margin: "0 auto", padding: "20px 16px", position: "relative" }}>
        <div className="glow" style={{ top: -200 }} />

        {/* TOPBAR */}
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 20, flexWrap: "wrap", gap: 10, position: "relative" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <PovLogo size={24} />
            <span style={{ fontSize: 9, ...st.mono, color: B.d, letterSpacing: 1.5, textTransform: "uppercase" }}>Studio</span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span style={{ ...st.mono, fontSize: 10, color: B.d }}>{words} mots &middot; &#9201;{reading}m</span>
            <div style={{ display: "flex", alignItems: "center", gap: 4, padding: "3px 10px", borderRadius: 7, background: `${sc}18`, border: `1px solid ${sc}30` }}>
              <div style={{ width: 6, height: 6, borderRadius: "50%", background: sc }} />
              <span style={{ ...st.mono, fontSize: 10, fontWeight: 700, color: sc }}>{score}</span>
            </div>
            <div style={{ position: "relative" }}>
              <div style={{ cursor: "pointer" }} onClick={() => setShowMenu(!showMenu)}>
                {u.picture ? (
                  <img src={u.picture} style={{ width: 34, height: 34, borderRadius: 8, objectFit: "cover" }} alt="" />
                ) : (
                  <div style={{ width: 34, height: 34, borderRadius: 8, background: B.p, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 14, fontWeight: 700, color: "#fff", ...st.serif }}>
                    {(u.name || "P")[0]}
                  </div>
                )}
              </div>
              {showMenu && (
                <div style={{ position: "absolute", right: 0, top: 42, background: B.bg, border: `1px solid ${B.b}`, borderRadius: 12, padding: "14px 18px", minWidth: 200, zIndex: 100, boxShadow: "0 8px 32px rgba(0,0,0,.5)" }}>
                  <div style={{ fontWeight: 600, fontSize: 13, marginBottom: 2 }}>{u.name || "Invit\u00e9"}</div>
                  <div style={{ fontSize: 11, color: B.d, marginBottom: 12 }}>{u.email || "Mode local"}</div>
                  <div style={{ borderTop: `1px solid ${B.b}`, paddingTop: 10, display: "flex", flexDirection: "column", gap: 6 }}>
                    <button style={st.btnS} onClick={exportAll}>&darr; Exporter</button>
                    <button style={st.btnS} onClick={importData}>&uarr; Importer</button>
                    <button style={{ ...st.btnS, color: B.p }} onClick={logout}>D&eacute;connexion</button>
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>

        {/* TABS */}
        <div style={{ display: "flex", borderBottom: `1px solid ${B.b}`, marginBottom: 20, overflowX: "auto" }}>
          {[["write", "\u270F\uFE0F \u00C9crire"], ["preview", "\u{1F441} Aper\u00E7u"], ["analysis", "\u{1F4CA} Analyse"], ["saved", "\u{1F4C1} Articles"]].map(([id, label]) => (
            <button key={id} style={st.tab(tab === id)} onClick={() => setTab(id)}>
              {label} {id === "saved" && <span style={{ ...st.mono, fontSize: 9, opacity: .4, marginLeft: 4 }}>{saved.length}</span>}
            </button>
          ))}
        </div>

        {/* WRITE */}
        {tab === "write" && (
          <div className="fu">
            <div style={{ display: "flex", gap: 8, marginBottom: 12, flexWrap: "wrap" }}>
              <button style={st.btnG} onClick={() => setShowStructs(!showStructs)}>{showStructs ? "\u2715" : "\u25E7 Structures"}</button>
              <button style={st.btnG} onClick={newArticle}>+ Nouveau</button>
              <div style={{ flex: 1 }} />
              <button style={{ ...st.btn, opacity: content.trim() ? 1 : .3 }} onClick={() => saveArticle()} disabled={!content.trim()}>
                {currentId ? "\u{1F4BE} Sauver" : "\u{1F4BE} Cr\u00E9er"}
              </button>
              <button style={{ ...st.btnG, opacity: content.trim() ? 1 : .3 }} onClick={copyContent} disabled={!content.trim()}>
                {copied ? "\u2713" : "\u{1F4CB}"}
              </button>
            </div>

            {showStructs && (
              <div className="fu" style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill,minmax(160px,1fr))", gap: 8, marginBottom: 12 }}>
                {TEMPLATES.map((t) => (
                  <div key={t.id} style={st.card} onClick={() => { setContent(t.sk); setShowStructs(false); setCurrentId(null); }}>
                    <div style={{ display: "flex", alignItems: "center", gap: 6, marginBottom: 2 }}>
                      <span style={{ fontSize: 14 }}>{t.icon}</span>
                      <span style={{ fontWeight: 600, fontSize: 12 }}>{t.label}</span>
                    </div>
                  </div>
                ))}
              </div>
            )}

            <div style={{ display: "flex", gap: 2, padding: "6px 8px", background: B.s, border: `1px solid ${B.b}`, borderBottom: "none", borderRadius: "12px 12px 0 0", flexWrap: "wrap" }}>
              {[["H1", "\n# ", "\n"], ["H2", "\n## ", "\n"], ["B", "**", "**"], ["I", "*", "*"], ["\u275D", "\n> ", "\n"], ["\u2014", "\n---\n", ""], ["\u2022", "\n- ", "\n"], ["\u{1F5BC}", "![", "](url)"]].map(([label, before, after]) => (
                <button key={label} onClick={() => insertMd(before, after || "")}
                  style={{ padding: "5px 10px", border: "none", background: "rgba(245,240,232,.04)", color: B.t, borderRadius: 5, cursor: "pointer", fontSize: 12, fontFamily: "'Outfit',system-ui", fontWeight: label === "B" ? 700 : 500, fontStyle: label === "I" ? "italic" : "normal" }}>
                  {label}
                </button>
              ))}
            </div>
            <textarea ref={edRef} value={content} onChange={(e) => setContent(e.target.value)}
              placeholder={"R\u00E9digez en Markdown...\n\n# Titre\n## Sous-titre\n\n**gras**, *italique*, > citation"}
              style={{ width: "100%", background: B.s, border: `1px solid ${B.b}`, borderRadius: "0 0 12px 12px", padding: 18, color: B.c, fontSize: 14, fontFamily: "'Outfit',system-ui", lineHeight: 1.85, resize: "vertical", minHeight: 350, outline: "none" }} />
          </div>
        )}

        {/* PREVIEW */}
        {tab === "preview" && (
          <div className="fu">
            <div style={{ background: B.s, border: `1px solid ${B.b}`, borderRadius: 14, overflow: "hidden" }}>
              <div style={{ background: `linear-gradient(135deg,${B.p},#a82e28)`, height: 70, position: "relative" }}>
                <div style={{ position: "absolute", bottom: -18, left: 36 }}>
                  {u.picture ? (
                    <img src={u.picture} style={{ width: 36, height: 36, borderRadius: 8, objectFit: "cover", border: "3px solid #FDFBF7", boxShadow: "0 2px 8px rgba(0,0,0,.15)" }} alt="" />
                  ) : (
                    <div style={{ width: 36, height: 36, borderRadius: 8, background: "#FDFBF7", border: "3px solid #FDFBF7", display: "flex", alignItems: "center", justifyContent: "center", fontSize: 16, fontWeight: 700, color: B.p, ...st.serif, boxShadow: "0 2px 8px rgba(0,0,0,.15)" }}>
                      {(u.name || "P")[0]}
                    </div>
                  )}
                </div>
              </div>
              <div style={{ padding: "28px 40px 8px", borderBottom: "1px solid #e8e0d4", background: "#FDFBF7" }}>
                <span style={{ fontSize: 12, fontWeight: 600, color: "#333" }}>{u.name || "Votre Nom"}</span>
                <span style={{ fontSize: 10, color: "#999", marginLeft: 6 }}>&bull; Maintenant</span>
              </div>
              <div className="pv" style={{ borderRadius: 0 }}
                dangerouslySetInnerHTML={{ __html: md2html(content) || '<p style="color:#b0a898;font-style:italic">R\u00E9digez pour voir l\'aper\u00E7u...</p>' }} />
            </div>
            <div style={{ display: "flex", gap: 8, marginTop: 12 }}>
              <button style={{ ...st.btn, opacity: content.trim() ? 1 : .3 }} onClick={copyContent} disabled={!content.trim()}>
                {copied ? "\u2713 Copi\u00E9" : "\u{1F4CB} Copier"}
              </button>
              <button style={st.btnG} onClick={() => setTab("write")}>&larr; \u00C9diteur</button>
            </div>
          </div>
        )}

        {/* ANALYSIS */}
        {tab === "analysis" && (
          <div className="fu">
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill,minmax(140px,1fr))", gap: 8, marginBottom: 18 }}>
              {[
                { l: "Mots", v: words, t: "1000\u20132000", ok: words >= 800 && words <= 2500 },
                { l: "Lecture", v: reading + "m", t: "5\u201310m", ok: parseInt(reading) >= 4 },
                { l: "H2/H3", v: headings, t: "\u22653", ok: headings >= 3 },
                { l: "Liens", v: links, t: "0\u20132", ok: links <= 2 },
              ].map((m, i) => (
                <div key={i} style={st.metric}>
                  <div style={{ fontSize: 9, color: B.d, fontWeight: 700, textTransform: "uppercase", letterSpacing: 1.5, marginBottom: 4, ...st.mono }}>{m.l}</div>
                  <div style={{ fontSize: 22, fontWeight: 700, ...st.mono, color: m.ok ? B.ok : B.w }}>{m.v}</div>
                  <div style={{ fontSize: 9, color: B.d }}>Cible: {m.t}</div>
                </div>
              ))}
            </div>

            <div style={{ background: B.s, border: `1px solid ${B.b}`, borderRadius: 12, padding: 20, display: "flex", alignItems: "center", gap: 18, marginBottom: 18 }}>
              <div style={{ width: 48, height: 48, borderRadius: "50%", position: "relative", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
                <svg viewBox="0 0 52 52" style={{ position: "absolute", inset: 0, transform: "rotate(-90deg)" }}>
                  <circle cx="26" cy="26" r="22" fill="none" stroke={B.b} strokeWidth="4" />
                  <circle cx="26" cy="26" r="22" fill="none" stroke={sc} strokeWidth="4" strokeDasharray={`${(score / 100) * 138.2} 138.2`} strokeLinecap="round" />
                </svg>
                <span style={{ fontSize: 14, fontWeight: 700, ...st.mono, color: sc }}>{score}</span>
              </div>
              <div>
                <div style={{ fontSize: 15, fontWeight: 700, color: sc, ...st.serif }}>
                  {score >= 70 ? "Excellent" : score >= 40 ? "Correct" : "\u00C0 am\u00E9liorer"}
                </div>
                <p style={{ fontSize: 12, color: B.t, lineHeight: 1.5 }}>
                  {score < 40 ? "Sous-titres, gras, citations. Visez 1000+ mots." : score < 70 ? "Enrichissez citations et images." : "Pr\u00EAt pour LinkedIn !"}
                </p>
              </div>
            </div>

            {[
              [/^# .+/m.test(content), "Titre H1"], [words >= 800, "800+ mots"], [headings >= 3, "3+ sous-titres"],
              [content.includes("**"), "Gras"], [content.includes("> "), "Citation"], [content.includes("!["), "Image"], [links <= 2, "Peu de liens"],
            ].map(([ok, label], i) => (
              <div key={i} style={{ display: "flex", alignItems: "center", gap: 10, padding: "7px 0", borderBottom: `1px solid ${B.b}` }}>
                <span style={{ width: 18, height: 18, borderRadius: 5, background: ok ? `${B.ok}18` : B.s, border: `1px solid ${ok ? `${B.ok}40` : B.b}`, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 10, color: ok ? B.ok : B.d, flexShrink: 0 }}>
                  {ok ? "\u2713" : ""}
                </span>
                <span style={{ fontSize: 12, color: ok ? B.c : B.d }}>{label}</span>
              </div>
            ))}
          </div>
        )}

        {/* SAVED */}
        {tab === "saved" && (
          <div className="fu">
            <div style={{ display: "flex", gap: 8, marginBottom: 14, flexWrap: "wrap" }}>
              <button style={st.btnG} onClick={newArticle}>+ Nouveau</button>
              <div style={{ flex: 1 }} />
              <button style={st.btnS} onClick={exportAll}>&darr; Export</button>
              <button style={st.btnS} onClick={importData}>&uarr; Import</button>
            </div>
            {saved.length === 0 && (
              <div style={{ textAlign: "center", padding: "50px 20px", color: B.d }}>
                <div style={{ fontSize: 36, marginBottom: 10, opacity: .3 }}>{"\u{1F4DD}"}</div>
                <p style={{ fontSize: 13 }}>Aucun article</p>
              </div>
            )}
            {saved.map((a) => {
              const c = scCol(a.seoScore || 0);
              const d = new Date(a.updatedAt).toLocaleDateString("fr-FR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
              return (
                <div key={a.id} onClick={() => loadArticle(a.id)}
                  style={{ display: "flex", alignItems: "center", gap: 12, padding: "12px 16px", background: B.s, border: `1px solid ${B.b}`, borderRadius: 10, marginBottom: 8, cursor: "pointer", transition: "all .15s" }}>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ fontWeight: 600, fontSize: 13, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>{a.title || "Sans titre"}</div>
                    <div style={{ display: "flex", gap: 8, marginTop: 2 }}>
                      <span style={{ ...st.mono, fontSize: 10, color: B.d }}>{a.wordCount || 0} mots</span>
                      <span style={{ ...st.mono, fontSize: 10, color: B.d }}>{d}</span>
                    </div>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 3, padding: "2px 7px", borderRadius: 6, background: `${c}15`, flexShrink: 0 }}>
                    <div style={{ width: 5, height: 5, borderRadius: "50%", background: c }} />
                    <span style={{ ...st.mono, fontSize: 9, fontWeight: 700, color: c }}>{a.seoScore || 0}</span>
                  </div>
                  <button style={{ ...st.btnS, flexShrink: 0, color: B.p, borderColor: "transparent" }}
                    onClick={(e) => { e.stopPropagation(); deleteArticle(a.id); }}>{"\u2715"}</button>
                </div>
              );
            })}
            {saved.length > 0 && (
              <div style={{ textAlign: "center", marginTop: 14, fontSize: 10, color: B.d, ...st.mono }}>
                {saved.length} article{saved.length > 1 ? "s" : ""} &middot; {saved.reduce((s, a) => s + (a.wordCount || 0), 0).toLocaleString()} mots
              </div>
            )}
          </div>
        )}

        {/* FOOTER */}
        <div style={{ textAlign: "center", marginTop: 32, paddingTop: 14, borderTop: `1px solid ${B.b}` }}>
          <p style={{ fontSize: 9, color: B.d, ...st.mono, letterSpacing: .5 }}>
            People of Verso &copy; {new Date().getFullYear()} &middot; 100% Offline &middot; Donn&eacute;es sur votre appareil
          </p>
        </div>
      </div>

      {/* TOAST */}
      {toastMsg && (
        <div style={{ position: "fixed", bottom: 60, left: "50%", transform: "translateX(-50%)", padding: "10px 24px", background: B.s2, border: `1px solid ${B.b}`, borderRadius: 10, fontSize: 13, fontWeight: 500, zIndex: 1000, backdropFilter: "blur(12px)", fontFamily: "'Outfit',system-ui", color: B.c }}>
          {toastMsg}
        </div>
      )}

      {/* ONLINE BADGE */}
      <div style={{ position: "fixed", bottom: 16, right: 16, padding: "7px 14px", borderRadius: 10, fontSize: 10, fontWeight: 600, ...st.mono, zIndex: 998, background: online ? `${B.ok}15` : `${B.w}15`, border: `1px solid ${online ? `${B.ok}30` : `${B.w}30`}`, color: online ? B.ok : B.w }}>
        {online ? "\u25CF Online" : "\u25CC Offline"}
      </div>
    </div>
  );
}
