/**
 * Wrench Target Stack Selector — Elige entre framework con React
 * (`react-nostalgia` + motor Audaz) y base HTML/CSS/JS (`nostalgia-css` + motor Audaz).
 */

import readline from "node:readline/promises";
import { stdin as input, stdout as output } from "node:process";

export type NostalgiaStackId = "react" | "vanilla";

export interface StackChoiceInfo {
  id: NostalgiaStackId;
  label: string;
  packages: readonly string[];
  motionNotice: string;
}

export const STACK_CHOICES: Readonly<Record<NostalgiaStackId, StackChoiceInfo>> = {
  react: {
    id: "react",
    label: "React / Next.js / Vite (`react-nostalgia` + Audaz + Nostalgia Tailwind Engine)",
    packages: ["@lott-campuzano/nostalgia-ui", "@lott-campuzano/react-nostalgia"],
    motionNotice:
      "Incluye Audaz (reemplaza Framer Motion) y Nostalgia Tailwind Engine (reemplaza tailwindcss) integrados sin dependencias externas.",
  },
  vanilla: {
    id: "vanilla",
    label: "HTML / CSS por capas / JS vanilla sin React (`nostalgia-css` + Audaz + Tailwind JIT)",
    packages: ["@lott-campuzano/nostalgia-ui", "@lott-campuzano/nostalgia-css"],
    motionNotice:
      "Sin React ni dependencias externas; incluye CSS por capas, runtime vanilla, Audaz y Nostalgia Tailwind Engine JIT.",
  },
};

export function normalizeStackFlag(raw: string | undefined | null): NostalgiaStackId | null {
  if (!raw) return null;
  const key = raw.trim().toLowerCase();
  if (key === "react" || key === "next" || key === "nextjs" || key === "react-nostalgia") {
    return "react";
  }
  if (key === "vanilla" || key === "html" || key === "css" || key === "nostalgia-css") {
    return "vanilla";
  }
  return null;
}

export async function selectTargetStack(
  explicitFlag?: string,
  nonInteractiveDefault: NostalgiaStackId = "vanilla",
): Promise<StackChoiceInfo> {
  const fromFlag = normalizeStackFlag(explicitFlag);
  if (fromFlag) {
    return STACK_CHOICES[fromFlag];
  }

  if (!input.isTTY || !output.isTTY) {
    return STACK_CHOICES[nonInteractiveDefault];
  }

  const rl = readline.createInterface({ input, output });
  try {
    console.log("\nSelecciona el stack de destino para Nostalgia UI:");
    console.log(`  1) ${STACK_CHOICES.react.label}`);
    console.log(`     ${STACK_CHOICES.react.motionNotice}`);
    console.log(`  2) ${STACK_CHOICES.vanilla.label}`);
    console.log(`     ${STACK_CHOICES.vanilla.motionNotice}`);
    const answer = (await rl.question("\nElige [1 = react, 2 = vanilla] (por defecto 2): ")).trim();
    if (answer === "1" || answer.toLowerCase().startsWith("r")) {
      return STACK_CHOICES.react;
    }
    return STACK_CHOICES.vanilla;
  } finally {
    rl.close();
  }
}
