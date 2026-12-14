import { copyFile, writeFile } from "node:fs/promises";
const out = new URL("./site/",import.meta.url);
await copyFile(new URL("../../LICENSE",import.meta.url),new URL("license.txt",out));
const repo = "https://github.com/JekoDev/UCS";
const release = repo + "/releases";
const tag = "v0.1.0-alpha.1";
const download = release + "/download/" + tag + "/UC-Studio-0.1.0-alpha.1-x64";
const url = "https://www.leafy-paw.com/ucs/";
const github = '<svg aria-hidden="true" viewBox="0 0 24 24"><path fill="currentColor" d="M12 .5a12 12 0 0 0-3.8 23.4c.6.1.8-.3.8-.6v-2.2c-3.3.7-4-1.4-4-1.4-.5-1.4-1.3-1.7-1.3-1.7-1.1-.7.1-.7.1-.7 1.2.1 1.8 1.2 1.8 1.2 1.1 1.9 2.8 1.3 3.5 1 .1-.8.4-1.3.8-1.6-2.7-.3-5.5-1.3-5.5-6a4.7 4.7 0 0 1 1.3-3.2c-.1-.3-.6-1.5.1-3.2 0 0 1-.3 3.3 1.2a11 11 0 0 1 6 0c2.3-1.5 3.3-1.2 3.3-1.2.7 1.7.2 2.9.1 3.2a4.7 4.7 0 0 1 1.3 3.2c0 4.7-2.9 5.7-5.6 6 .5.4.9 1.1.9 2.2v3.2c0 .3.2.7.8.6A12 12 0 0 0 12 .5Z"/></svg>';
const coffee = '<svg aria-hidden="true" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round"><path d="M6 17h28v11a14 14 0 0 1-28 0zM34 19h4a6 6 0 0 1 0 12h-4M13 11c-4-4 3-5 0-9M22 11c-4-4 3-5 0-9M3 43h36"/></svg>';
const traces = [
  "M-4 55H68L134 121H233L285 173H344",
  "M-4 78H61L123 140H220L270 190H320",
  "M-4 155H80L139 214H264",
  "M-4 186H68L120 238H178",
  "M-4 278H226L264 240H308",
  "M-4 300H235L273 262H372",
  "M-4 351H91L121 321H253L276 298H315",
  "M-4 404H138L186 356H308",
  "M-4 427H156L207 376H271L320 425H380",
  "M-4 513H88L156 445H220L244 421H270"
];
function circuit(id){
  return `<svg viewBox="0 0 400 570" preserveAspectRatio="none" fill="none">
  <defs><linearGradient id="${id}"><stop stop-color="#719979" stop-opacity=".12"/><stop offset="1" stop-color="#a8cb8e" stop-opacity=".52"/></linearGradient></defs>
  <g stroke="url(#${id})" stroke-width="1.3">${traces.map(d=>'<path d="'+d+'"/>').join("")}</g>
  ${[[344,173],[320,190],[264,214],[178,238],[308,240],[372,262],[315,298],[308,356],[380,425],[270,421]].map(([x,y],i)=>{
    const active = id==="left"?[1,5,7].includes(i):[0,4,9].includes(i);
    const color=i===4||i===7?"#dbb878":"#b6d59d";
    return `<circle cx="${x}" cy="${y}" r="4" fill="${active?color:"#171e1d"}" stroke="${active?color:"#4c6551"}"/>${active?'<circle cx="'+x+'" cy="'+y+'" r="11" stroke="'+color+'" opacity=".22"/>':""}`;
  }).join("")}</svg>`;
}
for(const lang of ["en","de"]){
 const de=lang==="de", t=(en,ger)=>de?ger:en;
 const brand='<a class="brand" href="#top"><img width="44" height="44" src="ucs.svg" alt="">UC Studio</a>';
 const title="UC Studio · "+t("One source. Three languages.","Ein Code. Drei Zielsprachen.");
 const description=t("Write Unified Code and watch the Python, JavaScript or Rust output change as you type.","Schreib Unified Code und sieh beim Tippen, wie daraus Python, JavaScript oder Rust entsteht.");
 const clips=[
 ["live","live","0:09",t("Live preview","Live-Vorschau"),t("Change a threshold and a string. Python updates before the file is saved.","Ein Grenzwert und ein Text ändern sich. Python zieht schon vor dem Speichern mit.")],
 ["targets","targets","0:09",t("Switch languages","Zielsprache wechseln"),t("Compare the same function in Python, JavaScript and Rust.","Vergleiche dieselbe Funktion in Python, JavaScript und Rust.")],
 ["database","schema","0:10",t("SQLite export","SQLite-Export"),t("Inspect the SQL tables and the Python adapter before creating files.","Prüfe die Tabellen und den Python-Adapter vor dem Export.")]];
 const faq=[
 [t("What is Unified Code?","Was ist Unified Code?"),t("UC is a statically typed programming language. UC Studio puts your source and generated code side by side. The compiler runs locally.","UC ist eine statisch typisierte Programmiersprache. UC Studio zeigt deinen Quelltext und die Ausgabe nebeneinander. Der Compiler läuft lokal.")],
 [t("Does editing change my files?","Werden meine Dateien sofort geändert?"),t("Live split previews unsaved edits. Generate files writes the output. Automatic generation is optional.","Live split zeigt auch ungespeicherte Änderungen. Generate files schreibt die Ausgabe. Die automatische Generierung ist optional.")],
 [t("Which projects can I build?","Welche Projekte kann ich erstellen?"),t("Generate Python, JavaScript and Rust programs. Python projects also support Flask and FastAPI starters, a debugger and an optional SQLite adapter.","Du kannst Programme für Python, JavaScript und Rust erzeugen. Für Python gibt es zusätzlich Flask- und FastAPI-Vorlagen, einen Debugger und einen optionalen SQLite-Adapter.")],
 [t("Can I download UC Studio?","Kann ich UC Studio herunterladen?"),`${t("Yes. UC Studio 0.1.0 Alpha 1 is available for Windows x64. Sign in with a GitHub account that has access to JekoDev/UCS.","Ja. UC Studio 0.1.0 Alpha 1 gibt es für Windows x64. Melde dich mit einem GitHub-Konto an, das Zugriff auf JekoDev/UCS hat.")}</p>
