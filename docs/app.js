(() => {
  "use strict";

  const RELEASE_BASE = "https://github.com/Lott-Campuzano/wrench/releases/latest/download/";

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

  const ticket = document.querySelector(".ticket");
  const osButtons = Array.from(document.querySelectorAll(".os-btn"));
  const fileName = document.getElementById("file-name");
  const downloadLink = document.getElementById("download-link");
  const heroCommand = document.getElementById("hero-cmd");
  const heroCopyButton = document.querySelector('[data-copy-target="hero-cmd"]');

  function detectSystem() {
    const ua = navigator.userAgent || "";
    const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    if (/win/i.test(platform) || /windows/i.test(ua)) {
      return "windows";
    }
    if (/mac/i.test(platform) || /mac os x/i.test(ua)) {
      return "macos-arm";
    }
    if (/linux|x11|cros/i.test(platform) || /linux|x11|cros/i.test(ua)) {
      return "linux";
    }
    return "windows";
  }

  function selectSystem(key, animate) {
    const system = SYSTEMS[key];
    if (!system || !fileName || !downloadLink || !heroCommand) {
      return;
    }

    osButtons.forEach((button) => {
      button.setAttribute("aria-pressed", button.dataset.os === key ? "true" : "false");
    });

    fileName.textContent = system.file;
    downloadLink.href = RELEASE_BASE + system.file;
    downloadLink.setAttribute("aria-label", "Descargar " + system.file + " para " + system.label);
    heroCommand.textContent = system.command;

    if (heroCopyButton) {
      heroCopyButton.dataset.copyLabel = "Copiar comando de instalación para " + system.label;
      if (heroCopyButton.dataset.copied !== "true" && heroCopyButton.dataset.copied !== "false") {
        heroCopyButton.setAttribute("aria-label", heroCopyButton.dataset.copyLabel);
      }
    }

    if (animate && ticket && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      ticket.classList.remove("is-swapping");
      void ticket.offsetWidth;
      ticket.classList.add("is-swapping");
      window.setTimeout(() => ticket.classList.remove("is-swapping"), 260);
    }
  }

  if (osButtons.length) {
    osButtons.forEach((button) => {
      button.addEventListener("click", () => selectSystem(button.dataset.os, true));
    });
    selectSystem(detectSystem(), false);
  }

  const copyButtons = Array.from(document.querySelectorAll(".copy-btn"));
  const resetTimers = new WeakMap();

  function legacyCopy(text) {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.top = "-9999px";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    let ok = false;
    try {
      ok = document.execCommand("copy");
    } catch (error) {
      ok = false;
    }
    area.remove();
    return ok;
  }

  async function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch (error) {
        // Si el permiso del portapapeles falla, se intenta el metodo clasico.
      }
    }
    return legacyCopy(text);
  }

  function markCopied(button, ok) {
    const previous = resetTimers.get(button);
    if (previous) {
      window.clearTimeout(previous);
    }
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

  copyButtons.forEach((button) => {
    button.dataset.copyLabel = button.getAttribute("aria-label") || "Copiar";
    button.addEventListener("click", async () => {
      const targetId = button.dataset.copyTarget;
      const target = targetId ? document.getElementById(targetId) : null;
      if (!target) {
        markCopied(button, false);
        return;
      }
      const ok = await copyText(target.textContent || "");
      markCopied(button, ok);
    });
  });

  const tocLinks = Array.from(document.querySelectorAll('.toc a[href^="#"]'));
  const chapters = tocLinks
    .map((link) => document.getElementById(link.getAttribute("href").slice(1)))
    .filter(Boolean);
  let tocFrame = 0;

  function updateToc() {
    tocFrame = 0;
    if (!chapters.length) {
      return;
    }
    const offset = Math.min(280, Math.max(140, window.innerHeight * 0.28));
    let current = null;
    for (const chapter of chapters) {
      if (chapter.getBoundingClientRect().top <= offset) {
        current = chapter;
      } else {
        break;
      }
    }
    if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) {
      current = chapters[chapters.length - 1];
    }
    tocLinks.forEach((link) => {
      const id = link.getAttribute("href").slice(1);
      if (current && id === current.id) {
        link.setAttribute("aria-current", "true");
      } else {
        link.removeAttribute("aria-current");
      }
    });
  }

  function requestTocUpdate() {
    if (!tocFrame) {
      tocFrame = window.requestAnimationFrame(updateToc);
    }
  }

  if (chapters.length) {
    window.addEventListener("scroll", requestTocUpdate, { passive: true });
    window.addEventListener("resize", requestTocUpdate);
    updateToc();
  }

  document.querySelectorAll("[data-year]").forEach((node) => {
    node.textContent = String(new Date().getFullYear());
  });
})();
