(() => {
  "use strict";

  const RELEASE_BASE = "https://github.com/Lott-Campuzano/wrench/releases/latest/download/";
  const THEME_KEY = "wrench:theme";

  const SYSTEMS = {
    windows: {
      label: "Windows",
      file: "wrench-installer-windows-x86_64.exe",
      command: ".\\wrench-installer-windows-x86_64.exe",
    },
    linux: {
      label: "Linux",
      file: "wrench-installer-linux-x86_64",
      command: `curl -fL -O ${RELEASE_BASE}wrench-installer-linux-x86_64
chmod +x wrench-installer-linux-x86_64
./wrench-installer-linux-x86_64`,
    },
    "macos-arm": {
      label: "macOS Apple silicon",
      file: "wrench-installer-macos-aarch64",
      command: `curl -fL -O ${RELEASE_BASE}wrench-installer-macos-aarch64
xattr -d com.apple.quarantine ./wrench-installer-macos-aarch64 2>/dev/null || true
chmod +x wrench-installer-macos-aarch64
./wrench-installer-macos-aarch64`,
    },
    "macos-intel": {
      label: "macOS Intel",
      file: "wrench-installer-macos-x86_64",
      command: `curl -fL -O ${RELEASE_BASE}wrench-installer-macos-x86_64
xattr -d com.apple.quarantine ./wrench-installer-macos-x86_64 2>/dev/null || true
chmod +x wrench-installer-macos-x86_64
./wrench-installer-macos-x86_64`,
    },
  };

  const PREVIEWS = {
    doctor: `$ wrench doctor
[ok] registry: 5 recetas auditadas (schema.json)
[ok] policy:   pnpm obligatorio (npm/yarn/bun bloqueados)
[ok] tls:      rustls (sin dependencia OpenSSL)
[ok] sources:  apt · pacman · brew · choco`,
    list: `$ wrench list
nombre          descripcion                          estado
-------------------------------------------------------------
astro-base      Sitio estatico con Astro + pnpm      auditada
react-vite      SPA React + Vite + pnpm              auditada
rust-cli        Plantilla binaria en Rust            auditada
python-uv       Entorno Python reproducible          auditada
node-ts         Servicio TypeScript + pnpm           auditada`,
    install: `$ wrench pkg install jq --source apt --dry-run
plan:
  backend: native (apt)
  source:  apt / stable
  target:  jq
  shell:   none (Command::new arg list)`,
    uninstall: `$ wrench self uninstall --dry-run
plan de desinstalacion:
  [rm] binario wrench (si fue creado por Wrench)
  [rm] lineas de PATH en .bashrc/.zshrc/config.fish
  [rm] state.json, install.json, datos y cache
  [keep] instalador descargado y ~/.local/bin`,
  };

  // Theme toggle (Catppuccin Mocha <-> Latte)
  const root = document.documentElement;
  const themeToggle = document.getElementById("theme-toggle");
  const themeLabel = document.getElementById("theme-label");
  const themeColor = document.getElementById("theme-color");

  function applyTheme(theme) {
    const next = theme === "latte" ? "latte" : "mocha";
    root.dataset.theme = next;
    if (themeLabel) themeLabel.textContent = next.toUpperCase();
    if (themeToggle) themeToggle.setAttribute("aria-pressed", String(next === "latte"));
    if (themeColor) themeColor.setAttribute("content", next === "latte" ? "#eff1f5" : "#1e1e2e");
    try { localStorage.setItem(THEME_KEY, next); } catch {}
  }

  applyTheme(root.dataset.theme || "mocha");
  if (themeToggle) {
    themeToggle.addEventListener("click", () => {
      applyTheme(root.dataset.theme === "latte" ? "mocha" : "latte");
    });
  }

  // Interactive TUI preview tabs
  const previewTabs = Array.from(document.querySelectorAll(".tui-tab"));
  const previewOut = document.querySelector("#tui-preview-out code");
  previewTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const key = tab.dataset.preview;
      if (!PREVIEWS[key] || !previewOut) return;
      previewTabs.forEach((t) => {
        const active = t === tab;
        t.classList.toggle("is-active", active);
        t.setAttribute("aria-selected", String(active));
      });
      previewOut.textContent = PREVIEWS[key];
    });
  });

  // OS selector
  const ticket = document.querySelector(".ticket");
  const osButtons = Array.from(document.querySelectorAll(".os-btn"));
  const fileName = document.getElementById("file-name");
  const downloadLink = document.getElementById("download-link");
  const heroCommand = document.getElementById("hero-cmd");
  const heroCopyButton = document.querySelector('[data-copy-target="hero-cmd"]');

  function detectSystem() {
    const ua = navigator.userAgent || "";
    const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    if (/win/i.test(platform) || /windows/i.test(ua)) return "windows";
    if (/mac/i.test(platform) || /mac os x/i.test(ua)) return "macos-arm";
    if (/linux|x11|cros/i.test(platform) || /linux|x11|cros/i.test(ua)) return "linux";
    return "windows";
  }

  function selectSystem(key, animate) {
    const system = SYSTEMS[key];
    if (!system || !fileName || !downloadLink || !heroCommand) return;
    osButtons.forEach((btn) => {
      btn.setAttribute("aria-pressed", btn.dataset.os === key ? "true" : "false");
    });
    fileName.textContent = system.file;
    downloadLink.href = RELEASE_BASE + system.file;
    downloadLink.setAttribute("aria-label", "Descargar " + system.file + " para " + system.label);
    heroCommand.textContent = system.command;
    if (heroCopyButton) {
      heroCopyButton.dataset.copyLabel = "Copiar comando de instalación para " + system.label;
      if (!heroCopyButton.dataset.copied) {
        heroCopyButton.setAttribute("aria-label", heroCopyButton.dataset.copyLabel);
      }
    }
    if (animate && ticket && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      ticket.classList.add("is-swapping");
      window.setTimeout(() => ticket.classList.remove("is-swapping"), 220);
    }
  }

  if (osButtons.length) {
    osButtons.forEach((btn) => btn.addEventListener("click", () => selectSystem(btn.dataset.os, true)));
    selectSystem(detectSystem(), false);
  }

  // Copy buttons
  const copyButtons = Array.from(document.querySelectorAll(".copy-btn"));
  const resetTimers = new WeakMap();

  function legacyCopy(text) {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.top = "-9999px";
    document.body.appendChild(area);
    area.select();
    let ok = false;
    try { ok = document.execCommand("copy"); } catch { ok = false; }
    area.remove();
    return ok;
  }

  async function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) {
      try { await navigator.clipboard.writeText(text); return true; } catch {}
    }
    return legacyCopy(text);
  }

  function markCopied(button, ok) {
    const prev = resetTimers.get(button);
    if (prev) window.clearTimeout(prev);
    const baseLabel = button.dataset.copyLabel || button.getAttribute("aria-label") || "Copiar";
    button.textContent = ok ? "Copiado" : "Error";
    button.dataset.copied = ok ? "true" : "false";
    button.setAttribute("aria-label", baseLabel + (ok ? " (copiado)" : " (error)"));
    const timer = window.setTimeout(() => {
      button.textContent = "Copiar";
      delete button.dataset.copied;
      button.setAttribute("aria-label", baseLabel);
      resetTimers.delete(button);
    }, 1800);
    resetTimers.set(button, timer);
  }

  copyButtons.forEach((btn) => {
    btn.dataset.copyLabel = btn.getAttribute("aria-label") || "Copiar";
    btn.addEventListener("click", async () => {
      const target = btn.dataset.copyTarget ? document.getElementById(btn.dataset.copyTarget) : null;
      markCopied(btn, target ? await copyText(target.textContent || "") : false);
    });
  });

  // Active Waybar workspace & TOC highlight
  const wsLinks = Array.from(document.querySelectorAll(".ws-pill[data-ws]"));
  wsLinks.forEach((link) => {
    link.addEventListener("click", () => {
      wsLinks.forEach((l) => l.classList.toggle("is-active", l === link));
    });
  });

  const tocLinks = Array.from(document.querySelectorAll('.toc a[href^="#"]'));
  const chapters = tocLinks.map((l) => document.getElementById(l.getAttribute("href").slice(1))).filter(Boolean);
  let raf = 0;

  function updateToc() {
    raf = 0;
    const offset = Math.min(260, Math.max(120, window.innerHeight * 0.25));
    let current = chapters[0] || null;
    for (const ch of chapters) {
      if (ch.getBoundingClientRect().top <= offset) current = ch;
      else break;
    }
    if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4 && chapters.length) {
      current = chapters[chapters.length - 1];
    }
    tocLinks.forEach((l) => {
      if (current && l.getAttribute("href").slice(1) === current.id) l.setAttribute("aria-current", "true");
      else l.removeAttribute("aria-current");
    });
  }

  if (chapters.length) {
    window.addEventListener("scroll", () => { if (!raf) raf = requestAnimationFrame(updateToc); }, { passive: true });
    window.addEventListener("resize", () => { if (!raf) raf = requestAnimationFrame(updateToc); });
    updateToc();
  }

  /* ---------- Filtro de ayuda (ayuda.html) ---------- */
  const helpFilter = document.getElementById("help-filter");
  const helpClear = document.getElementById("help-clear");
  const helpCount = document.getElementById("help-count");
  const helpEmpty = document.getElementById("help-empty");
  const helpItems = Array.from(document.querySelectorAll("[data-help-item]"));

  function updateHelpFilter() {
    if (!helpFilter || !helpItems.length) return;
    const q = helpFilter.value.trim().toLowerCase();
    let visible = 0;
    helpItems.forEach((item) => {
      const match = !q || item.textContent.toLowerCase().includes(q);
      item.hidden = !match;
      if (match) visible += 1;
      if (q && match) item.open = true;
    });
    if (helpCount) {
      helpCount.textContent =
        visible === 1 ? "1 solución disponible" : `${visible} soluciones disponibles`;
    }
    if (helpEmpty) helpEmpty.hidden = visible > 0;
  }

  if (helpFilter && helpItems.length) {
    helpFilter.addEventListener("input", updateHelpFilter);
    if (helpClear) {
      helpClear.addEventListener("click", () => {
        helpFilter.value = "";
        updateHelpFilter();
        helpFilter.focus();
      });
    }
  }

  document.querySelectorAll("[data-year]").forEach((node) => {
    node.textContent = String(new Date().getFullYear());
  });
})();
