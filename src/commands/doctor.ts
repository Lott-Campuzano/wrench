/**
 * Wrench Doctor Command — Verifica runtimes instalados, validez de todas las recetas
 * en registry/packages/*.json y aislamiento de versionado del ecosistema.
 */

import fs from "node:fs";
import path from "node:path";
import { detectAllEnvironmentTools } from "../preflight/detect.ts";
import { loadAllRecipes, REGISTRY_DIR } from "./install.ts";

export interface DoctorReport {
  ok: boolean;
  schemaPresent: boolean;
  recipesCount: number;
  recipesValid: boolean;
  recipeErrors: string[];
  tools: ReturnType<typeof detectAllEnvironmentTools>;
}

export function runDoctorCommand(options: { json?: boolean } = {}): DoctorReport {
  const schemaPath = path.join(REGISTRY_DIR, "schema.json");
  const schemaPresent = fs.existsSync(schemaPath);
  const tools = detectAllEnvironmentTools();
  const recipeErrors: string[] = [];
  let recipesCount = 0;

  try {
    const recipes = loadAllRecipes();
    recipesCount = recipes.length;
  } catch (err) {
    recipeErrors.push(err instanceof Error ? err.message : String(err));
  }

  const report: DoctorReport = {
    ok: schemaPresent && recipeErrors.length === 0,
    schemaPresent,
    recipesCount,
    recipesValid: recipeErrors.length === 0,
    recipeErrors,
    tools,
  };

  if (options.json) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    console.log("=== Wrench Doctor — Diagnóstico del Entorno y Registro ===\n");
    console.log(`Schema registry/schema.json : ${schemaPresent ? "OK" : "FALTA"}`);
    console.log(`Recetas válidas en registry : ${recipesCount} (${recipeErrors.length === 0 ? "OK" : "ERROR"})`);
    if (recipeErrors.length > 0) {
      for (const e of recipeErrors) console.error(`  [ERROR] ${e}`);
    }
    console.log("\nRuntimes y herramientas detectadas:");
    for (const t of tools) {
      const status = t.available ? "OK   " : "FALTA";
      console.log(`  [${status}] ${t.tool.padEnd(22)} ${t.detail}`);
    }
  }

  return report;
}
