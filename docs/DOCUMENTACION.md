# Wrench — Documentación completa (Getting Started → Problemas y soluciones)

> Guía de autoservicio para instalar, operar, auditar, desinstalar y resolver fallos comunes de **Wrench** sin depender de soporte externo.

- **Sitio web:** <https://lott-campuzano.github.io/wrench/>
- **Página de ayuda interactiva:** <https://lott-campuzano.github.io/wrench/ayuda.html>
- **Repositorio:** <https://github.com/Lott-Campuzano/wrench>
- **Licencia:** MIT

---

## 1. Descripción y arquitectura

**Wrench** es un instalador ejecutable y gestor de paquetes multi-ecosistema escrito en **Rust** (sin OpenSSL en tiempo de ejecución; usa `rustls`). Permite buscar e instalar paquetes estables desde `apt`, `pacman`, `brew` y `choco`, además de recetas auditadas propias (`registry/packages/`), y ofrece desinstalación limpia por paquete, entorno o autodesinstalación completa (`wrench self uninstall`).

Mapa de archivos principales:

```text
wrench/
├── Cargo.toml                 # Manifiesto y versión de Rust (sin dependencia de OpenSSL)
├── build.rs                   # Embebido de recursos y metadatos en tiempo de compilación
├── src/                       # Código fuente Rust (CLI, backends, registry, doctor, uninstall)
├── registry/
│   ├── schema.json            # Esquema de validación estricta de recetas
│   └── packages/              # 5 recetas auditadas embebidas (nostalgia, behemoth, mini-cloud, openmax, oc-1-studio)
├── tests/                     # Suite de pruebas (validación, canales estables, backends, limpieza de PATH)
└── docs/
    ├── index.html             # Sitio principal (Catppuccin Mocha/Latte, Wayland TUI)
    ├── ayuda.html             # Centro de ayuda interactivo (autoservicio)
    ├── DOCUMENTACION.md       # Este manual completo
    ├── styles.css             # Tokens Catppuccin + fuentes Klaxon Crunchy y Medodica
    └── app.js                 # Tema, copiado, navegación y filtro de ayuda
```

---

## 2. Getting Started (Inicio rápido)

### Requisitos

| Entorno | Requisitos |
| --- | --- |
| Usuario final (binario / instalador) | Windows x86_64, Linux x86_64 o macOS x86_64 / arm64 |
| Compilación desde fuente | Rust estable (`rustc` + `cargo`), `git`. **No** se requiere OpenSSL ni `libssl-dev` |
| Recetas JS | Solo `pnpm` está permitido en recetas validadas por el registry (`npm`, `npx`, `yarn` y `bun` se rechazan) |

### Instalación rápida o compilación local

```bash
# 1. Clonar el repositorio
git clone https://github.com/Lott-Campuzano/wrench.git
cd wrench

# 2. Verificar la suite de pruebas (sin descargar dependencias externas si ya están en caché)
cargo test --locked

# 3. Compilar el binario en modo release
cargo build --release --locked --bin wrench

# 4. Ejecutar el diagnóstico de entorno
./target/release/wrench doctor
```

