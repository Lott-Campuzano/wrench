# Wrench (`@lott-campuzano/wrench`)

**Wrench** *(reemplaza a Venus)* es el instalador en un solo comando y la base del futuro gestor de paquetes propio del ecosistema **Nostalgia UI** y proyectos abiertos de **Lott Campuzano**.

> **Regla estricta de versionado:** `wrench` vive en un repositorio independiente y **no hereda la numeración de versiones ni releases de La Freqüencia**.

---

## Comandos

```bash
# Listar paquetes auditados disponibles en registry/
node bin/wrench.ts list

# Diagnosticar runtimes, binarios y validez del registry
node bin/wrench.ts doctor [--json]

# Instalar un paquete (con preflight selectivo que instala solo lo faltante)
node bin/wrench.ts install nostalgia --stack react [--dry-run]
node bin/wrench.ts install nostalgia --stack vanilla [--dry-run]
node bin/wrench.ts install behemoth [--dry-run]
node bin/wrench.ts install mini-cloud [--dry-run]
node bin/wrench.ts install openmax [--dry-run]
node bin/wrench.ts install oc-1-studio [--dry-run]
```

## Selector React vs. Vanilla (para `nostalgia`)

Cuando instalas `nostalgia` (todo alojado en el repositorio único **`Lott-Campuzano/nostalgia-ui`**), Wrench pregunta (o acepta `--stack react | vanilla`):

- **`react`**: activa el núcleo + `packages/react-nostalgia` + motor de animaciones **Audaz** *(basado en Framer Motion / Motion, MIT)* + **Nostalgia Tailwind Engine** *(basado en Tailwind CSS, Tailwind Labs Inc., MIT — sin instalar `tailwindcss` ni `framer-motion` externos)*.
- **`vanilla`**: activa el núcleo + `packages/nostalgia-css` + motor **Audaz** en CSS `linear()` + **runtime JIT de Nostalgia Tailwind Engine** en JS vanilla *(sin React ni dependencias externas)*.

## Paquetes registrados y auditados (`registry/packages/`)

| Target | Repositorio real auditado | Rama | Requisitos clave verificados en preflight |
|---|---|---|---|
| `nostalgia` | `Lott-Campuzano/nostalgia-ui` *(núcleo + `packages/react-nostalgia` + `packages/nostalgia-css`)* | `main` | Node `>= 20`, gestor JS (`pnpm`/`npm`/`bun`) |
| `behemoth` | `Lott-Campuzano/behemoth` | `main` | Node `>= 22`, Playwright/Chromium, `ffmpeg` opcional |
| `mini-cloud` | `Lott-Campuzano/mini-cloud` | `main` | PHP `>= 8.1` + extensión `pdo_sqlite` (`pdo_mysql` opcional) |
| `openmax` | `Lott-Campuzano/OpenMAX` | `master` | Python 3 + `opencv-python` + `numpy` + Ableton Live 10–12 (Max for Live) |
| `oc-1-studio` | `Lott-Campuzano/oc1-studio` | `main` | Python `>= 3.10`, `textual>=1.0`, reproductor de audio del sistema |

## Seguridad

- Todos los paquetes del registro se validan contra [`registry/schema.json`](./registry/schema.json).
- Los comandos se ejecutan exclusivamente mediante listas de argumentos parametrizadas (`execFileSync`), sin `eval()` ni interpolación insegura en shell.

## Pruebas

```bash
npm test
```

## Licencia

MIT — Lott-Campuzano.
