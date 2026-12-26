(() => {
  "use strict";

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
        // Si el permiso del portapapeles falla, probamos el metodo clasico.
      }
    }
    return legacyCopy(text);
  }

  function markCopied(button, ok) {
    const previous = resetTimers.get(button);
    if (previous) {
      window.clearTimeout(previous);
    }
    button.textContent = ok ? "Copiado" : "Error";
    button.dataset.copied = ok ? "true" : "false";
    const timer = window.setTimeout(() => {
      button.textContent = "Copiar";
      delete button.dataset.copied;
      resetTimers.delete(button);
    }, 1800);
    resetTimers.set(button, timer);
  }

  copyButtons.forEach((button) => {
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

  document.querySelectorAll("[data-year]").forEach((node) => {
    node.textContent = String(new Date().getFullYear());
  });
})();