Si ya descargaste el binario precompilado o usaste el instalador desde [Releases](https://github.com/Lott-Campuzano/wrench/releases), comprueba la integridad con `SHA256SUMS` antes de ejecutarlo:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

### Verificar que arrancó bien

```bash
wrench --version
wrench doctor
wrench list
```

Deberías ver la versión instalada, el estado de tus gestores locales (`apt`, `pacman`, `brew`, `choco`), la validación del registry embebido y las 5 recetas disponibles.

---

## 3. Configuración y variables de entorno

Wrench funciona sin editar archivos de configuración. Las variables opcionales que modifican su comportamiento son:

| Variable | Propósito |
| --- | --- |
| `WRENCH_REGISTRY_DIR` | Sobrescribe el directorio del registry embebido para probar recetas propias validadas contra `registry/schema.json`. |
| `WRENCH_HOME` | Cambia la ubicación del estado local y registros de instalaciones (si aplica en tu entorno). |

> **Nota de seguridad:** No guardes tokens personales ni contraseñas en recetas ni en archivos del repositorio.

---

## 4. Guía de uso diario

```bash
# Instalar una receta auditada (siempre puedes previsualizar con --dry-run)
wrench install behemoth --dry-run
wrench install nostalgia --stack react --dir ./mi-proyecto
wrench install nostalgia --stack vanilla --dry-run
wrench install oc-1-studio --dry-run
wrench install mini-cloud --dry-run
wrench install openmax --dry-run

# Buscar e instalar paquetes estables (descarta alpha/beta/rc/nightly/testing)
wrench search <paquete>
wrench install <paquete> --backend auto

# Diagnóstico y limpieza
wrench doctor
wrench uninstall <paquete>
wrench self uninstall
```

---

## 5. Problemas comunes y soluciones (sin necesidad de soporte)

### 1. `wrench: command not found` después de instalar
- **Causa probable:** El directorio donde quedó el binario aún no está en el `PATH` o la terminal no ha recargado la configuración.
- **Solución paso a paso:**
  1. Cierra y abre una nueva ventana de terminal (o ejecuta `source ~/.bashrc` / `source ~/.zshrc`).
  2. Comprueba si el binario existe en `~/.local/bin/wrench` o en la carpeta indicada por el instalador.
  3. Añade esa carpeta a tu `PATH` si no aparece en `echo "$PATH"`.
- **Verificación:** `which wrench && wrench --version`.

### 2. Una receta propia es rechazada por usar `npm`, `npx`, `yarn` o `bun`
- **Causa probable:** La política de seguridad del registry solo permite `pnpm` como gestor de paquetes JavaScript.
- **Solución paso a paso:**
  1. Sustituye cualquier invocación o requisito de `npm`, `npx`, `yarn`, `yarnpkg`, `bun` o `bunx` por `pnpm` / `pnpm dlx`.
  2. Valida la receta contra `registry/schema.json`.
  3. Ejecuta `wrench doctor` con `WRENCH_REGISTRY_DIR` apuntando a tu carpeta.
- **Verificación:** `wrench doctor` informa cero errores de validación en el registry.

### 3. No aparecen paquetes en `beta`, `nightly`, `rc` o `testing`
- **Causa probable:** Wrench filtra por diseño todos los canales inestables y versiones prerelease (`unstable`, `testing`, `sid`, `staging`, `alpha`, `beta`, `rc`, `preview`, `nightly`).
- **Solución paso a paso:**
  1. Esto es un comportamiento esperado para proteger estabilidad.
  2. Verifica si existe una versión estable publicada con `wrench search <nombre>`.
- **Verificación:** La lista muestra únicamente versiones estables sin sufijos prerelease.

### 4. Error de permisos al instalar paquetes del sistema (`apt` / `pacman`)
- **Causa probable:** El backend del sistema necesita privilegios de administración o el índice de paquetes está bloqueado por otro proceso.
- **Solución paso a paso:**
  1. Confirma que no haya otro `apt`/`pacman` abierto en segundo plano.
  2. Ejecuta `wrench install <paquete> --dry-run` para revisar el comando exacto que necesita ejecutarse.
  3. En Linux, vuelve a ejecutar el comando con los permisos requeridos para tu gestor del sistema.
- **Verificación:** `wrench doctor` no reporta bloqueos ni gestores dañados.

### 5. `cargo build` falla al compilar desde fuente
- **Causa probable:** Toolchain de Rust desactualizado o falta `Cargo.lock` sincronizado.
- **Solución paso a paso:**
  1. Comprueba la versión de Rust con `rustc --version` y actualiza con `rustup update stable`.
  2. Ejecuta `cargo test --locked` para detectar el módulo exacto que falla.
  3. No instales `libssl-dev`: Wrench usa `rustls` y no depende de OpenSSL.
- **Verificación:** `cargo build --release --locked --bin wrench` termina con código de salida `0`.

### 6. La suma SHA-256 de un release no coincide
- **Causa probable:** Descarga incompleta o archivo corrupto/modificado.
- **Solución paso a paso:**
  1. Borra el archivo descargado inmediatamente.
  2. Vuelve a descargar el binario y `SHA256SUMS` desde la página oficial de GitHub Releases.
  3. Repite `sha256sum -c SHA256SUMS --ignore-missing`.
- **Verificación:** La terminal imprime `OK` junto al nombre del archivo.

### 7. El tema Catppuccin Mocha / Latte no se guarda en la web
- **Causa probable:** Navegación privada o almacenamiento local (`localStorage`) bloqueado en el navegador.
- **Solución paso a paso:**
  1. Verifica que las cookies / datos de sitio no estén bloqueados para `lott-campuzano.github.io`.
  2. Usa el botón `MOCHA` / `LATTE` en la barra superior para cambiar manualmente durante la sesión.
- **Verificación:** Al recargar la pestaña en ventana normal, la preferencia `wrench:theme` persiste.

### 8. Desinstalar un paquete borró o dejó restos en `PATH`
- **Causa probable:** Se interrumpió la desinstalación o el `PATH` fue editado manualmente antes de ejecutar `wrench self uninstall`.
- **Solución paso a paso:**
  1. Ejecuta `wrench doctor` para revisar las rutas detectadas.
  2. Si quieres retirar Wrench por completo, corre `wrench self uninstall`.
  3. Recarga tu terminal (`exec "$SHELL"`).
- **Verificación:** `which wrench` no devuelve ninguna ruta.

### Checklist de autodiagnóstico (5 pasos)
1. ¿Ejecutaste `wrench --version` y `wrench doctor`?
2. ¿Probaste primero con `--dry-run` antes de aplicar cambios reales?
3. ¿Confirmaste que tu conexión HTTPS y tu gestor nativo (`apt`/`pacman`/`brew`/`choco`) funcionan por separado?
4. ¿Validaste cualquier receta externa con `WRENCH_REGISTRY_DIR` y `registry/schema.json`?
5. ¿Comprobaste `SHA256SUMS` si usaste un ejecutable precompilado?

### Recuperación limpia sin romper datos
- Usa `--dry-run` para auditar acciones antes de ejecutarlas.
- Usa `wrench uninstall <paquete>` antes de `wrench self uninstall` si deseas conservar o retirar entornos de forma selectiva.
- En el sitio web, puedes reiniciar la preferencia visual borrando `localStorage.removeItem("wrench:theme")` desde la consola del navegador.

---

## 6. Contacto oficial (únicos medios)

Si seguiste el checklist y el problema persiste, los **únicos** medios de contacto oficiales son:

| Canal | Enlace / Dirección | Qué incluir |
| --- | --- | --- |
| **GitHub Issue** | <https://github.com/Lott-Campuzano/wrench/issues/new> | Versión (`wrench --version`), sistema operativo, salida de `wrench doctor` y pasos para reproducir |
| **Correo electrónico** | [lott-campuzano@proton.me](mailto:lott-campuzano@proton.me) | Asunto `[wrench] ...`, sistema operativo y mensaje de error exacto |

---

Hecho con <3 por [Lott Campuzano](https://lott-campuzano.vercel.app/)
