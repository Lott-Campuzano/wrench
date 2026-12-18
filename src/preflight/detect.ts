/**
 * Wrench Preflight — Detección real de dependencias y componentes presentes
 * para instalar únicamente lo faltante (sin duplicar ni sobrescribir herramientas).
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export type ToolKey =
  | "git"
  | "node"
  | "pnpm"
  | "npm"
  | "bun"
  | "python3"
  | "pip"
  | "php"
  | "php-pdo_sqlite"
  | "docker"
  | "ffmpeg"
  | "chromium"
  | "audio-player"
  | "ableton-max-for-live";

export interface RequirementSpec {
  tool: ToolKey;
  minVersion?: string;
  optional: boolean;
  installHint?: string;
}

export interface DetectedTool {
  tool: ToolKey;
  available: boolean;
  version: string | null;
  detail: string;
}

export interface PreflightItem {
  requirement: RequirementSpec;
  detected: DetectedTool;
  satisfied: boolean;
  reason: string;
}

export interface PreflightReport {
  items: PreflightItem[];
  missingRequired: PreflightItem[];
  missingOptional: PreflightItem[];
  ok: boolean;
}

function runProbe(cmd: string, args: string[]): string | null {
  try {
    const out = execFileSync(cmd, args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 3500,
    });
    return out.trim().split(/\r?\n/)[0] ?? "";
  } catch {
    return null;
  }
}

export function extractSemver(raw: string | null): string | null {
  if (!raw) return null;
  const match = raw.match(/(\d+)\.(\d+)(?:\.(\d+))?/);
  if (!match) return null;
  return `${match[1]}.${match[2]}.${match[3] ?? "0"}`;
}

export function compareSemver(a: string, b: string): number {
  const pa = a.split(".").map((n) => Number.parseInt(n, 10) || 0);
  const pb = b.split(".").map((n) => Number.parseInt(n, 10) || 0);
  for (let i = 0; i < 3; i += 1) {
    if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) - (pb[i] ?? 0);
  }
  return 0;
}

export function detectTool(tool: ToolKey): DetectedTool {
  switch (tool) {
    case "git":
    case "node":
    case "pnpm":
    case "npm":
    case "bun":
    case "python3":
    case "docker": {
      const raw = runProbe(tool, ["--version"]);
      return {
        tool,
        available: raw !== null,
        version: extractSemver(raw),
        detail: raw ?? "no instalado",
      };
    }
    case "pip": {
      const raw = runProbe("python3", ["-m", "pip", "--version"]) ?? runProbe("pip3", ["--version"]);
      return {
        tool,
        available: raw !== null,
        version: extractSemver(raw),
        detail: raw ?? "no instalado",
      };
    }
    case "php": {
      const raw = runProbe("php", ["-v"]);
      return {
        tool,
        available: raw !== null,
        version: extractSemver(raw),
        detail: raw ?? "no instalado",
      };
    }
    case "php-pdo_sqlite": {
      const raw = runProbe("php", ["-m"]);
      const hasExt = raw !== null && /\bpdo_sqlite\b/i.test(raw);
      return {
        tool,
        available: hasExt,
        version: null,
        detail: hasExt ? "extensión pdo_sqlite activa" : "falta extensión PHP pdo_sqlite",
      };
    }
    case "ffmpeg": {
      const raw = runProbe("ffmpeg", ["-version"]);
      return {
        tool,
        available: raw !== null,
        version: extractSemver(raw),
        detail: raw ?? "no instalado",
      };
    }
    case "chromium": {
      for (const bin of ["google-chrome", "chromium", "chromium-browser"]) {
        const raw = runProbe(bin, ["--version"]);
        if (raw !== null) {
          return {
            tool,
            available: true,
            version: extractSemver(raw),
            detail: `${bin}: ${raw}`,
          };
        }
      }
      const pwCache = path.join(process.env.HOME ?? "", ".cache", "ms-playwright");
      if (fs.existsSync(pwCache)) {
        return {
          tool,
          available: true,
          version: null,
          detail: `Playwright cache detectada en ${pwCache}`,
        };
      }
      return {
        tool,
        available: false,
        version: null,
        detail: "no se encontró Google Chrome, Chromium ni caché de Playwright",
      };
    }
    case "audio-player": {
      for (const bin of ["afplay", "paplay", "aplay", "ffplay"]) {
        const found = runProbe("which", [bin]);
        if (found) {
          return { tool, available: true, version: null, detail: `${bin} (${found})` };
        }
      }
      return { tool, available: false, version: null, detail: "sin reproductor CLI de audio detectado" };
    }
    case "ableton-max-for-live": {
      const home = process.env.HOME ?? "";
      const candidates = [
        path.join(home, "Music", "Ableton", "User Library"),
        path.join(home, "Documents", "Ableton", "User Library"),
      ];
      const existing = candidates.find((c) => fs.existsSync(c));
      return {
        tool,
        available: Boolean(existing),
        version: null,
        detail: existing
          ? `User Library detectada: ${existing}`
          : "User Library de Ableton Live no detectada en este host",
      };
    }
  }
}

export function runPreflight(requirements: RequirementSpec[]): PreflightReport {
  const items: PreflightItem[] = requirements.map((requirement) => {
    const detected = detectTool(requirement.tool);
    let satisfied = detected.available;
    let reason = detected.available ? detected.detail : `Falta ${requirement.tool}`;

    if (satisfied && requirement.minVersion && detected.version) {
      if (compareSemver(detected.version, requirement.minVersion) < 0) {
        satisfied = false;
        reason = `${requirement.tool} ${detected.version} < mínimo ${requirement.minVersion}`;
      }
    }

    return { requirement, detected, satisfied, reason };
  });

  const missingRequired = items.filter((i) => !i.satisfied && !i.requirement.optional);
  const missingOptional = items.filter((i) => !i.satisfied && i.requirement.optional);

  return {
    items,
    missingRequired,
    missingOptional,
    ok: missingRequired.length === 0,
  };
}

export function detectAllEnvironmentTools(): DetectedTool[] {
  const all: ToolKey[] = [
    "git",
    "node",
    "pnpm",
    "npm",
    "bun",
    "python3",
    "pip",
    "php",
    "php-pdo_sqlite",
    "docker",
    "ffmpeg",
    "chromium",
    "audio-player",
    "ableton-max-for-live",
  ];
  return all.map((t) => detectTool(t));
}
