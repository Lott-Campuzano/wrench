#!/usr/bin/env node
/**
 * Wrench CLI — Instalador en un solo comando y base del gestor de paquetes propio.
 * Reemplaza a Venus. Independiente de la numeración de versiones de La Freqüencia.
 *
 * Uso:
 *   wrench list [--json]
 *   wrench doctor [--json]
 *   wrench install <target> [--stack react|vanilla] [--dir <path>] [--dry-run] [--json]
 */

import { runDoctorCommand } from "../src/commands/doctor.ts";
import { loadAllRecipes, runInstallCommand } from "../src/commands/install.ts";

function parseFlagValue(args: string[], name: string): string | undefined {
  const idx = args.indexOf(name);
  if (idx === -1 || idx + 1 >= args.length) return undefined;
  return args[idx + 1];
}

function printUsage(): void {
  console.log(`Wrench — Instalador unificado del ecosistema Nostalgia UI & Lott Campuzano

Uso:
  wrench list [--json]
  wrench doctor [--json]
  wrench install <target> [--stack react|vanilla] [--dir <ruta>] [--dry-run] [--json]
`);
}

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const cmd = args[0];
  const asJson = args.includes("--json");

  if (!cmd || cmd === "-h" || cmd === "--help") {
    printUsage();
    return;
  }

  if (cmd === "list") {
    const recipes = loadAllRecipes();
    if (asJson) {
      console.log(
        JSON.stringify(
          recipes.map((r) => ({
            id: r.id,
            name: r.name,
            kind: r.kind,
            repository: r.repository,
            defaultBranch: r.defaultBranch,
            supportsStackSelection: Boolean(r.supportsStackSelection),
          })),
          null,
          2,
        ),
      );
      return;
    }
    console.log("=== Paquetes disponibles en Wrench (registry/packages/) ===\n");
    for (const r of recipes) {
      const stackHint = r.supportsStackSelection ? " [stack: react | vanilla]" : "";
      console.log(`  - ${r.id.padEnd(14)} ${r.name}${stackHint}`);
      console.log(`    ${r.description}`);
      console.log(`    Repo: ${r.repository} (${r.defaultBranch})\n`);
    }
    return;
  }

  if (cmd === "doctor") {
    const report = runDoctorCommand({ json: asJson });
    if (!report.ok) process.exitCode = 1;
    return;
  }

  if (cmd === "install") {
    const target = args[1];
    if (!target || target.startsWith("-")) {
      throw new Error("Debes indicar el paquete a instalar, p. ej.: `wrench install nostalgia --stack react`.");
    }
    const result = await runInstallCommand({
      target,
      stack: parseFlagValue(args, "--stack"),
      targetDir: parseFlagValue(args, "--dir"),
      dryRun: args.includes("--dry-run"),
      json: asJson,
    });
    if (asJson) {
      console.log(JSON.stringify(result, null, 2));
    }
    return;
  }

  throw new Error(`Comando desconocido: "${cmd}". Usa --help para ver los comandos válidos.`);
}

main().catch((err) => {
  console.error(`[wrench] Error: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