<div class="downloads"><a href="${download}.msi">${t("Windows installer","Windows-Installer")} ↓</a><a href="${download}-portable.zip">${t("Portable ZIP","Portables ZIP")} ↓</a></div>
<p>${t("Both builds are unsigned. For the portable version, extract the entire ZIP and run","Beide Pakete sind unsigniert. Für die portable Version entpacke das gesamte ZIP und starte")} <code>uc-studio.exe</code>.</p>
<p><a href="${release}/tag/${tag}">${t("Release notes and checksums","Versionshinweise und Prüfsummen")} ↗</a>`]];
 const canonical=url+(de?"de.html":"");
 await writeFile(new URL(de?"de.html":"index.html",out),`<!doctype html>
<html lang="${lang}"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title><meta name="description" content="${description}"><meta name="theme-color" content="#101515">
<link rel="canonical" href="${canonical}"><link rel="alternate" hreflang="en" href="${url}"><link rel="alternate" hreflang="de" href="${url}de.html">
<meta property="og:type" content="website"><meta property="og:title" content="${title}"><meta property="og:description" content="${description}"><meta property="og:url" content="${canonical}"><meta property="og:image" content="${url}share-${lang}.png">
<meta name="twitter:card" content="summary_large_image"><link rel="icon" href="ucs.svg"><link rel="stylesheet" href="style.css"><script defer src="demos.js"></script>
</head><body id="top">
<div class="board" aria-hidden="true">${circuit("left")}${circuit("right")}</div>
<header>${brand}<nav><a href="#overview">${t("Overview","Überblick")}</a><a href="#demo">Demos</a><a href="#faq">FAQ</a><a href="#support">Support</a></nav>
<div class="tools"><a class="lang" lang="${t("de","en")}" href="${t("de.html","index.html")}">${t("DE","EN")}</a>
<a class="git" href="${repo}" title="${t("Private repository","Privates Repository")}">${github} GitHub ↗</a></div></header>
<main><section class="intro">
<div class="eyebrow"><b></b>${t("Private alpha","Private Alpha")} · Windows x64</div>
<h1>${t("One source.","Ein Code.")}<br><em>${t("Three languages.","Drei Zielsprachen.")}</em></h1>
<p>${description}</p>
<div class="actions"><a class="primary" href="#demo"><svg viewBox="0 0 20 20" aria-hidden="true"><path fill="currentColor" d="M5 2v16l13-8z"/></svg>${t("Watch demos","Demos ansehen")}</a>
<a href="${repo}">${github}${t("View on GitHub","Auf GitHub")} ↗</a></div>
</section>
<figure id="overview"><a href="overview.png"><img src="overview.png" width="1536" height="864" fetchpriority="high" alt="${t("UC model and generated Python side by side in UC Studio","UC-Modell und generierter Python-Code nebeneinander in UC Studio")}"></a></figure>
<section id="demo"><small>${t("Studio test recordings","Testaufnahmen aus UC Studio")}</small><h2>${t("From edit to export.","Vom Tippen zum Export.")}</h2>
<div class="showcase"><div class="choices">${clips.map(([clip,poster,time,name,desc],i)=>`<a href="${clip}.mp4" data-poster="${poster}.png" ${i===0?'aria-current="true"':""}><span>${time}</span><strong>${name}</strong><p>${desc}</p></a>`).join("")}</div>
<figure><video src="live.mp4" poster="live.png" controls playsinline preload="none" aria-label="${clips[0][3]}"></video></figure></div>
<div class="links"><span>Screenshots</span><a href="live.png">Python ↗</a><a href="targets.png">JavaScript ↗</a><a href="schema.png">SQLite ↗</a><a href="adapter.png">${t("Python adapter","Python-Adapter")} ↗</a></div></section>
<section id="faq"><div><small>FAQ</small><h2>${t("Good to know.","Gut zu wissen.")}</h2></div>
<div>${faq.map(([q,a],i)=>`<details${i===faq.length-1?' id="download" open':""}><summary>${q}</summary><p>${a}</p></details>`).join("")}</div></section>
<section id="support"><div><small>Support</small><h2>${t("Buy me a coffee","Spendier mir einen Kaffee")}</h2><p>${t("If UC Studio helps you, you can support development with a coffee. Every contribution is voluntary.","Wenn dir UC Studio hilft, kannst du die Entwicklung mit einem Kaffee unterstützen. Jeder Beitrag ist freiwillig.")}</p></div>
<div class="coffee">${coffee}<a href="https://buymeacoffee.com/leafypaw" rel="noopener noreferrer">${t("Buy me a coffee","Kaffee spendieren")} ↗</a><span>LeafyPaw</span></div></section>
</main><footer>${brand}<a href="license.txt">${t("MIT License","MIT-Lizenz")}</a><a href="https://www.leafy-paw.com/">LeafyPaw ↗</a><a href="#top">${t("Back to top","Nach oben")} ↑</a></footer>
</body></html>\n`);
}
await writeFile(new URL("sitemap.xml",out),`<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>${url}</loc></url><url><loc>${url}de.html</loc></url></urlset>\n`);

