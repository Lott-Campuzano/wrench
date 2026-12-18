/**
 * Wrench Install Command — Carga y valida recetas contra registry/schema.json,
 * ejecuta preflight selectivo (instala solo lo faltante) y ejecuta pasos seguros
 * con `execFileSync` parametrizado (cero interpolación en shell).
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runPreflight, type RequirementSpec } from "../preflight/detect.ts";
import { selectTargetStack, type NostalgiaStackId } from "../prompts/target-stack.ts";

export interface InstallStep {
  label: string;
  command: string;
  args: string[];
  onlyIfMissing?: string;
}

export interface StackRecipe {
  label: string;
  note: string;
  repositories: string[];
  packages: string[];
  installSteps: InstallStep[];
}

export interface PackageRecipe {
  id: string;
  name: string;
  description: string;
  repository: string;
  defaultBranch: string;
  kind: "design-system" | "qa-suite" | "web-app" | "audio-devices" | "cli-tui";
  supportsStackSelection?: boolean;
  requires: RequirementSpec[];
  stacks?: Record<string, StackRecipe>;
  installSteps: InstallStep[];
  envVars?: string[];
  postInstallHint: string;
  auditedNotes?: string;
}

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const REGISTRY_DIR = path.resolve(__dirname, "../../registry");
export const PACKAGES_DIR = path.join(REGISTRY_DIR, "packages");

const ALLOWED_GITHUB_REPO = /^https:\/\/github\.com\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+(\.git)?$/;
const ALLOWED_KINDS = new Set(["design-system", "qa-suite", "web-app", "audio-devices", "cli-tui"]);

export function validateRecipe(raw: unknown, fileLabel: string): PackageRecipe {
  if (!raw || typeof raw !== "object") {
    throw new Error(`Receta inválida (${fileLabel}): debe ser un objeto JSON.`);
  }
  const r = raw as Partial<PackageRecipe>;
  if (!r.id || !/^[a-z0-9][a-z0-9-]*$/.test(r.id)) {
    throw new Error(`Receta inválida (${fileLabel}): campo 'id' mal formado.`);
  }
  if (!r.name || !r.description || !r.defaultBranch || !r.postInstallHint) {
    throw new Error(`Receta inválida (${fileLabel}): faltan campos obligatorios.`);
  }
  if (!r.repository || !ALLOWED_GITHUB_REPO.test(r.repository)) {
    throw new Error(`Receta inválida (${fileLabel}): URL de repositorio no permitida (${r.repository}).`);
  }
  if (!r.kind || !ALLOWED_KINDS.has(r.kind)) {
    throw new Error(`Receta inválida (${fileLabel}): 'kind' desconocido (${r.kind}).`);
  }
  if (!Array.isArray(r.requires) || !Array.isArray(r.installSteps)) {
    throw new Error(`Receta inválida (${fileLabel}): 'requires' e 'installSteps' deben ser arreglos.`);
  }
  return r as PackageRecipe;
}

export function loadAllRecipes(): PackageRecipe[] {
  const files = fs
    .readdirSync(PACKAGES_DIR)
    .filter((f) => f.endsWith(".json"))
    .sort();
  return files.map((file) => {
    const content = JSON.parse(fs.readFileSync(path.join(PACKAGES_DIR, file), "utf8"));
    return validateRecipe(content, file);
  });
}

export function loadRecipeById(target: string): PackageRecipe | null {
  const normalized = target.trim().toLowerCase();
  const recipes = loadAllRecipes();
  return recipes.find((r) => r.id === normalized) ?? null;
}

function resolveTemplate(text: string, targetDir: string): string {
  return text.replaceAll("{targetDir}", targetDir);
}

export interface InstallOptions {
  target: string;
  stack?: string;
  targetDir?: string;
  dryRun?: boolean;
  json?: boolean;
}

export interface InstallResult {
  target: string;
  stack?: NostalgiaStackId;
  preflightOk: boolean;
  plannedSteps: { label: string; command: string; args: string[]; skipped: boolean; reason?: string }[];
  missingRequired: string[];
  missingOptional: string[];
  postInstallHint: string;
}

export async function runInstallCommand(options: InstallOptions): Promise<InstallResult> {
  const recipe = loadRecipeById(options.target);
  if (!recipe) {
    const available = loadAllRecipes()
      .map((r) => r.id)
      .join(", ");
    throw new Error(`Paquete "${options.target}" no encontrado en registry/. Disponibles: ${available}`);
  }

  const targetDir = path.resolve(options.targetDir ?? process.cwd());
  const preflight = runPreflight(recipe.requires);

  let chosenStack: NostalgiaStackId | undefined;
  let steps = recipe.installSteps;

  if (recipe.supportsStackSelection && recipe.stacks) {
    const choice = await selectTargetStack(options.stack);
    chosenStack = choice.id;
    const stackRecipe = recipe.stacks[choice.id];
    if (stackRecipe) {
      steps = stackRecipe.installSteps;
      if (!options.json) {
        console.log(`\nStack seleccionado: ${stackRecipe.label}`);
        console.log(`  ${stackRecipe.note}`);
      }
    }
  }

  const plannedSteps = steps.map((step) => {
    const resolvedCmd = resolveTemplate(step.command, targetDir);
    const resolvedArgs = step.args.map((a) => resolveTemplate(a, targetDir));
    const checkPath = step.onlyIfMissing ? resolveTemplate(step.onlyIfMissing, targetDir) : null;
    const alreadyPresent = checkPath ? fs.existsSync(checkPath) : false;

    return {
      label: step.label,
      command: resolvedCmd,
      args: resolvedArgs,
      skipped: alreadyPresent,
      reason: alreadyPresent ? `ya existe (${checkPath})` : undefined,
    };
  });

  if (!options.json) {
    console.log(`\n=== Wrench Install: ${recipe.name} (${recipe.id}) ===`);
    console.log(`Repositorio: ${recipe.repository} (rama ${recipe.defaultBranch})`);
    console.log("\nPreflight de dependencias:");
    for (const item of preflight.items) {
      const tag = item.satisfied ? "OK" : item.requirement.optional ? "OPCIONAL" : "FALTA";
      console.log(`  [${tag}] ${item.requirement.tool}: ${item.reason}`);
      if (!item.satisfied && item.requirement.installHint) {
        console.log(`        -> ${item.requirement.installHint}`);
      }
    }
  }

  if (!preflight.ok && !options.dryRun) {
    throw new Error(
      `Preflight bloqueado: faltan dependencias obligatorias (${preflight.missingRequired
        .map((m) => m.requirement.tool)
        .join(", ")}).`,
    );
  }

  if (!options.json) {
    console.log(`\nPlan de ejecución (${options.dryRun ? "DRY-RUN" : "EJECUTANDO"}):`);
  }

  for (const step of plannedSteps) {
    if (step.skipped) {
      if (!options.json) console.log(`  [SKIP] ${step.label} — ${step.reason}`);
      continue;
    }
    if (options.dryRun) {
      if (!options.json) console.log(`  [PLAN] ${step.label}: ${step.command} ${step.args.join(" ")}`);
      continue;
    }
    if (!options.json) console.log(`  [RUN ] ${step.label}...`);
    execFileSync(step.command, step.args, { stdio: "inherit" });
  }

  const hint = resolveTemplate(recipe.postInstallHint, targetDir);
  if (!options.json) {
    console.log(`\nSiguiente paso: ${hint}`);
  }

  return {
    target: recipe.id,
    stack: chosenStack,
    preflightOk: preflight.ok,
    plannedSteps,
    missingRequired: preflight.missingRequired.map((m) => m.requirement.tool),
    missingOptional: preflight.missingOptional.map((m) => m.requirement.tool),
    postInstallHint: hint,
  };
}
